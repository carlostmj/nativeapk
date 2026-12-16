use crate::error::DexError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvokeKind {
    Virtual,
    Super,
    Direct,
    Static,
    Interface,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchCond {
    Eq,
    Ne,
    Lt,
    Ge,
    Gt,
    Le,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Ushr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpKind {
    FloatLt,
    FloatGt,
    DoubleLt,
    DoubleGt,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    NegInt,
    NotInt,
    NegLong,
    NotLong,
    NegFloat,
    IntToLong,
    IntToFloat,
    LongToInt,
    FloatToInt,
    IntNarrow,
}

/// Opcode tipado do conjunto de instruções Dalvik.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DalvikOpcode {
    Nop,
    Move,
    MoveFrom16,
    MoveWide,
    MoveWideFrom16,
    MoveObject,
    MoveObjectFrom16,
    MoveResult,
    MoveResultWide,
    MoveResultObject,
    MoveException,
    ReturnVoid,
    Return,
    ReturnWide,
    ReturnObject,
    Const4,
    Const16,
    Const,
    ConstHigh16,
    ConstWide16,
    ConstWide32,
    ConstWide,
    ConstWideHigh16,
    ConstString,
    ConstStringJumbo,
    ConstClass,
    MonitorEnter,
    MonitorExit,
    CheckCast,
    InstanceOf,
    ArrayLength,
    NewInstance,
    NewArray,
    FilledNewArray,
    FilledNewArrayRange,
    FillArrayData,
    Throw,
    Goto,
    Goto16,
    PackedSwitch,
    SparseSwitch,
    Cmp(CmpKind),
    IfTest(BranchCond),
    IfTestZero(BranchCond),
    Aget(u8),
    Aput(u8),
    Iget(u8),
    Iput(u8),
    Sget(u8),
    Sput(u8),
    Invoke(InvokeKind),
    InvokeRange(InvokeKind),
    Unary(UnaryOp),
    IntBin(IntBinOp),
    IntBin2Addr(IntBinOp),
    FloatBin(FloatBinOp),
    FloatBin2Addr(FloatBinOp),
    IntLit16(IntBinOp),
    IntLit8(IntBinOp),
    Unsupported(u8),
}

impl DalvikOpcode {
    pub const fn from_byte(op: u8) -> Self {
        match op {
            0x00 => Self::Nop,
            0x01 => Self::Move,
            0x02 => Self::MoveFrom16,
            0x04 => Self::MoveWide,
            0x05 => Self::MoveWideFrom16,
            0x07 => Self::MoveObject,
            0x08 => Self::MoveObjectFrom16,
            0x0a => Self::MoveResult,
            0x0b => Self::MoveResultWide,
            0x0c => Self::MoveResultObject,
            0x0d => Self::MoveException,
            0x0e => Self::ReturnVoid,
            0x0f => Self::Return,
            0x10 => Self::ReturnWide,
            0x11 => Self::ReturnObject,
            0x12 => Self::Const4,
            0x13 => Self::Const16,
            0x14 => Self::Const,
            0x15 => Self::ConstHigh16,
            0x16 => Self::ConstWide16,
            0x17 => Self::ConstWide32,
            0x18 => Self::ConstWide,
            0x19 => Self::ConstWideHigh16,
            0x1a => Self::ConstString,
            0x1b => Self::ConstStringJumbo,
            0x1c => Self::ConstClass,
            0x1d => Self::MonitorEnter,
            0x1e => Self::MonitorExit,
            0x1f => Self::CheckCast,
            0x20 => Self::InstanceOf,
            0x21 => Self::ArrayLength,
            0x22 => Self::NewInstance,
            0x23 => Self::NewArray,
            0x24 => Self::FilledNewArray,
            0x25 => Self::FilledNewArrayRange,
            0x26 => Self::FillArrayData,
            0x27 => Self::Throw,
            0x28 => Self::Goto,
            0x29 => Self::Goto16,
            0x2b => Self::PackedSwitch,
            0x2c => Self::SparseSwitch,
            0x2d => Self::Cmp(CmpKind::FloatLt),
            0x2e => Self::Cmp(CmpKind::FloatGt),
            0x2f => Self::Cmp(CmpKind::DoubleLt),
            0x30 => Self::Cmp(CmpKind::DoubleGt),
            0x31 => Self::Cmp(CmpKind::Long),
            0x32 => Self::IfTest(BranchCond::Eq),
            0x33 => Self::IfTest(BranchCond::Ne),
            0x34 => Self::IfTest(BranchCond::Lt),
            0x35 => Self::IfTest(BranchCond::Ge),
            0x36 => Self::IfTest(BranchCond::Gt),
            0x37 => Self::IfTest(BranchCond::Le),
            0x38 => Self::IfTestZero(BranchCond::Eq),
            0x39 => Self::IfTestZero(BranchCond::Ne),
            0x3a => Self::IfTestZero(BranchCond::Lt),
            0x3b => Self::IfTestZero(BranchCond::Ge),
            0x3c => Self::IfTestZero(BranchCond::Gt),
            0x3d => Self::IfTestZero(BranchCond::Le),
            0x44..=0x4a => Self::Aget(op),
            0x4b..=0x51 => Self::Aput(op),
            0x52..=0x58 => Self::Iget(op),
            0x59..=0x5f => Self::Iput(op),
            0x60..=0x66 => Self::Sget(op),
            0x67..=0x6d => Self::Sput(op),
            0x6e => Self::Invoke(InvokeKind::Virtual),
            0x6f => Self::Invoke(InvokeKind::Super),
            0x70 => Self::Invoke(InvokeKind::Direct),
            0x71 => Self::Invoke(InvokeKind::Static),
            0x72 => Self::Invoke(InvokeKind::Interface),
            0x74 => Self::InvokeRange(InvokeKind::Virtual),
            0x75 => Self::InvokeRange(InvokeKind::Super),
            0x76 => Self::InvokeRange(InvokeKind::Direct),
            0x77 => Self::InvokeRange(InvokeKind::Static),
            0x78 => Self::InvokeRange(InvokeKind::Interface),
            0x7b => Self::Unary(UnaryOp::NegInt),
            0x7c => Self::Unary(UnaryOp::NotInt),
            0x7d => Self::Unary(UnaryOp::NegLong),
            0x7e => Self::Unary(UnaryOp::NotLong),
            0x7f => Self::Unary(UnaryOp::NegFloat),
            0x81 => Self::Unary(UnaryOp::IntToLong),
            0x82 | 0x83 => Self::Unary(UnaryOp::IntToFloat),
            0x84 => Self::Unary(UnaryOp::LongToInt),
            0x8a | 0x8d => Self::Unary(UnaryOp::FloatToInt),
            0x8f | 0x8e | 0x80 | 0x85..=0x89 | 0x8b | 0x8c => Self::Unary(UnaryOp::IntNarrow),
            0x90 => Self::IntBin(IntBinOp::Add),
            0x91 => Self::IntBin(IntBinOp::Sub),
            0x92 => Self::IntBin(IntBinOp::Mul),
            0x93 => Self::IntBin(IntBinOp::Div),
            0x94 => Self::IntBin(IntBinOp::Rem),
            0x95 => Self::IntBin(IntBinOp::And),
            0x96 => Self::IntBin(IntBinOp::Or),
            0x97 => Self::IntBin(IntBinOp::Xor),
            0x98 => Self::IntBin(IntBinOp::Shl),
            0x99 => Self::IntBin(IntBinOp::Shr),
            0x9a => Self::IntBin(IntBinOp::Ushr),
            0x9b..=0xa5 => Self::IntBin(IntBinOp::Add), // long ops
            0xa6 | 0xab => Self::FloatBin(FloatBinOp::Add),
            0xa7 | 0xac => Self::FloatBin(FloatBinOp::Sub),
            0xa8 | 0xad => Self::FloatBin(FloatBinOp::Mul),
            0xa9 | 0xae => Self::FloatBin(FloatBinOp::Div),
            0xaa | 0xaf => Self::FloatBin(FloatBinOp::Rem),
            0xb0 => Self::IntBin2Addr(IntBinOp::Add),
            0xb1 => Self::IntBin2Addr(IntBinOp::Sub),
            0xb2 => Self::IntBin2Addr(IntBinOp::Mul),
            0xb3 => Self::IntBin2Addr(IntBinOp::Div),
            0xb4 => Self::IntBin2Addr(IntBinOp::Rem),
            0xb5 => Self::IntBin2Addr(IntBinOp::And),
            0xb6 => Self::IntBin2Addr(IntBinOp::Or),
            0xb7 => Self::IntBin2Addr(IntBinOp::Xor),
            0xb8 => Self::IntBin2Addr(IntBinOp::Shl),
            0xb9 => Self::IntBin2Addr(IntBinOp::Shr),
            0xba => Self::IntBin2Addr(IntBinOp::Ushr),
            0xbb..=0xc5 => Self::IntBin2Addr(IntBinOp::Add), // long 2addr
            0xc6 | 0xcb => Self::FloatBin2Addr(FloatBinOp::Add),
            0xc7 | 0xcc => Self::FloatBin2Addr(FloatBinOp::Sub),
            0xc8 | 0xcd => Self::FloatBin2Addr(FloatBinOp::Mul),
            0xc9 | 0xce => Self::FloatBin2Addr(FloatBinOp::Div),
            0xca | 0xcf => Self::FloatBin2Addr(FloatBinOp::Rem),
            0xd0 => Self::IntLit16(IntBinOp::Add),
            0xd1 => Self::IntLit16(IntBinOp::Sub),
            0xd2 => Self::IntLit16(IntBinOp::Mul),
            0xd3 => Self::IntLit16(IntBinOp::Div),
            0xd4 => Self::IntLit16(IntBinOp::Rem),
            0xd5 => Self::IntLit16(IntBinOp::And),
            0xd6 => Self::IntLit16(IntBinOp::Or),
            0xd7 => Self::IntLit16(IntBinOp::Xor),
            0xd8 => Self::IntLit8(IntBinOp::Add),
            0xd9 => Self::IntLit8(IntBinOp::Sub),
            0xda => Self::IntLit8(IntBinOp::Mul),
            0xdb => Self::IntLit8(IntBinOp::Div),
            0xdc => Self::IntLit8(IntBinOp::Rem),
            0xdd => Self::IntLit8(IntBinOp::And),
            0xde => Self::IntLit8(IntBinOp::Or),
            0xdf => Self::IntLit8(IntBinOp::Xor),
            0xe0 => Self::IntLit8(IntBinOp::Shl),
            0xe1 => Self::IntLit8(IntBinOp::Shr),
            0xe2 => Self::IntLit8(IntBinOp::Ushr),
            other => Self::Unsupported(other),
        }
    }
}

/// Instrução Dalvik decodificada com seu tamanho em units de 16 bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DalvikInstruction {
    Nop,
    Move { dst: u16, src: u16 },
    MoveResult { dst: u16 },
    MoveException { dst: u16 },
    ReturnVoid,
    Return { reg: u16 },
    ConstInt { dst: u16, value: i32 },
    ConstLong { dst: u16, value: i64 },
    ConstString { dst: u16, string_idx: u32 },
    ConstClass { dst: u16, type_idx: u16 },
    CheckCast { reg: u16, type_idx: u16 },
    InstanceOf { dst: u16, obj: u16, type_idx: u16 },
    ArrayLength { dst: u16, arr: u16 },
    NewInstance { dst: u16, type_idx: u16 },
    NewArray { dst: u16, len_reg: u16, type_idx: u16 },
    FilledNewArray { type_idx: u16, elements: Vec<u16> },
    Cmp { kind: CmpKind, dst: u16, lhs: u16, rhs: u16 },
    Throw { reg: u16 },
    Goto { offset: i32 },
    PackedSwitch { reg: u16, payload_offset: i32 },
    SparseSwitch { reg: u16, payload_offset: i32 },
    IfTest { cond: BranchCond, a: u16, b: u16, offset: i32 },
    IfTestZero { cond: BranchCond, reg: u16, offset: i32 },
    Aget { dst: u16, arr: u16, idx: u16 },
    Aput { src: u16, arr: u16, idx: u16 },
    Iget { dst: u16, obj: u16, field_idx: u16 },
    Iput { src: u16, obj: u16, field_idx: u16 },
    Sget { dst: u16, field_idx: u16 },
    Sput { src: u16, field_idx: u16 },
    Invoke { kind: InvokeKind, method_idx: u16, args: Vec<u16> },
    Unary { op: UnaryOp, dst: u16, src: u16 },
    IntBin { op: IntBinOp, dst: u16, lhs: u16, rhs: u16 },
    FloatBin { op: FloatBinOp, dst: u16, lhs: u16, rhs: u16 },
    IntBinLit { op: IntBinOp, dst: u16, lhs: u16, imm: i32 },
}

