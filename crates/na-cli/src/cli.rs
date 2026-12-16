use std::path::PathBuf;

/// Comandos tipados aceitos pela CLI do NativeAPK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Help,
    Info,
    Inspect {
        apk_path: PathBuf,
    },
    Pack {
        apk_path: PathBuf,
        output: Option<PathBuf>,
    },
    Run {
        apk_path: PathBuf,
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
        Some("run") => {
            let apk = args
                .get(1)
                .ok_or_else(|| "informe o arquivo .apk: na-cli run <arquivo.apk>".to_string())?;
            Ok(CliCommand::Run {
                apk_path: PathBuf::from(apk),
            })
        }
        Some("pack") => parse_pack_args(&args[1..]),
        Some(other) => Err(format!("comando desconhecido: `{other}` (use `na-cli help`)")),
    }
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
    println!("  na-cli pack <arquivo.apk> [-o <out>]  Converte o APK em executável standalone");
    println!("  na-cli run <arquivo.apk>              Abre o APK diretamente via stub nativo");
}
