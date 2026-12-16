use std::collections::BTreeMap;

use crate::error::DexError;
use crate::file::{DexEncodedMethod, DexFile};
use crate::opcode::{decode_instruction, BranchCond, DalvikInstruction, IntBinOp, InvokeKind};

/// Valor em tempo de execução dentro da mini VM Dalvik.
#[derive(Debug, Clone, PartialEq)]
pub enum DalvikValue {
    Void,
    Null,
    Int(i32),
    Long(i64),
    Float(f32),
    String(String),
    Object { id: u32, class_name: String },
}

impl DalvikValue {
    pub fn as_int(&self) -> i32 {
        match self {
            Self::Int(v) => *v,
            Self::Long(v) => *v as i32,
            _ => 0,
        }
    }

    pub fn as_display(&self) -> String {
        match self {
            Self::Void => "void".into(),
            Self::Null => "null".into(),
            Self::Int(v) => v.to_string(),
            Self::Long(v) => v.to_string(),
            Self::Float(v) => v.to_string(),
            Self::String(s) => s.clone(),
            Self::Object { id, class_name } => format!("{class_name}#{id}"),
        }
    }
}

/// Resultado de uma chamada interceptada pelo host (Android Framework stubs).
#[derive(Debug, Clone, PartialEq)]
pub enum HostCallOutcome {
    Handled(DalvikValue),
    Unhandled,
}

/// Ponte implementada por `na-runtime` para interceptar chamadas ao Android Framework / JDK.
pub trait DalvikHostBridge {
    fn on_invoke(
        &mut self,
        kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome;
}

#[derive(Debug, Clone, Default)]
pub struct VmExecutionTrace {
    pub instructions_executed: usize,
    pub unhandled_calls: Vec<String>,
}

pub struct DalvikVm {
    next_object_id: u32,
    instance_fields: BTreeMap<(u32, String), DalvikValue>,
    static_fields: BTreeMap<String, DalvikValue>,
    pub max_steps: usize,
}

impl Default for DalvikVm {
    fn default() -> Self {
        Self {
            next_object_id: 1,
            instance_fields: BTreeMap::new(),
            static_fields: BTreeMap::new(),
            max_steps: 50_000,
        }
    }
}

impl DalvikVm {
    pub fn alloc_object(&mut self, class_name: impl Into<String>) -> DalvikValue {
        let id = self.next_object_id;
        self.next_object_id += 1;
        DalvikValue::Object {
            id,
            class_name: class_name.into(),
        }
    }

    pub fn execute_method(
        &mut self,
        dex: &DexFile,
        method: &DexEncodedMethod,
        args: &[DalvikValue],
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
    ) -> Result<DalvikValue, DexError> {
        self.execute_method_depth(dex, method, args, bridge, trace, 0)
    }

