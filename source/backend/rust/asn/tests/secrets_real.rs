//! `asn --auth` y la resolución con sops y age reales, en un HOME aislado (nunca toca ~/.age).
//! Además comprueba que el piloto Python lee lo que escribió Rust. Se omite sin sops/age.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use std::path::Path;
use std::process::Command;

use asn::config::{LoadOptions, load_config};
use asn::env::Env;
use asn::process::{CommandRunner, SystemRunner};
use asn::secret_setup::{Prompter, authenticate};
use asn::secrets::resolve_credentials;

struct Answers;

impl Prompter for Answers {
    fn ask(&mut self, prompt: &str) -> std::io::Result<String> {
        Ok(if prompt.starts_with("Modelo") { "openai/gpt-oss-120b" } else { "https://api.example/v1" }.into())
    }

    fn ask_secret(&mut self, _prompt: &str) -> std::io::Result<String> {
        Ok("api-secret-123".into())
    }

    fn confirm(&mut self, _prompt: &str) -> std::io::Result<bool> {
        Ok(true)
    }
}

fn tools_available() -> bool {
    ["sops", "age", "age-keygen"].iter().all(|tool| SystemRunner.which(tool).is_some())
}

fn pilot_reads(home: &Path, repo: &Path) -> Option<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let python = root.join(".specnative/.venv/bin/python");
    if !python.is_file() {
        return None;
    }
    let script = "import sys; from pathlib import Path\n\
        from specnative_pilot.config import load_config\n\
        from specnative_pilot.secrets import resolve_credentials\n\
        c = resolve_credentials(load_config(Path(sys.argv[1])))\n\
        print(c.model, c.api_base, c.api_key)";
    let output = Command::new(python)
        .args(["-c", script])
        .arg(repo)
        .env_clear()
        .env("PATH", std::env::var_os("PATH")?)
        .env("HOME", home)
        .env("PYTHONPATH", root.join("pilot/src"))
        .output()
        .ok()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[test]
fn rust_encrypts_rust_decrypts_and_the_pilot_reads_it_too() {
    if !tools_available() {
        eprintln!("omitida: faltan sops, age o age-keygen");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let env = Env::with_home(&home).set("PATH", &std::env::var("PATH").unwrap_or_default());

    let (changed, cancelled) =
        authenticate(Some(&repo), &env, &mut Answers, &SystemRunner).expect("auth con sops y age reales");
    assert!(!cancelled && changed.len() == 2);

    let stored = std::fs::read_to_string(repo.join(".specnative/agent.secrets.yaml")).unwrap();
    assert!(!stored.contains("api-secret-123"), "la API key no debe quedar en claro");
    assert!(stored.contains("sops"), "el archivo debe ser un documento SOPS");

    let config = load_config(&repo, &LoadOptions::default(), &env).unwrap();
    assert_eq!(config.model, "openai/gpt-oss-120b");
    let credentials = resolve_credentials(&config, &env, &SystemRunner).expect("sops descifra con la identidad de ASN");
    assert_eq!(credentials.api_key.as_deref(), Some("api-secret-123"));
    assert_eq!(credentials.api_base.as_deref(), Some("https://api.example/v1"));

    if let Some(seen) = pilot_reads(&home, &repo) {
        assert_eq!(seen, "openai/gpt-oss-120b https://api.example/v1 api-secret-123");
    } else {
        eprintln!("paridad con el piloto omitida: no hay el venv del repositorio");
    }
}
