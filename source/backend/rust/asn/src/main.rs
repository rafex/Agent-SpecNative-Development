use clap::Parser;

/// ASN: agente SpecNative para definir iniciativas.
#[derive(Debug, Parser)]
#[command(name = "asn", version, about)]
struct Cli {
    /// Raíz del repositorio SpecNative.
    #[arg(long, default_value = ".")]
    repo: std::path::PathBuf,
}

fn main() {
    let cli = Cli::parse();
    eprintln!(
        "asn (Rust) todavía no ejecuta el flujo interactivo; usa el piloto Python. Repo: {}",
        cli.repo.display()
    );
    std::process::exit(2);
}