pub fn decode_instruction(insns: &[u16], pc: usize) -> Result<(DalvikInstruction, usize), DexError> {
    let u0 = *insns.get(pc).ok_or(DexError::OutOfBounds("pc"))?;
    let op_byte = (u0 & 0x00FF) as u8;
    let hi_byte = (u0 >> 8) & 0x00FF;

    match DalvikOpcode::from_byte(op_byte) {
        DalvikOpcode::Nop | DalvikOpcode::MonitorEnter | DalvikOpcode::MonitorExit => {
            Ok((DalvikInstruction::Nop, 1))
        }
        DalvikOpcode::Move | DalvikOpcode::MoveWide | DalvikOpcode::MoveObject => {
            let dst = hi_byte & 0x0F;
            let src = (hi_byte >> 4) & 0x0F;
            Ok((DalvikInstruction::Move { dst, src }, 1))
        }
        DalvikOpcode::MoveFrom16
        | DalvikOpcode::MoveWideFrom16
        | DalvikOpcode::MoveObjectFrom16 => {
            let src = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("move/from16"))?;
            Ok((DalvikInstruction::Move { dst: hi_byte, src }, 2))
        }
        DalvikOpcode::MoveResult
        | DalvikOpcode::MoveResultWide
        | DalvikOpcode::MoveResultObject => Ok((DalvikInstruction::MoveResult { dst: hi_byte }, 1)),
        DalvikOpcode::MoveException => Ok((DalvikInstruction::MoveException { dst: hi_byte }, 1)),
        DalvikOpcode::ReturnVoid => Ok((DalvikInstruction::ReturnVoid, 1)),
        DalvikOpcode::Return | DalvikOpcode::ReturnWide | DalvikOpcode::ReturnObject => {
            Ok((DalvikInstruction::Return { reg: hi_byte }, 1))
        }
        DalvikOpcode::Const4 => {
            let dst = hi_byte & 0x0F;
            let raw = ((hi_byte >> 4) & 0x0F) as i8;
            let signed = ((raw << 4) >> 4) as i32;
            Ok((DalvikInstruction::ConstInt { dst, value: signed }, 1))
        }
        DalvikOpcode::Const16 => {
            let imm = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const/16"))? as i16;
            Ok((
                DalvikInstruction::ConstInt {
                    dst: hi_byte,
                    value: imm as i32,
                },
                2,
            ))
        }
        DalvikOpcode::Const => {
            let lo = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const lo"))? as u32;
            let hi = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("const hi"))? as u32;
            Ok((
                DalvikInstruction::ConstInt {
                    dst: hi_byte,
                    value: ((hi << 16) | lo) as i32,
                },
                3,
            ))
        }
        DalvikOpcode::ConstHigh16 => {
            let hi = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const/high16"))? as u32;
            Ok((
                DalvikInstruction::ConstInt {
                    dst: hi_byte,
                    value: (hi << 16) as i32,
                },
                2,
            ))
        }
        DalvikOpcode::ConstWide16 => {
            let imm = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const-wide/16"))? as i16;
            Ok((
                DalvikInstruction::ConstLong {
                    dst: hi_byte,
                    value: imm as i64,
                },
                2,
            ))
        }
        DalvikOpcode::ConstWide32 => {
            let lo = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const-wide/32 lo"))? as u32;
            let hi = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("const-wide/32 hi"))? as u32;
            Ok((
                DalvikInstruction::ConstLong {
                    dst: hi_byte,
                    value: ((hi << 16) | lo) as i32 as i64,
                },
                3,
            ))
        }
        DalvikOpcode::ConstWide => {
            let w0 = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("cw0"))? as u64;
            let w1 = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("cw1"))? as u64;
            let w2 = *insns.get(pc + 3).ok_or(DexError::OutOfBounds("cw2"))? as u64;
            let w3 = *insns.get(pc + 4).ok_or(DexError::OutOfBounds("cw3"))? as u64;
            let val = (w0 | (w1 << 16) | (w2 << 32) | (w3 << 48)) as i64;
            Ok((DalvikInstruction::ConstLong { dst: hi_byte, value: val }, 5))
        }
        DalvikOpcode::ConstWideHigh16 => {
            let hi = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const-wide/high16"))? as u64;
            Ok((
                DalvikInstruction::ConstLong {
                    dst: hi_byte,
                    value: (hi << 48) as i64,
                },
                2,
            ))
        }
        DalvikOpcode::ConstString => {
            let idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const-string"))?;
            Ok((
                DalvikInstruction::ConstString {
                    dst: hi_byte,
                    string_idx: idx as u32,
                },
                2,
            ))
        }
        DalvikOpcode::ConstStringJumbo => {
            let lo = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("jumbo lo"))? as u32;
            let hi = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("jumbo hi"))? as u32;
            Ok((
                DalvikInstruction::ConstString {
                    dst: hi_byte,
                    string_idx: (hi << 16) | lo,
                },
                3,
            ))
        }
        DalvikOpcode::ConstClass => {
            let type_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("const-class"))?;
            Ok((
                DalvikInstruction::ConstClass {
                    dst: hi_byte,
                    type_idx,
                },
                2,
            ))
        }
        DalvikOpcode::CheckCast => {
            let type_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("check-cast"))?;
            Ok((
                DalvikInstruction::CheckCast {
                    reg: hi_byte,
                    type_idx,
                },
                2,
            ))
        }
        DalvikOpcode::InstanceOf => {
            let type_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("instance-of"))?;
            Ok((
                DalvikInstruction::InstanceOf {
                    dst: hi_byte & 0x0F,
                    obj: (hi_byte >> 4) & 0x0F,
                    type_idx,
                },
                2,
            ))
        }
        DalvikOpcode::ArrayLength => Ok((
            DalvikInstruction::ArrayLength {
                dst: hi_byte & 0x0F,
                arr: (hi_byte >> 4) & 0x0F,
            },
            1,
        )),
        DalvikOpcode::NewInstance => {
            let type_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("new-instance"))?;
            Ok((
                DalvikInstruction::NewInstance {
                    dst: hi_byte,
                    type_idx,
                },
                2,
            ))
        }
        DalvikOpcode::NewArray => {
            let type_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("new-array"))?;
            Ok((
                DalvikInstruction::NewArray {
                    dst: hi_byte & 0x0F,
                    len_reg: (hi_byte >> 4) & 0x0F,
                    type_idx,
                },
                2,
            ))
        }
        DalvikOpcode::FilledNewArray => {
            let type_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("filled-new-array"))?;
            let regs = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("filled-new-array regs"))?;
            Ok((
                DalvikInstruction::FilledNewArray {
                    type_idx,
                    elements: decode_35c_regs(hi_byte, regs),
                },
                3,
            ))
        }
        DalvikOpcode::FilledNewArrayRange => {
            let type_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("filled-new-array/range"))?;
            let start = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("filled-new-array/range start"))?;
            let elements = (0..hi_byte).map(|off| start + off).collect();
            Ok((DalvikInstruction::FilledNewArray { type_idx, elements }, 3))
        }
        DalvikOpcode::FillArrayData => {
            // 31t: payload de fill-array-data ignorado na execução simplificada.
            Ok((DalvikInstruction::Nop, 3))
        }
        DalvikOpcode::PackedSwitch | DalvikOpcode::SparseSwitch => {
            let offset_low = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("switch payload offset"))? as u32;
            let offset_high = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("switch payload offset"))? as u32;
            let payload_offset = (offset_low | (offset_high << 16)) as i32;
            let instruction = if op_byte == 0x2b {
                DalvikInstruction::PackedSwitch { reg: hi_byte, payload_offset }
            } else {
                DalvikInstruction::SparseSwitch { reg: hi_byte, payload_offset }
            };
            Ok((instruction, 3))
        }
        DalvikOpcode::Cmp(kind) => {
            let u1 = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("cmp 23x"))?;
            Ok((
                DalvikInstruction::Cmp {
                    kind,
                    dst: hi_byte,
                    lhs: u1 & 0xFF,
                    rhs: (u1 >> 8) & 0xFF,
                },
                2,
            ))
        }
        DalvikOpcode::Throw => Ok((DalvikInstruction::Throw { reg: hi_byte }, 1)),
        DalvikOpcode::Goto => Ok((
            DalvikInstruction::Goto {
                offset: (hi_byte as u8 as i8) as i32,
            },
            1,
        )),
        DalvikOpcode::Goto16 => {
            let off = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("goto/16"))? as i16;
            Ok((DalvikInstruction::Goto { offset: off as i32 }, 2))
        }
        DalvikOpcode::IfTest(cond) => {
            let a = hi_byte & 0x0F;
            let b = (hi_byte >> 4) & 0x0F;
            let off = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("if-test"))? as i16;
            Ok((
                DalvikInstruction::IfTest {
                    cond,
                    a,
                    b,
                    offset: off as i32,
                },
                2,
            ))
        }
        DalvikOpcode::IfTestZero(cond) => {
            let off = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("if-testz"))? as i16;
            Ok((
                DalvikInstruction::IfTestZero {
                    cond,
                    reg: hi_byte,
                    offset: off as i32,
                },
                2,
            ))
        }
        DalvikOpcode::Aget(_) => {
            let u1 = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("aget"))?;
            Ok((
                DalvikInstruction::Aget {
                    dst: hi_byte,
                    arr: u1 & 0xFF,
                    idx: (u1 >> 8) & 0xFF,
                },
                2,
            ))
        }
        DalvikOpcode::Aput(_) => {
            let u1 = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("aput"))?;
            Ok((
                DalvikInstruction::Aput {
                    src: hi_byte,
                    arr: u1 & 0xFF,
                    idx: (u1 >> 8) & 0xFF,
                },
                2,
            ))
        }
        DalvikOpcode::Iget(_) => {
            let field_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("iget"))?;
            Ok((
                DalvikInstruction::Iget {
                    dst: hi_byte & 0x0F,
                    obj: (hi_byte >> 4) & 0x0F,
                    field_idx,
                },
                2,
            ))
        }
        DalvikOpcode::Iput(_) => {
            let field_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("iput"))?;
            Ok((
                DalvikInstruction::Iput {
                    src: hi_byte & 0x0F,
                    obj: (hi_byte >> 4) & 0x0F,
                    field_idx,
                },
                2,
            ))
        }
        DalvikOpcode::Sget(_) => {
            let field_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("sget"))?;
            Ok((
                DalvikInstruction::Sget {
                    dst: hi_byte,
                    field_idx,
                },
                2,
            ))
        }
        DalvikOpcode::Sput(_) => {
            let field_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("sput"))?;
            Ok((
                DalvikInstruction::Sput {
                    src: hi_byte,
                    field_idx,
                },
                2,
            ))
        }
        DalvikOpcode::Invoke(kind) => {
            let method_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("invoke method"))?;
            let regs = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("invoke regs"))?;
            Ok((
                DalvikInstruction::Invoke {
                    kind,
                    method_idx,
                    args: decode_35c_regs(hi_byte, regs),
                },
                3,
            ))
        }
        DalvikOpcode::InvokeRange(kind) => {
            let method_idx = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("invoke-range"))?;
            let start_reg = *insns.get(pc + 2).ok_or(DexError::OutOfBounds("invoke-range reg"))?;
            let count = hi_byte;
            let args = (0..count).map(|i| start_reg + i).collect();
            Ok((
                DalvikInstruction::Invoke {
                    kind,
                    method_idx,
                    args,
                },
                3,
            ))
        }
        DalvikOpcode::Unary(op) => Ok((
            DalvikInstruction::Unary {
                op,
                dst: hi_byte & 0x0F,
                src: (hi_byte >> 4) & 0x0F,
            },
            1,
        )),
        DalvikOpcode::IntBin(op) => {
            let u1 = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("23x"))?;
            Ok((
                DalvikInstruction::IntBin {
                    op,
                    dst: hi_byte,
                    lhs: u1 & 0xFF,
                    rhs: (u1 >> 8) & 0xFF,
                },
                2,
            ))
        }
        DalvikOpcode::FloatBin(op) => {
            let u1 = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("23x float"))?;
            Ok((
                DalvikInstruction::FloatBin {
                    op,
                    dst: hi_byte,
                    lhs: u1 & 0xFF,
                    rhs: (u1 >> 8) & 0xFF,
                },
                2,
            ))
        }
        DalvikOpcode::IntBin2Addr(op) => {
            let dst = hi_byte & 0x0F;
            let rhs = (hi_byte >> 4) & 0x0F;
            Ok((
                DalvikInstruction::IntBin {
                    op,
                    dst,
                    lhs: dst,
                    rhs,
                },
                1,
            ))
        }
        DalvikOpcode::FloatBin2Addr(op) => {
            let dst = hi_byte & 0x0F;
            let rhs = (hi_byte >> 4) & 0x0F;
            Ok((
                DalvikInstruction::FloatBin {
                    op,
                    dst,
                    lhs: dst,
                    rhs,
                },
                1,
            ))
        }
        DalvikOpcode::IntLit16(op) => {
            let imm = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("22s"))? as i16;
            Ok((
                DalvikInstruction::IntBinLit {
                    op,
                    dst: hi_byte & 0x0F,
                    lhs: (hi_byte >> 4) & 0x0F,
                    imm: imm as i32,
                },
                2,
            ))
        }
        DalvikOpcode::IntLit8(op) => {
            let u1 = *insns.get(pc + 1).ok_or(DexError::OutOfBounds("22b"))?;
            let lhs = u1 & 0xFF;
            let imm = ((u1 >> 8) as u8 as i8) as i32;
            Ok((
                DalvikInstruction::IntBinLit {
                    op,
                    dst: hi_byte,
                    lhs,
                    imm,
                },
                2,
            ))
        }
        DalvikOpcode::Unsupported(other) => Err(DexError::UnsupportedOpcode(other)),
    }
}

fn decode_35c_regs(hi_byte: u16, regs: u16) -> Vec<u16> {
    let count = ((hi_byte >> 4) & 0x0F) as usize;
    let g = hi_byte & 0x0F;
    let c_d_e_f = [
        regs & 0x0F,
        (regs >> 4) & 0x0F,
        (regs >> 8) & 0x0F,
        (regs >> 12) & 0x0F,
    ];
    (0..count.min(5))
        .map(|idx| if idx < 4 { c_d_e_f[idx] } else { g })
        .collect()
}
