//! El ejecutable `asn-mcp` de verdad: resuelve el MCP del proyecto, le pasa los argumentos y, sin
//! servidor, explica cómo instalar uno sin arrancar otro por su cuenta.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use std::path::Path;
use std::process::{Command, Output};

fn launcher(home: &Path, cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_asn-mcp"))
        .args(args)
        .current_dir(cwd)
        // Sin MCP global: el HOME y el directorio de datos son los de la prueba.
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        // Ni descarga del release ni caché del usuario: las pruebas no salen a la red.
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("SPECNATIVE_MCP_UPDATE", "never")
        .output()
        .unwrap()
}

/// Un proyecto cuyo "MCP" imprime los argumentos que recibe.
fn project_with_fake_mcp() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    let dir = repo.path().join(".specnative");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("specnative_mcp.py"), "import sys\nprint('ARGS', *sys.argv[1:])\n").unwrap();
    repo
}

#[test]
fn the_project_mcp_receives_the_repo_and_every_extra_argument() {
    let repo = project_with_fake_mcp();
    let home = tempfile::tempdir().unwrap();
    let root = repo.path().canonicalize().unwrap();
    let out = launcher(home.path(), repo.path(), &["--repo", repo.path().to_str().unwrap(), "--enable-write-tools"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let printed = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(printed.trim(), format!("ARGS --repo {} --enable-write-tools", root.display()));
}

#[test]
fn without_a_repo_option_the_project_of_the_working_directory_is_served() {
    let repo = project_with_fake_mcp();
    let nested = repo.path().join("docs");
    std::fs::create_dir_all(&nested).unwrap();
    let home = tempfile::tempdir().unwrap();
    let out = launcher(home.path(), &nested, &[]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let root = repo.path().canonicalize().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), format!("ARGS --repo {}", root.display()));
}

#[test]
fn without_any_server_it_exits_two_with_installation_instructions() {
    let empty = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let out = launcher(home.path(), empty.path(), &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty(), "stdout es del protocolo MCP: nada que imprimir ahí");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.starts_with("asn-mcp: ") && error.contains("install.py --global") && error.contains("--mcp-python"),
        "{error}"
    );
}
