use std::env;

fn print_usage() {
    println!("NativeAPK v{} — Runtime & Packager Experimental de APKs", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Uso:");
    println!("  na-cli info                Mostra status dos subsistemas (Rust + Native C++20)");
    println!("  na-cli inspect <arquivo>   Inspeciona metadados de um APK (em construção - Etapa 1)");
    println!("  na-cli run <arquivo>       Executa um APK diretamente no runtime (em construção)");
    println!("  na-cli pack <arquivo>      Gera bundle/executável nativo a partir de um APK (em construção)");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("info") => {
            println!("=== NativeAPK System Check ===");
            println!("OS alvo: {}", env::consts::OS);
            println!("Arch alvo: {}", env::consts::ARCH);
            println!("APK module: {}", na_apk::module_status());
            println!("DEX module: {}", na_dex::module_status());
            println!("Runtime module: {}", na_runtime::module_status());
            println!("Packager module: {}", na_packager::module_status());
        }
        Some("inspect") => {
            let path = args.get(2).map(String::as_str).unwrap_or("<não informado>");
            println!("[Etapa 1] Inspeção de APK ainda será implementada para: {path}");
        }
        Some("run") => {
            let path = args.get(2).map(String::as_str).unwrap_or("<não informado>");
            println!("[Etapa 2+] Execução direta ainda será implementada para: {path}");
        }
        Some("pack") => {
            let path = args.get(2).map(String::as_str).unwrap_or("<não informado>");
            println!("[Etapa 1/4] Empacotamento APK -> EXE ainda será implementado para: {path}");
        }
        _ => print_usage(),
    }
}
