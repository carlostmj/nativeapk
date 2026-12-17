use std::collections::{BTreeMap, BTreeSet};

use crate::error::DexError;
use crate::file::{DexEncodedMethod, DexFile};
use crate::opcode::{
    decode_instruction, BranchCond, CmpKind, DalvikInstruction, FloatBinOp, IntBinOp, InvokeKind,
    UnaryOp,
};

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

    pub fn as_long(&self) -> i64 {
        match self {
            Self::Long(v) => *v,
            Self::Int(v) => *v as i64,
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
    fn on_method_entered(&mut self, _class_desc: &str) {}

    fn on_invoke(
        &mut self,
        kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome;

    fn on_invoke_with_arrays(
        &mut self,
        kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
        _arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        self.on_invoke(kind, class_desc, method_name, args)
    }
}

#[derive(Debug, Clone, Default)]
pub struct VmExecutionTrace {
    pub instructions_executed: usize,
    pub unhandled_calls: Vec<String>,
    pub recent_calls: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DalvikVm {
    next_object_id: u32,
    instance_fields: BTreeMap<(u32, String), DalvikValue>,
    static_fields: BTreeMap<String, DalvikValue>,
    arrays: BTreeMap<u32, Vec<DalvikValue>>,
    initialized_classes: BTreeSet<String>,
    constructor_targets: BTreeMap<u32, String>,
    instance_of_cache: BTreeMap<(String, String), bool>,
    class_superclasses: BTreeMap<String, Option<String>>,
    dex_pool_key: Vec<usize>,
    started_threads: BTreeSet<u32>,
    pub max_steps: usize,
}

impl Default for DalvikVm {
    fn default() -> Self {
        Self {
            next_object_id: 1,
            instance_fields: BTreeMap::new(),
            static_fields: BTreeMap::new(),
            arrays: BTreeMap::new(),
            initialized_classes: BTreeSet::new(),
            constructor_targets: BTreeMap::new(),
            instance_of_cache: BTreeMap::new(),
            class_superclasses: BTreeMap::new(),
            dex_pool_key: Vec::new(),
            started_threads: BTreeSet::new(),
            max_steps: 50_000,
        }
    }
}

impl DalvikVm {
    pub fn set_instance_field(
        &mut self,
        object: &DalvikValue,
        class_desc: &str,
        field_name: &str,
        value: DalvikValue,
    ) {
        if let DalvikValue::Object { id, .. } = object {
            self.instance_fields
                .insert((*id, format!("{class_desc}->{field_name}")), value);
        }
    }

    pub fn set_static_field(&mut self, class_desc: &str, field_name: &str, val: DalvikValue) {
        self.static_fields
            .insert(format!("{class_desc}->{field_name}"), val);
    }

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
        self.execute_method_multi(std::slice::from_ref(dex), 0, method, args, bridge, trace)
    }

    pub fn execute_method_multi(
        &mut self,
        dex_pool: &[DexFile],
        start_dex: usize,
        method: &DexEncodedMethod,
        args: &[DalvikValue],
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
    ) -> Result<DalvikValue, DexError> {
        let pool_key: Vec<usize> = dex_pool.iter().map(|dex| dex as *const DexFile as usize).collect();
        if pool_key != self.dex_pool_key {
            self.class_superclasses.clear();
            self.instance_of_cache.clear();
            for dex in dex_pool {
                for class in &dex.classes {
                    self.class_superclasses
                        .insert(class.class_name.clone(), class.superclass_name.clone());
                }
            }
            self.dex_pool_key = pool_key;
        }
        self.execute_method_depth(dex_pool, start_dex, method, args, bridge, trace, 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_method_depth(
        &mut self,
        dex_pool: &[DexFile],
        cur_dex: usize,
        method: &DexEncodedMethod,
        args: &[DalvikValue],
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
        depth: usize,
    ) -> Result<DalvikValue, DexError> {
        if depth > 24 {
            return Err(DexError::ExecutionError("profundidade de chamada excedida".into()));
        }
        let Some(dex) = dex_pool.get(cur_dex) else {
            return Ok(DalvikValue::Void);
        };
        let Some(ref code) = method.code else {
            return Ok(DalvikValue::Void);
        };
        if let Some(method_meta) = dex.methods.get(method.method_idx as usize) {
            bridge.on_method_entered(&method_meta.class_type);
        }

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
        let mut pending_exception = DalvikValue::Null;

        while pc < code.insns.len() {
            if trace.instructions_executed >= self.max_steps {
                return Err(DexError::ExecutionError(format!(
                    "limite de instrucoes da VM atingido em {} (pc={pc}, total={})",
                    dex.method_display(method.method_idx as u32),
                    trace.instructions_executed
                )));
            }
            trace.instructions_executed += 1;
            if trace.instructions_executed % 250_000 == 0
                && std::env::var_os("NA_TRACE_VM").is_some()
            {
                eprintln!(
                    "[na-vm] steps={} method={} pc={pc}",
                    trace.instructions_executed,
                    dex.method_display(method.method_idx as u32)
                );
            }

            let (instr, width) = decode_instruction(&code.insns, pc)?;
            let mut next_pc = pc + width;

            let step_res: Result<Option<DalvikValue>, DexError> = (|| {
                match instr {
                    DalvikInstruction::Nop => {}
                    DalvikInstruction::Move { dst, src } => {
                        regs[dst as usize] =
                            regs.get(src as usize).cloned().unwrap_or(DalvikValue::Null);
                    }
                    DalvikInstruction::MoveResult { dst } => {
                        regs[dst as usize] = last_result.clone();
                    }
                    DalvikInstruction::MoveException { dst } => {
                        regs[dst as usize] = pending_exception.clone();
                    }
                    DalvikInstruction::ReturnVoid => return Ok(Some(DalvikValue::Void)),
                    DalvikInstruction::Return { reg } => {
                        return Ok(Some(
                            regs.get(reg as usize).cloned().unwrap_or(DalvikValue::Null),
                        ));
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
                    DalvikInstruction::InstanceOf { dst, obj, type_idx } => {
                        let target = dex.types.get(type_idx as usize).map(String::as_str).unwrap_or("");
                        let is_obj = is_instance_of_value(
                            &regs[obj as usize],
                            target,
                            &mut self.instance_of_cache,
                            &self.class_superclasses,
                        );
                        regs[dst as usize] = DalvikValue::Int(i32::from(is_obj));
                    }
                    DalvikInstruction::ArrayLength { dst, arr } => {
                        let len = match &regs[arr as usize] {
                            DalvikValue::Object { id, .. } => {
                                self.arrays.get(id).map(|v| v.len() as i32).unwrap_or(0)
                            }
                            _ => 0,
                        };
                        regs[dst as usize] = DalvikValue::Int(len);
                    }
                    DalvikInstruction::NewInstance { dst, type_idx } => {
                        let cls = dex
                            .types
                            .get(type_idx as usize)
                            .cloned()
                            .unwrap_or_else(|| "Ljava/lang/Object;".into());
                        self.ensure_clinit(dex_pool, cur_dex, &cls, bridge, trace, depth)?;
                        regs[dst as usize] = self.alloc_object(cls);
                    }
                    DalvikInstruction::NewArray {
                        dst,
                        len_reg,
                        type_idx,
                    } => {
                        let cls = dex
                            .types
                            .get(type_idx as usize)
                            .cloned()
                            .unwrap_or_else(|| "[Ljava/lang/Object;".into());
                        let len = regs
                            .get(len_reg as usize)
                            .map(DalvikValue::as_int)
                            .unwrap_or(0)
                            .clamp(0, 4096) as usize;
                        let arr_val = self.alloc_object(cls);
                        if let DalvikValue::Object { id, .. } = &arr_val {
                            self.arrays.insert(*id, vec![DalvikValue::Int(0); len]);
                        }
                        regs[dst as usize] = arr_val;
                    }
                    DalvikInstruction::FilledNewArray { type_idx, elements } => {
                        let cls = dex
                            .types
                            .get(type_idx as usize)
                            .cloned()
                            .unwrap_or_else(|| "[I".into());
                        let arr_val = self.alloc_object(cls);
                        if let DalvikValue::Object { id, .. } = &arr_val {
                            let vals: Vec<DalvikValue> = elements
                                .iter()
                                .map(|&r| regs.get(r as usize).cloned().unwrap_or(DalvikValue::Int(0)))
                                .collect();
                            self.arrays.insert(*id, vals);
                        }
                        last_result = arr_val;
                    }
                    DalvikInstruction::Cmp { kind, dst, lhs, rhs } => {
                        let v = match kind {
                            CmpKind::Long => {
                                let a = regs[lhs as usize].as_long();
                                let b = regs[rhs as usize].as_long();
                                a.cmp(&b) as i32
                            }
                            CmpKind::FloatLt | CmpKind::DoubleLt | CmpKind::FloatGt | CmpKind::DoubleGt => {
                                let a = as_float(&regs[lhs as usize]);
                                let b = as_float(&regs[rhs as usize]);
                                if a < b { -1 } else if a > b { 1 } else { 0 }
                            }
                        };
                        regs[dst as usize] = DalvikValue::Int(v);
                    }
                    DalvikInstruction::Throw { reg } => {
                        let exc = regs.get(reg as usize).cloned().unwrap_or(DalvikValue::Null);
                        let class_name = match &exc {
                            DalvikValue::Object { class_name, .. } => class_name.clone(),
                            _ => "Ljava/lang/Throwable;".into(),
                        };
                        return Err(DexError::ThrownObject {
                            class_name,
                            display: exc.as_display(),
                        });
                    }
                    DalvikInstruction::Aget { dst, arr, idx } => {
                        let i = regs[idx as usize].as_int().max(0) as usize;
                        let val = match &regs[arr as usize] {
                            DalvikValue::Object { id, .. } => self
                                .arrays
                                .get(id)
                                .and_then(|v| v.get(i))
                                .cloned()
                                .unwrap_or(DalvikValue::Int(0)),
                            _ => DalvikValue::Int(0),
                        };
                        regs[dst as usize] = val;
                    }
                    DalvikInstruction::Aput { src, arr, idx } => {
                        let i = regs[idx as usize].as_int().max(0) as usize;
                        if let DalvikValue::Object { id, .. } = &regs[arr as usize] {
                            if let Some(vec) = self.arrays.get_mut(id) {
                                if i < vec.len() {
                                    vec[i] = regs[src as usize].clone();
                                }
                            }
                        }
                    }
                    DalvikInstruction::Goto { offset } => {
                        next_pc = apply_branch(pc, offset)?;
                    }
                    DalvikInstruction::PackedSwitch { reg, payload_offset } => {
                        let payload = pc as i64 + payload_offset as i64;
                        if let Ok(payload) = usize::try_from(payload) {
                            if code.insns.get(payload) == Some(&0x0100) {
                                let size = code.insns.get(payload + 1).copied().unwrap_or(0) as usize;
                                let first_key = read_i32_units(&code.insns, payload + 2).unwrap_or(0);
                                let key = regs.get(reg as usize).map(DalvikValue::as_int).unwrap_or(0);
                                let index = key.wrapping_sub(first_key);
                                if index >= 0 && (index as usize) < size {
                                    if let Some(offset) = read_i32_units(&code.insns, payload + 4 + index as usize * 2) {
                                        next_pc = apply_branch(pc, offset)?;
                                    }
                                }
                            }
                        }
                    }
                    DalvikInstruction::SparseSwitch { reg, payload_offset } => {
                        let payload = pc as i64 + payload_offset as i64;
                        if let Ok(payload) = usize::try_from(payload) {
                            if code.insns.get(payload) == Some(&0x0200) {
                                let size = code.insns.get(payload + 1).copied().unwrap_or(0) as usize;
                                let key = regs.get(reg as usize).map(DalvikValue::as_int).unwrap_or(0);
                                let keys_start = payload + 2;
                                let targets_start = keys_start + size * 2;
                                for index in 0..size {
                                    if read_i32_units(&code.insns, keys_start + index * 2) == Some(key) {
                                        if let Some(offset) = read_i32_units(&code.insns, targets_start + index * 2) {
                                            next_pc = apply_branch(pc, offset)?;
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    DalvikInstruction::IfTest { cond, a, b, offset } => {
                        if eval_pair_cond(cond, &regs[a as usize], &regs[b as usize]) {
                            next_pc = apply_branch(pc, offset)?;
                        }
                    }
                    DalvikInstruction::IfTestZero { cond, reg, offset } => {
                        let v = as_branch_i32(&regs[reg as usize]);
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
                        if let Some(f) = dex.fields.get(field_idx as usize) {
                            let cls = f.class_type.clone();
                            self.ensure_clinit(dex_pool, cur_dex, &cls, bridge, trace, depth)?;
                        }
                        let key = field_key(dex, field_idx);
                        let val = self
                            .static_fields
                            .get(&key)
                            .cloned()
                            .unwrap_or(DalvikValue::Int(0));
                        regs[dst as usize] = val;
                    }
                    DalvikInstruction::Sput { src, field_idx } => {
                        if let Some(f) = dex.fields.get(field_idx as usize) {
                            let cls = f.class_type.clone();
                            self.ensure_clinit(dex_pool, cur_dex, &cls, bridge, trace, depth)?;
                        }
                        let key = field_key(dex, field_idx);
                        self.static_fields.insert(key, regs[src as usize].clone());
                    }
                    DalvikInstruction::Unary { op, dst, src } => {
                        let v = regs.get(src as usize).cloned().unwrap_or(DalvikValue::Int(0));
                        regs[dst as usize] = eval_unary(op, v);
                    }
                    DalvikInstruction::IntBin { op, dst, lhs, rhs } => {
                        let a = regs[lhs as usize].as_int();
                        let b = regs[rhs as usize].as_int();
                        regs[dst as usize] = DalvikValue::Int(eval_int_bin(op, a, b)?);
                    }
                    DalvikInstruction::FloatBin { op, dst, lhs, rhs } => {
                        let a = as_float(&regs[lhs as usize]);
                        let b = as_float(&regs[rhs as usize]);
                        regs[dst as usize] = DalvikValue::Float(eval_float_bin(op, a, b));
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
                            dex_pool,
                            cur_dex,
                            kind,
                            method_idx,
                            &call_args,
                            bridge,
                            trace,
                            depth,
                        )?;
                    }
                }
                Ok(None)
            })();

            match step_res {
                Ok(Some(ret)) => return Ok(ret),
                Ok(None) => pc = next_pc,
                Err(DexError::ThrownObject {
                    class_name,
                    display,
                }) => {
                    if let Some(catch_pc) = find_catch_handler(dex, &code.tries, pc as u32, &class_name) {
                        pending_exception = self.alloc_object(class_name);
                        pc = catch_pc;
                    } else {
                        return Err(DexError::ThrownObject {
                            class_name,
                            display,
                        });
                    }
                }
                Err(e) => return Err(e),
            }
        }

        Ok(DalvikValue::Void)
    }

    #[allow(clippy::too_many_arguments)]
    fn instantiate_class_zero_arg(
        &mut self,
        dex_pool: &[DexFile],
        cur_dex: usize,
        cls_desc: &str,
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
        depth: usize,
    ) -> Result<DalvikValue, DexError> {
        self.ensure_clinit(dex_pool, cur_dex, cls_desc, bridge, trace, depth)?;
        let instance = self.alloc_object(cls_desc.to_string());
        let empty_params: [String; 0] = [];
        if let (Some((target_dex, init_m)), _) = resolve_method_in_pool(
            dex_pool,
            cur_dex,
            cls_desc,
            "<init>",
            Some(("V", &empty_params)),
        ) {
            if init_m.code.is_some() {
                let _ = self.execute_method_depth(
                    dex_pool,
                    target_dex,
                    &init_m,
                    std::slice::from_ref(&instance),
                    bridge,
                    trace,
                    depth + 1,
                )?;
            }
        }
        Ok(instance)
    }

    fn ensure_clinit(
        &mut self,
        dex_pool: &[DexFile],
        cur_dex: usize,
        class_desc: &str,
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
        depth: usize,
    ) -> Result<(), DexError> {
        if !self.initialized_classes.insert(class_desc.to_string()) {
            return Ok(());
        }
        if depth >= 24 {
            return Ok(());
        }
        if let (Some((target_dex, clinit)), _) =
            resolve_method_in_pool(dex_pool, cur_dex, class_desc, "<clinit>", None)
        {
            if clinit.code.is_some() {
                let _ = self.execute_method_depth(
                    dex_pool,
                    target_dex,
                    &clinit,
                    &[],
                    bridge,
                    trace,
                    depth + 1,
                )?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_invoke(
        &mut self,
        dex_pool: &[DexFile],
        cur_dex: usize,
        kind: InvokeKind,
        method_idx: u16,
        call_args: &[DalvikValue],
        bridge: &mut dyn DalvikHostBridge,
        trace: &mut VmExecutionTrace,
        depth: usize,
    ) -> Result<DalvikValue, DexError> {
        let dex = &dex_pool[cur_dex];
        let Some(method_meta) = dex.methods.get(method_idx as usize).cloned() else {
            return Ok(DalvikValue::Void);
        };
        let mut sig = dex.method_display(method_idx as u32);
        if std::env::var_os("NA_TRACE_THREADS").is_some()
            && (method_meta.class_type == "Ljava/lang/Thread;" || method_meta.name == "start")
        {
            eprintln!("[na-thread] {kind:?} {} args={call_args:?}", dex.method_display(method_idx as u32));
        }
        if std::env::var_os("NA_TRACE_MESSAGES").is_some()
            && (method_meta.class_type == "Landroid/os/Message;"
                || method_meta.class_type == "Landroid/os/Handler;"
                || method_meta.name == "sendToTarget")
        {
            let p = dex.protos.get(method_meta.proto_idx as usize);
            eprintln!("[na-message] {kind:?} {} proto={p:?} args={call_args:?}", dex.method_display(method_idx as u32));
        }
        if (method_meta.name == "k" || (method_meta.class_type == "Lz;" && method_meta.name == "<init>"))
            && std::env::var_os("NA_TRACE_CALLS").is_some()
        {
            eprintln!("[na-call] {kind:?} {} args={call_args:?}", dex.method_display(method_idx as u32));
        }
        if method_meta.name == "<init>" || method_meta.name == "getProperty" {
            if let Some(a1) = call_args.get(1).or_else(|| call_args.first()) {
                sig.push_str(&format!(" [arg={}]", a1.as_display()));
            }
        }
        if trace.recent_calls.len() >= 20 {
            trace.recent_calls.remove(0);
        }
        trace.recent_calls.push(sig);
        if kind == InvokeKind::Static {
            self.ensure_clinit(dex_pool, cur_dex, &method_meta.class_type, bridge, trace, depth)?;
        }

        let expected_sig = dex
            .protos
            .get(method_meta.proto_idx as usize)
            .map(|p| (p.return_type.as_str(), p.params.as_slice()));

        // A platform AssetFileHandle can have an abstract list() in its base
        // type and an Android implementation that needs an AssetManager. For
        // a classpath root handle without one, the safe result is an empty list.
        if method_meta.name == "k"
            && expected_sig.is_some_and(|(ret, _)| ret.starts_with("["))
            && method_def_has_no_code(dex, method_idx)
        {
            if let Some(DalvikValue::Object { id, class_name }) = call_args.first() {
                if has_null_android_asset_manager(dex_pool, class_name, *id, &self.instance_fields) {
                    let value = self.alloc_object(expected_sig.unwrap().0.to_string());
                    if let DalvikValue::Object { id, .. } = &value {
                        self.arrays.insert(*id, Vec::new());
                    }
                    return Ok(value);
                }
            }
        }

        // DEX shims sometimes subclass platform streams and reimplement
        // toByteArray() by reading Android's private buffer fields. Those
        // fields live in the host stub, so route the operation through it.
        if method_meta.name == "toByteArray" {
            if let Some(DalvikValue::Object { class_name, .. }) = call_args.first() {
                let mut current = Some(class_name.as_str());
                while let Some(class) = current {
                    if class == "Ljava/io/ByteArrayOutputStream;" {
                        if let HostCallOutcome::Handled(value) = bridge.on_invoke_with_arrays(
                            InvokeKind::Virtual,
                            "Ljava/io/ByteArrayOutputStream;",
                            "toByteArray",
                            call_args,
                            &mut self.arrays,
                        ) {
                            return Ok(value);
                        }
                        break;
                    }
                    current = self.class_superclasses.get(class).and_then(Option::as_deref);
                }
            }
        }

        // 1. Tenta resolver método em todos os classes*.dex carregados (multi-DEX):
        //    - Para Virtual/Interface, prioriza a classe concreta do receptor (dispatch polimórfico real).
        //    - Para Direct/Static/Super (e fallback), usa a classe declarada no method_idx.
        let mut ext_super: Option<String> = None;
        if matches!(kind, InvokeKind::Virtual | InvokeKind::Interface) {
            if let Some(DalvikValue::Object { class_name, .. }) = call_args.first() {
                if class_name != &method_meta.class_type {
                    let (found, sup) = resolve_method_in_pool(
                        dex_pool,
                        cur_dex,
                        class_name,
                        &method_meta.name,
                        expected_sig,
                    );
                    if let Some((target_dex, target)) = found {
                        if target.code.is_some() {
                            return self.execute_method_depth(
                                dex_pool,
                                target_dex,
                                &target,
                                call_args,
                                bridge,
                                trace,
                                depth + 1,
                            );
                        }
                    }
                    ext_super = sup;
                }
            }
        }
        let (found_decl, sup_decl) = resolve_method_in_pool(
            dex_pool,
            cur_dex,
            &method_meta.class_type,
            &method_meta.name,
            expected_sig,
        );
        if let Some((target_dex, target)) = found_decl {
            if target.code.is_some() {
                return self.execute_method_depth(
                    dex_pool,
                    target_dex,
                    &target,
                    call_args,
                    bridge,
                    trace,
                    depth + 1,
                );
            }
        }
        if ext_super.is_none() {
            ext_super = sup_decl;
        }

        // Run Java Thread subclasses on the Dalvik event thread until the
        // Android Looper bridge takes over their queued callbacks.
        if method_meta.name == "start"
            && (method_meta.class_type == "Ljava/lang/Thread;"
                || ext_super.as_deref() == Some("Ljava/lang/Thread;"))
        {
            if let Some(DalvikValue::Object { id, class_name }) = call_args.first() {
                if self.started_threads.insert(*id) {
                    if let HostCallOutcome::Handled(value) = bridge.on_invoke_with_arrays(
                        kind,
                        &method_meta.class_type,
                        &method_meta.name,
                        call_args,
                        &mut self.arrays,
                    ) {
                        return Ok(value);
                    }
                    let (run_method, _) = resolve_method_in_pool(
                        dex_pool,
                        cur_dex,
                        class_name,
                        "run",
                        None,
                    );
                    if let Some((run_dex, run_method)) = run_method {
                        if run_method.code.is_some() {
                            return self.execute_method_depth(
                                dex_pool,
                                run_dex,
                                &run_method,
                                call_args,
                                bridge,
                                trace,
                                depth + 1,
                            );
                        }
                    }
                }
            }
            return Ok(DalvikValue::Void);
        }

        // 2. Reflexão básica Java (`Class.forName` / `Class.newInstance` / `Class.getConstructor` / `Constructor.newInstance`).
        if method_meta.class_type == "Ljava/lang/Class;"
            && matches!(method_meta.name.as_str(), "forName" | "newInstance" | "getConstructor" | "getDeclaredConstructor")
        {
            let cls_desc = match call_args.first() {
                Some(DalvikValue::String(s)) => DexFile::to_descriptor(s),
                Some(DalvikValue::Object { class_name, .. }) => class_name.clone(),
                _ => "Ljava/lang/Object;".into(),
            };
            if method_meta.name == "forName" {
                return Ok(DalvikValue::String(cls_desc));
            }
            if method_meta.name == "getConstructor" || method_meta.name == "getDeclaredConstructor" {
                let ctor = self.alloc_object("Ljava/lang/reflect/Constructor;");
                if let DalvikValue::Object { id, .. } = &ctor {
                    self.constructor_targets.insert(*id, cls_desc);
                }
                return Ok(ctor);
            }
            return self.instantiate_class_zero_arg(dex_pool, cur_dex, &cls_desc, bridge, trace, depth);
        }
        if method_meta.class_type == "Ljava/lang/reflect/Constructor;"
            && method_meta.name == "newInstance"
        {
            let cls_desc = match call_args.first() {
                Some(DalvikValue::Object { id, .. }) => self
                    .constructor_targets
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| "Ljava/lang/Object;".into()),
                _ => "Ljava/lang/Object;".into(),
            };
            return self.instantiate_class_zero_arg(dex_pool, cur_dex, &cls_desc, bridge, trace, depth);
        }

        // 3. Delega para os stubs do Android Framework / JDK (incluindo fallback para superclasse externa como Enum/Activity).
        match bridge.on_invoke_with_arrays(
            kind,
            &method_meta.class_type,
            &method_meta.name,
            call_args,
            &mut self.arrays,
        ) {
            HostCallOutcome::Handled(val) => Ok(val),
            HostCallOutcome::Unhandled => {
                if let Some(ref sup) = ext_super {
                    if let HostCallOutcome::Handled(val) = bridge.on_invoke_with_arrays(
                        kind,
                        sup,
                        &method_meta.name,
                        call_args,
                        &mut self.arrays,
                    ) {
                        return Ok(val);
                    }
                }
                let sig = dex.method_display(method_idx as u32);
                if !trace.unhandled_calls.contains(&sig) && trace.unhandled_calls.len() < 64 {
                    trace.unhandled_calls.push(sig);
                }
                let return_type = dex
                    .protos
                    .get(method_meta.proto_idx as usize)
                    .map(|proto| proto.return_type.as_str())
                    .unwrap_or("V");
                if return_type.starts_with('[') {
                    let value = self.alloc_object(return_type.to_string());
                    if let DalvikValue::Object { id, .. } = &value {
                        self.arrays.insert(*id, Vec::new());
                    }
                    Ok(value)
                } else {
                    Ok(default_value_for_type(return_type))
                }
            }
        }
    }
}

fn default_value_for_type(descriptor: &str) -> DalvikValue {
    match descriptor {
        "V" => DalvikValue::Void,
        "J" => DalvikValue::Long(0),
        "F" => DalvikValue::Float(0.0),
        "D" => DalvikValue::Long(0),
        "Z" | "B" | "C" | "S" | "I" => DalvikValue::Int(0),
        _ => DalvikValue::Null,
    }
}

fn method_def_has_no_code(dex: &DexFile, method_idx: u16) -> bool {
    dex.classes.iter().find_map(|class| {
        dex.parse_class_data(class).ok().and_then(|data| {
            data.direct_methods.into_iter().chain(data.virtual_methods)
                .find(|method| method.method_idx == method_idx as u32)
                .map(|method| method.code.is_none())
        })
    }).unwrap_or(false)
}

fn has_null_android_asset_manager(
    dex_pool: &[DexFile],
    class_name: &str,
    object_id: u32,
    fields: &BTreeMap<(u32, String), DalvikValue>,
) -> bool {
    for dex in dex_pool {
        let Some(class) = dex.find_class(class_name) else { continue };
        let Ok(data) = dex.parse_class_data(class) else { continue };
        for encoded in data.instance_fields {
            let Some(field) = dex.fields.get(encoded.field_idx as usize) else { continue };
            if field.field_type != "Landroid/content/res/AssetManager;" { continue; }
            let value = fields.get(&(object_id, field_key(dex, encoded.field_idx as u16)));
            return value.is_none_or(|value| matches!(value, DalvikValue::Null | DalvikValue::Int(0)));
        }
    }
    false
}

fn is_instance_of_value(
    value: &DalvikValue,
    target: &str,
    cache: &mut BTreeMap<(String, String), bool>,
    class_superclasses: &BTreeMap<String, Option<String>>,
) -> bool {
    match value {
        DalvikValue::Null | DalvikValue::Void | DalvikValue::Int(_) | DalvikValue::Long(_) | DalvikValue::Float(_) => false,
        DalvikValue::String(_) => matches!(
            target,
            "Ljava/lang/String;"
                | "Ljava/lang/CharSequence;"
                | "Ljava/lang/Comparable;"
                | "Ljava/io/Serializable;"
                | "Ljava/lang/Object;"
        ),
        DalvikValue::Object { class_name, .. } => {
            let key = (class_name.clone(), target.to_string());
            if let Some(is_match) = cache.get(&key) {
                return *is_match;
            }
            if class_name == target {
                cache.insert(key, true);
                return true;
            }
            if class_name.starts_with('[') {
                let is_match = matches!(
                    target,
                    "Ljava/lang/Object;" | "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;"
                );
                cache.insert(key, is_match);
                return is_match;
            }
            if target == "Ljava/lang/Object;" {
                cache.insert(key, true);
                return true;
            }
            let mut current = Some(class_name.as_str());
            for _ in 0..32 {
                let Some(name) = current else { break };
                current = class_superclasses.get(name).and_then(Option::as_deref);
                if current == Some(target) {
                    cache.insert(key, true);
                    return true;
                }
            }
            cache.insert(key, false);
            false
        }
    }
}

fn resolve_method_in_pool(
    dex_pool: &[DexFile],
    preferred_dex: usize,
    start_class: &str,
    method_name: &str,
    expected_sig: Option<(&str, &[String])>,
) -> (Option<(usize, DexEncodedMethod)>, Option<String>) {
    let mut current = Some(start_class.to_string());
    let mut hops = 0usize;
    let is_ctor_or_clinit = method_name == "<init>" || method_name == "<clinit>";
    while let Some(cur_name) = current {
        if hops > 16 {
            break;
        }
        hops += 1;
        let mut found_cls = None;
        for idx in std::iter::once(preferred_dex).chain((0..dex_pool.len()).filter(|&i| i != preferred_dex)) {
            if let Some(cls) = dex_pool[idx].find_class(&cur_name).cloned() {
                if let Ok((_, m)) = dex_pool[idx].find_method_in_single_class_by_sig(
                    &cur_name,
                    method_name,
                    expected_sig,
                ) {
                    return (Some((idx, m)), cls.superclass_name);
                }
                found_cls = Some(cls);
                break;
            }
        }
        let Some(cls) = found_cls else {
            return (None, Some(cur_name));
        };
        if is_ctor_or_clinit {
            return (None, cls.superclass_name);
        }
        current = cls.superclass_name;
    }
    (None, None)
}

fn find_catch_handler(
    dex: &DexFile,
    tries: &[crate::file::DexTryItem],
    pc: u32,
    exc_class: &str,
) -> Option<usize> {
    for t in tries {
        let end = t.start_addr + t.insn_count as u32;
        if pc >= t.start_addr && pc < end {
            for h in &t.handlers {
                if let Some(tidx) = h.type_idx {
                    if let Some(name) = dex.types.get(tidx as usize) {
                        if name == exc_class
                            || matches!(
                                name.as_str(),
                                "Ljava/lang/Throwable;"
                                    | "Ljava/lang/Exception;"
                                    | "Ljava/lang/RuntimeException;"
                            )
                        {
                            return Some(h.addr as usize);
                        }
                    }
                }
            }
            if let Some(addr) = t.catch_all_addr {
                return Some(addr as usize);
            }
        }
    }
    None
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

fn as_branch_i32(v: &DalvikValue) -> i32 {
    match v {
        DalvikValue::Void | DalvikValue::Null => 0,
        DalvikValue::Int(n) => *n,
        DalvikValue::Long(n) => {
            if *n == 0 {
                0
            } else {
                1
            }
        }
        DalvikValue::Float(f) => {
            if *f == 0.0 {
                0
            } else {
                1
            }
        }
        DalvikValue::String(_) => 1,
        DalvikValue::Object { id, .. } => (*id).max(1) as i32,
    }
}

fn eval_pair_cond(cond: BranchCond, a: &DalvikValue, b: &DalvikValue) -> bool {
    if matches!(cond, BranchCond::Eq | BranchCond::Ne)
        && (matches!(
            a,
            DalvikValue::Object { .. } | DalvikValue::String(_) | DalvikValue::Null
        ) || matches!(
            b,
            DalvikValue::Object { .. } | DalvikValue::String(_) | DalvikValue::Null
        ))
    {
        let eq = match (a, b) {
            (DalvikValue::Null, DalvikValue::Null)
            | (DalvikValue::Null, DalvikValue::Int(0))
            | (DalvikValue::Int(0), DalvikValue::Null) => true,
            (DalvikValue::Object { id: id1, .. }, DalvikValue::Object { id: id2, .. }) => {
                id1 == id2
            }
            (DalvikValue::String(s1), DalvikValue::String(s2)) => s1 == s2,
            _ => false,
        };
        return if cond == BranchCond::Eq { eq } else { !eq };
    }
    eval_cond(cond, a.as_int(), b.as_int())
}

fn eval_unary(op: UnaryOp, v: DalvikValue) -> DalvikValue {
    match op {
        UnaryOp::NegInt => DalvikValue::Int(v.as_int().wrapping_neg()),
        UnaryOp::NotInt => DalvikValue::Int(!v.as_int()),
        UnaryOp::NegLong => DalvikValue::Long((v.as_int() as i64).wrapping_neg()),
        UnaryOp::NotLong => DalvikValue::Long(!(v.as_int() as i64)),
        UnaryOp::NegFloat => match v {
            DalvikValue::Float(f) => DalvikValue::Float(-f),
            other => DalvikValue::Float(-(other.as_int() as f32)),
        },
        UnaryOp::IntToLong => DalvikValue::Long(v.as_int() as i64),
        UnaryOp::IntToFloat => DalvikValue::Float(v.as_int() as f32),
        UnaryOp::LongToInt | UnaryOp::IntNarrow => DalvikValue::Int(v.as_int()),
        UnaryOp::FloatToInt => match v {
            DalvikValue::Float(f) => DalvikValue::Int(f as i32),
            other => DalvikValue::Int(other.as_int()),
        },
    }
}

fn read_i32_units(insns: &[u16], start: usize) -> Option<i32> {
    let low = *insns.get(start)? as u32;
    let high = *insns.get(start + 1)? as u32;
    Some((low | (high << 16)) as i32)
}

fn as_float(v: &DalvikValue) -> f32 {
    match v {
        DalvikValue::Float(f) => *f,
        other => other.as_int() as f32,
    }
}

fn eval_float_bin(op: FloatBinOp, a: f32, b: f32) -> f32 {
    match op {
        FloatBinOp::Add => a + b,
        FloatBinOp::Sub => a - b,
        FloatBinOp::Mul => a * b,
        FloatBinOp::Div => a / b,
        FloatBinOp::Rem => a % b,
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
        IntBinOp::And => Ok(a & b),
        IntBinOp::Or => Ok(a | b),
        IntBinOp::Xor => Ok(a ^ b),
        IntBinOp::Shl => Ok(a.wrapping_shl(b as u32)),
        IntBinOp::Shr => Ok(a.wrapping_shr(b as u32)),
        IntBinOp::Ushr => Ok(((a as u32).wrapping_shr(b as u32)) as i32),
    }
}
