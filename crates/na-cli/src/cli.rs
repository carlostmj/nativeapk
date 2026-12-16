use std::path::PathBuf;

/// Comandos tipados aceitos pela CLI do NativeAPK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Help,
    Info,
    Inspect {
        apk_path: PathBuf,
    },
    Dex {
        apk_path: PathBuf,
        run_vm: bool,
    },
    Elf {
        apk_path: PathBuf,
        load_x64: bool,
        analyze_arm64: bool,
    },
    Pack {
        apk_path: PathBuf,
        output: Option<PathBuf>,
    },
    Run {
        apk_path: PathBuf,
        gl_mode: bool,
    },
}

pub fn parse_args(args: &[String]) -> Result<CliCommand, String> {
    match args.first().map(String::as_str) {
        None | Some("help" | "-h" | "--help") => Ok(CliCommand::Help),
        Some("info") => Ok(CliCommand::Info),
        Some("inspect") => {
            let apk = args
                .get(1)
                .ok_or_else(|| "informe o arquivo .apk: na-cli inspect <arquivo.apk>".to_string())?;
            Ok(CliCommand::Inspect {
                apk_path: PathBuf::from(apk),
            })
        }
        Some("dex") => parse_dex_args(&args[1..]),
        Some("elf") => parse_elf_args(&args[1..]),
        Some("run") => {
            let apk = args
                .get(1)
                .ok_or_else(|| "informe o arquivo .apk: na-cli run <arquivo.apk> [--gl]".to_string())?;
            let gl_mode = args[2..].iter().any(|a| a == "--gl");
            Ok(CliCommand::Run {
                apk_path: PathBuf::from(apk),
                gl_mode,
            })
        }
        Some("pack") => parse_pack_args(&args[1..]),
        Some(other) => Err(format!("comando desconhecido: `{other}` (use `na-cli help`)")),
    }
}

fn parse_dex_args(args: &[String]) -> Result<CliCommand, String> {
    let apk = args
        .first()
        .ok_or_else(|| "informe o arquivo .apk: na-cli dex <arquivo.apk> [--vm]".to_string())?;
    let run_vm = args[1..].iter().any(|a| a == "--vm");
    Ok(CliCommand::Dex {
        apk_path: PathBuf::from(apk),
        run_vm,
    })
}

fn parse_elf_args(args: &[String]) -> Result<CliCommand, String> {
    let apk = args
        .first()
        .ok_or_else(|| "informe o arquivo .apk: na-cli elf <arquivo.apk> [--load] [--arm64]".to_string())?;
    let load_x64 = args[1..].iter().any(|a| a == "--load");
    let analyze_arm64 = args[1..].iter().any(|a| a == "--arm64");
    Ok(CliCommand::Elf {
        apk_path: PathBuf::from(apk),
        load_x64,
        analyze_arm64,
    })
}

fn parse_pack_args(args: &[String]) -> Result<CliCommand, String> {
    let apk = args
        .first()
        .ok_or_else(|| "informe o arquivo .apk: na-cli pack <arquivo.apk> [-o <saida>]".to_string())?;
    let mut output: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "faltou o caminho após `-o`/`--out`".to_string())?;
                output = Some(PathBuf::from(val));
                i += 2;
            }
            other => return Err(format!("argumento desconhecido em pack: `{other}`")),
        }
    }
    Ok(CliCommand::Pack {
        apk_path: PathBuf::from(apk),
        output,
    })
}

pub fn print_usage() {
    println!(
        "NativeAPK v{} — Runtime & Packager Experimental de APKs",
        env!("CARGO_PKG_VERSION")
    );
    println!();
    println!("Uso:");
    println!("  na-cli info                           Status dos subsistemas (Rust + C++20 FFI)");
    println!("  na-cli inspect <arquivo.apk>          Inspeciona manifesto, ABIs, DEX e libs do APK");
    println!("  na-cli dex <arquivo.apk> [--vm]       Analisa classes*.dex e (opcional) roda MainActivity na VM");
    println!("  na-cli elf <arquivo.apk> [--load] [--arm64] Inspeciona .so ELF, mapeia x86_64 ou analisa arm64");
    println!("  na-cli pack <arquivo.apk> [-o <out>]        Converte o APK em executável standalone");
    println!("  na-cli run <arquivo.apk> [--gl]             Abre o APK diretamente via stub nativo (ou OpenGL)");
}
