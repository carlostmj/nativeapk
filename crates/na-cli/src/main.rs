mod cli;
mod commands;
mod stub_locator;

use std::env;
use std::process;

use cli::{parse_args, print_usage, CliCommand};

fn run() -> Result<(), String> {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&raw_args)? {
        CliCommand::Help => {
            print_usage();
            Ok(())
        }
        CliCommand::Info => {
            commands::info::execute();
            Ok(())
        }
        CliCommand::Inspect { apk_path } => commands::inspect::execute(&apk_path),
        CliCommand::Dex { apk_path, run_vm } => commands::dex::execute(&apk_path, run_vm),
        CliCommand::Elf {
            apk_path,
            load_x64,
            analyze_arm64,
        } => commands::elf::execute(&apk_path, load_x64, analyze_arm64),
        CliCommand::Pack { apk_path, output } => {
            commands::pack::execute(&apk_path, output.as_deref())
        }
        CliCommand::Run { apk_path, gl_mode } => commands::run::execute(&apk_path, gl_mode),
    }
}

fn main() {
    if let Err(err) = run() {
        eprintln!("Erro: {err}");
        process::exit(1);
    }
}
