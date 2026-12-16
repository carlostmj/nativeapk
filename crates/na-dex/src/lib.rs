//! Módulo para leitura completa de arquivos `classes.dex` e mini VM Dalvik.

pub mod error;
pub mod file;
pub mod header;
pub mod opcode;
pub mod uleb128;
pub mod version;
pub mod vm;

pub use error::DexError;
pub use file::{
    DexClassData, DexClassDef, DexCodeItem, DexEncodedField, DexEncodedMethod, DexFieldId,
    DexFile, DexMethodId, DexProto, ACC_NATIVE,
};
pub use header::{is_valid_dex_magic, parse_dex_header, DexHeaderSummary, DEX_HEADER_SIZE};
pub use opcode::{
    BranchCond, CmpKind, DalvikInstruction, DalvikOpcode, FloatBinOp, IntBinOp, InvokeKind,
    UnaryOp,
};
pub use version::DexVersion;
pub use vm::{DalvikHostBridge, DalvikValue, DalvikVm, HostCallOutcome, VmExecutionTrace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DexStage {
    HeaderParserReady,
    InterpreterReady,
    AotCompilerReady,
}

/// Retorna o status atual do módulo para diagnóstico.
pub fn module_status() -> &'static str {
    match DexStage::InterpreterReady {
        DexStage::HeaderParserReady => "active (header parser pronto)",
        DexStage::InterpreterReady => "active (Etapa 2: DEX parser completo + mini VM Dalvik)",
        DexStage::AotCompilerReady => "active (AOT Cranelift pronto)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_uleb(mut v: u32) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let mut b = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
        out
    }

    /// Constrói um arquivo `classes.dex` sintético válido com `MainActivity.onCreate`
    /// executando `Log.i("App", "Hello NativeAPK")` e retornando `10 + 32 = 42`.
    fn build_synthetic_dex() -> Vec<u8> {
        // Strings ordenadas (índices 0..6):
        let strings = [
            "App",
            "Hello NativeAPK",
            "I",
            "Landroid/util/Log;",
            "Lcom/demo/MainActivity;",
            "Ljava/lang/Object;",
            "Ljava/lang/String;",
            "V",
            "VL",
            "i",
            "onCreate",
        ];
        // Types (índices 0..4):
        let type_str_idx = [2u32, 3, 4, 5, 6]; // I, Log, MainActivity, Object, String
        // Protos: 0 -> ()I, 1 -> (String, String)V
        // Methods:
        //   0: Log.i(String, String)V  (class_type_idx=1, proto=1, name_str=9)
        //   1: MainActivity.onCreate()I (class_type_idx=2, proto=0, name_str=10)

        let mut buf = vec![0u8; 112];
        buf[0..8].copy_from_slice(b"dex\n035\0");

        let string_ids_off = buf.len() as u32;
        buf.resize(buf.len() + strings.len() * 4, 0);

        let type_ids_off = buf.len() as u32;
        for &si in &type_str_idx {
            buf.extend_from_slice(&si.to_le_bytes());
        }

        let proto_ids_off = buf.len() as u32;
        buf.resize(buf.len() + 2 * 12, 0);

        let method_ids_off = buf.len() as u32;
        // method 0: Log.i
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&9u32.to_le_bytes());
        // method 1: MainActivity.onCreate
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&10u32.to_le_bytes());

        let class_defs_off = buf.len() as u32;
        buf.resize(buf.len() + 32, 0);

        // String data
        for (i, s) in strings.iter().enumerate() {
            let off = buf.len() as u32;
            let p = string_ids_off as usize + i * 4;
            buf[p..p + 4].copy_from_slice(&off.to_le_bytes());
            buf.extend_from_slice(&encode_uleb(s.len() as u32));
            buf.extend_from_slice(s.as_bytes());
            buf.push(0);
        }
        while buf.len() % 4 != 0 {
            buf.push(0);
        }

        // Proto 0: shorty="I"(2), ret=type 0 ("I"), params=0
        let p0 = proto_ids_off as usize;
        buf[p0..p0 + 4].copy_from_slice(&2u32.to_le_bytes());
        buf[p0 + 4..p0 + 8].copy_from_slice(&0u32.to_le_bytes());
        // Proto 1: shorty="VL"(8), ret=type 0 (dummy), params=type_list [String, String]
        let type_list_off = buf.len() as u32;
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        let p1 = proto_ids_off as usize + 12;
        buf[p1..p1 + 4].copy_from_slice(&8u32.to_le_bytes());
        buf[p1 + 4..p1 + 8].copy_from_slice(&0u32.to_le_bytes());
        buf[p1 + 8..p1 + 12].copy_from_slice(&type_list_off.to_le_bytes());

        // Code item for onCreate:
        // v0 = "App" (str 0)
        // v1 = "Hello NativeAPK" (str 1)
        // invoke-static {v0, v1}, method#0 (Log.i)
        // const/4 v0, 10 (0xa012)
        // add-int/lit8 v0, v0, 32 (0x00d8, 0x2000)
        // return v0 (0x000f)
        while buf.len() % 4 != 0 {
            buf.push(0);
        }
        let code_off = buf.len() as u32;
        let insns: [u16; 11] = [
            0x001a, 0x0000, // const-string v0, 0
            0x011a, 0x0001, // const-string v1, 1
            0x2071, 0x0000, 0x0010, // invoke-static {v0, v1}, method 0
            0xa012, // const/4 v0, -6? wait: 0x0a is 10 -> signed 4-bit max is 7! Let's use const/16!
            0x0013, 10, // const/16 v0, 10
            0x000f, // return v0 (replaced below cleanly)
        ];
        // Build clean instructions with const/16 + add-int/lit8:
        let insns_clean: Vec<u16> = vec![
            0x001a, 0x0000, // const-string v0, 0
            0x011a, 0x0001, // const-string v1, 1
            0x2071, 0x0000, 0x0010, // invoke-static {v0, v1}, method#0
            0x0013, 10, // const/16 v0, 10
            0x00d8, 0x2000, // add-int/lit8 v0, v0, 32
            0x000f, // return v0
        ];
        let _ = insns;

        buf.extend_from_slice(&2u16.to_le_bytes()); // registers_size = 2
        buf.extend_from_slice(&0u16.to_le_bytes()); // ins_size
        buf.extend_from_slice(&2u16.to_le_bytes()); // outs_size
        buf.extend_from_slice(&0u16.to_le_bytes()); // tries_size
        buf.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
        buf.extend_from_slice(&(insns_clean.len() as u32).to_le_bytes());
        for w in insns_clean {
            buf.extend_from_slice(&w.to_le_bytes());
        }

        // class_data_off
        let class_data_off = buf.len() as u32;
        buf.extend_from_slice(&encode_uleb(0)); // static_fields
        buf.extend_from_slice(&encode_uleb(0)); // instance_fields
        buf.extend_from_slice(&encode_uleb(0)); // direct_methods
        buf.extend_from_slice(&encode_uleb(1)); // virtual_methods
        buf.extend_from_slice(&encode_uleb(1)); // method_idx = 1
        buf.extend_from_slice(&encode_uleb(1)); // PUBLIC
        buf.extend_from_slice(&encode_uleb(code_off));

        // class_def[0]: MainActivity
        let cd = class_defs_off as usize;
        buf[cd..cd + 4].copy_from_slice(&2u32.to_le_bytes()); // type 2
        buf[cd + 8..cd + 12].copy_from_slice(&3u32.to_le_bytes()); // super Object
        buf[cd + 24..cd + 28].copy_from_slice(&class_data_off.to_le_bytes());

        // Fill header sizes & offsets
        let file_size = buf.len() as u32;
        buf[32..36].copy_from_slice(&file_size.to_le_bytes());
        buf[36..40].copy_from_slice(&112u32.to_le_bytes());
        buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        buf[60..64].copy_from_slice(&string_ids_off.to_le_bytes());
        buf[64..68].copy_from_slice(&(type_str_idx.len() as u32).to_le_bytes());
        buf[68..72].copy_from_slice(&type_ids_off.to_le_bytes());
        buf[72..76].copy_from_slice(&2u32.to_le_bytes());
        buf[76..80].copy_from_slice(&proto_ids_off.to_le_bytes());
        buf[88..92].copy_from_slice(&2u32.to_le_bytes());
        buf[92..96].copy_from_slice(&method_ids_off.to_le_bytes());
        buf[96..100].copy_from_slice(&1u32.to_le_bytes());
        buf[100..104].copy_from_slice(&class_defs_off.to_le_bytes());
        buf
    }

    struct MockBridge {
        logs: Vec<(String, String)>,
    }

    impl DalvikHostBridge for MockBridge {
        fn on_invoke(
            &mut self,
            _kind: InvokeKind,
            class_desc: &str,
            method_name: &str,
            args: &[DalvikValue],
        ) -> HostCallOutcome {
            if class_desc == "Landroid/util/Log;" && method_name == "i" {
                self.logs
                    .push((args[0].as_display(), args[1].as_display()));
                HostCallOutcome::Handled(DalvikValue::Int(0))
            } else {
                HostCallOutcome::Unhandled
            }
        }
    }

    #[test]
    fn parses_dex_and_executes_bytecode_on_vm() {
        let dex_bytes = build_synthetic_dex();
        let dex = DexFile::parse(dex_bytes).expect("DEX válido");
        assert_eq!(dex.classes.len(), 1);

        let (_cls, on_create) = dex
            .find_method_in_class("com.demo.MainActivity", "onCreate")
            .unwrap();
        let mut vm = DalvikVm::default();
        let mut bridge = MockBridge { logs: Vec::new() };
        let mut trace = VmExecutionTrace::default();

        let ret = vm
            .execute_method(&dex, &on_create, &[], &mut bridge, &mut trace)
            .unwrap();
        assert_eq!(ret, DalvikValue::Int(42));
        assert_eq!(
            bridge.logs,
            vec![("App".to_string(), "Hello NativeAPK".to_string())]
        );
        assert_eq!(trace.instructions_executed, 6);
    }
}
