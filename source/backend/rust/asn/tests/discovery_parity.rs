//! La ruta del MCP global se copia de `install.py`, un asset de release que no se puede importar.
//! Esta prueba falla si el instalador del framework y `global_runtime_root` divergen.

#![allow(clippy::unwrap_used, clippy::expect_used)] // en pruebas, un fallo es el mensaje

use std::path::{Path, PathBuf};
use std::process::Command;

use asn::mcp::discovery::{PathEnv, Platform, global_runtime_root};

#[test]
fn global_runtime_location_matches_the_frameworks_installer() {
    let installer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../SpecNative-Development/install.py");
    if !installer.is_file() {
        eprintln!("omitida: no hay un checkout del framework junto a este repositorio");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let script = "import importlib.util,sys;\
        spec=importlib.util.spec_from_file_location('fw',sys.argv[1]);\
        m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);\
        print(m.global_runtime_root())";
    let output = Command::new("python3")
        .args(["-I", "-c", script])
        .arg(&installer)
        .env_clear()
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output();
    let Ok(output) = output else {
        eprintln!("omitida: no hay python3");
        return;
    };
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let expected = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let env = PathEnv { home: Some(home.path().to_path_buf()), ..PathEnv::default() };
    assert_eq!(global_runtime_root(Platform::current(), &env), expected);
}