    fn execute_method_depth(
        &mut self,
        dex: &DexFile,
        method: &DexEncodedMethod,
        args: &[DalvikValue],
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
        depth: usize,
    ) -> Result<DalvikValue, DexError> {
        if depth > 24 {
            return Err(DexError::ExecutionError("profundidade de chamada excedida".into()));
        }
        let Some(ref code) = method.code else {
            return Ok(DalvikValue::Void);
        };

        let reg_count = (code.registers_size as usize).max(args.len()).max(1);
        let mut regs = vec![DalvikValue::Null; reg_count];
        let in_start = reg_count.saturating_sub(code.ins_size as usize);
        for (i, arg) in args.iter().enumerate() {
            if in_start + i < regs.len() {
                regs[in_start + i] = arg.clone();
            }
        }

        let mut pc: usize = 0;
        let mut last_result = DalvikValue::Void;

        while pc < code.insns.len() {
            if trace.instructions_executed >= self.max_steps {
                return Err(DexError::ExecutionError(
                    "limite de instruções da VM atingido".into(),
                ));
            }
            trace.instructions_executed += 1;

            let (instr, width) = decode_instruction(&code.insns, pc)?;
            let mut next_pc = pc + width;

            match instr {
                DalvikInstruction::Nop => {}
                DalvikInstruction::Move { dst, src } => {
                    regs[dst as usize] = regs.get(src as usize).cloned().unwrap_or(DalvikValue::Null);
                }
                DalvikInstruction::MoveResult { dst } => {
                    regs[dst as usize] = last_result.clone();
                }
                DalvikInstruction::ReturnVoid => return Ok(DalvikValue::Void),
                DalvikInstruction::Return { reg } => {
                    return Ok(regs.get(reg as usize).cloned().unwrap_or(DalvikValue::Null));
                }
                DalvikInstruction::ConstInt { dst, value } => {
                    regs[dst as usize] = DalvikValue::Int(value);
                }
                DalvikInstruction::ConstLong { dst, value } => {
                    regs[dst as usize] = DalvikValue::Long(value);
                }
                DalvikInstruction::ConstString { dst, string_idx } => {
                    let s = dex
                        .strings
                        .get(string_idx as usize)
                        .cloned()
                        .unwrap_or_default();
                    regs[dst as usize] = DalvikValue::String(s);
                }
                DalvikInstruction::ConstClass { dst, type_idx } => {
                    let t = dex
                        .types
                        .get(type_idx as usize)
                        .cloned()
                        .unwrap_or_default();
                    regs[dst as usize] = DalvikValue::String(t);
                }
                DalvikInstruction::CheckCast { .. } => {}
                DalvikInstruction::InstanceOf { dst, obj, .. } => {
                    let is_obj = !matches!(regs[obj as usize], DalvikValue::Null | DalvikValue::Void);
                    regs[dst as usize] = DalvikValue::Int(i32::from(is_obj));
                }
                DalvikInstruction::ArrayLength { dst, .. } => {
                    regs[dst as usize] = DalvikValue::Int(0);
                }
                DalvikInstruction::NewInstance { dst, type_idx }
                | DalvikInstruction::NewArray { dst, type_idx, .. } => {
                    let cls = dex
                        .types
                        .get(type_idx as usize)
                        .cloned()
                        .unwrap_or_else(|| "Ljava/lang/Object;".into());
                    regs[dst as usize] = self.alloc_object(cls);
                }
                DalvikInstruction::Throw { reg } => {
                    return Err(DexError::ExecutionError(format!(
                        "exceção lançada em Dalvik: {}",
                        regs.get(reg as usize).map(DalvikValue::as_display).unwrap_or_default()
                    )));
                }
                DalvikInstruction::Aget { dst, .. } => {
                    regs[dst as usize] = DalvikValue::Null;
                }
                DalvikInstruction::Aput { .. } => {}
                DalvikInstruction::Goto { offset } => {
                    next_pc = apply_branch(pc, offset)?;
                }
                DalvikInstruction::IfTest { cond, a, b, offset } => {
                    let va = regs[a as usize].as_int();
                    let vb = regs[b as usize].as_int();
                    if eval_cond(cond, va, vb) {
                        next_pc = apply_branch(pc, offset)?;
                    }
                }
                DalvikInstruction::IfTestZero { cond, reg, offset } => {
                    let v = regs[reg as usize].as_int();
                    if eval_cond(cond, v, 0) {
                        next_pc = apply_branch(pc, offset)?;
                    }
                }
                DalvikInstruction::Iget { dst, obj, field_idx } => {
                    let key = field_key(dex, field_idx);
                    if let DalvikValue::Object { id, .. } = &regs[obj as usize] {
                        let val = self
                            .instance_fields
                            .get(&(*id, key))
                            .cloned()
                            .unwrap_or(DalvikValue::Int(0));
                        regs[dst as usize] = val;
                    }
                }
                DalvikInstruction::Iput { src, obj, field_idx } => {
                    let key = field_key(dex, field_idx);
                    if let DalvikValue::Object { id, .. } = &regs[obj as usize] {
                        self.instance_fields
                            .insert((*id, key), regs[src as usize].clone());
                    }
                }
                DalvikInstruction::Sget { dst, field_idx } => {
                    let key = field_key(dex, field_idx);
                    let val = self
                        .static_fields
                        .get(&key)
                        .cloned()
                        .unwrap_or(DalvikValue::Int(0));
                    regs[dst as usize] = val;
                }
                DalvikInstruction::Sput { src, field_idx } => {
                    let key = field_key(dex, field_idx);
                    self.static_fields.insert(key, regs[src as usize].clone());
                }
                DalvikInstruction::IntBin { op, dst, lhs, rhs } => {
                    let a = regs[lhs as usize].as_int();
                    let b = regs[rhs as usize].as_int();
                    regs[dst as usize] = DalvikValue::Int(eval_int_bin(op, a, b)?);
                }
                DalvikInstruction::IntBinLit { op, dst, lhs, imm } => {
                    let a = regs[lhs as usize].as_int();
                    regs[dst as usize] = DalvikValue::Int(eval_int_bin(op, a, imm)?);
                }
                DalvikInstruction::Invoke {
                    kind,
                    method_idx,
                    args: reg_indices,
                } => {
                    let call_args: Vec<DalvikValue> = reg_indices
                        .iter()
                        .map(|&r| regs.get(r as usize).cloned().unwrap_or(DalvikValue::Null))
                        .collect();
                    last_result = self.dispatch_invoke(
                        dex,
                        kind,
                        method_idx,
                        &call_args,
                        bridge,
                        trace,
                        depth,
                    )?;
                }
            }

            pc = next_pc;
        }

        Ok(DalvikValue::Void)
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_invoke(
        &mut self,
        dex: &DexFile,
        kind: InvokeKind,
        method_idx: u16,
        call_args: &[DalvikValue],
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
        depth: usize,
    ) -> Result<DalvikValue, DexError> {
        let Some(method_meta) = dex.methods.get(method_idx as usize).cloned() else {
            return Ok(DalvikValue::Void);
        };

        // 1. Tenta resolver método implementado dentro do próprio DEX (exceto super explícito de Framework).
        if kind != InvokeKind::Super {
            if let Ok((_, target)) = dex.find_method_in_class(&method_meta.class_type, &method_meta.name) {
                if target.code.is_some() {
                    return self.execute_method_depth(
                        dex,
                        &target,
                        call_args,
                        bridge,
                        trace,
                        depth + 1,
                    );
                }
            }
        }

        // 2. Delega para os stubs do Android Framework / JDK.
        match bridge.on_invoke(kind, &method_meta.class_type, &method_meta.name, call_args) {
            HostCallOutcome::Handled(val) => Ok(val),
            HostCallOutcome::Unhandled => {
                let sig = dex.method_display(method_idx as u32);
                if !trace.unhandled_calls.contains(&sig) && trace.unhandled_calls.len() < 64 {
                    trace.unhandled_calls.push(sig);
                }
                Ok(DalvikValue::Void)
            }
        }
    }
}

fn field_key(dex: &DexFile, field_idx: u16) -> String {
    dex.fields
        .get(field_idx as usize)
        .map(|f| format!("{}->{}", f.class_type, f.name))
        .unwrap_or_else(|| format!("field#{field_idx}"))
}

fn apply_branch(pc: usize, offset: i32) -> Result<usize, DexError> {
    let target = (pc as isize) + (offset as isize);
    usize::try_from(target).map_err(|_| DexError::OutOfBounds("branch target negativo"))
}

fn eval_cond(cond: BranchCond, a: i32, b: i32) -> bool {
    match cond {
        BranchCond::Eq => a == b,
        BranchCond::Ne => a != b,
        BranchCond::Lt => a < b,
        BranchCond::Ge => a >= b,
        BranchCond::Gt => a > b,
        BranchCond::Le => a <= b,
    }
}

fn eval_int_bin(op: IntBinOp, a: i32, b: i32) -> Result<i32, DexError> {
    match op {
        IntBinOp::Add => Ok(a.wrapping_add(b)),
        IntBinOp::Sub => Ok(a.wrapping_sub(b)),
        IntBinOp::Mul => Ok(a.wrapping_mul(b)),
        IntBinOp::Div => a
            .checked_div(b)
            .ok_or_else(|| DexError::ExecutionError("divisão por zero".into())),
        IntBinOp::Rem => a
            .checked_rem(b)
            .ok_or_else(|| DexError::ExecutionError("resto por zero".into())),
    }
}
