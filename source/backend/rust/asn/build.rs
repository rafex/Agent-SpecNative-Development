//! Versión con el commit de Git (SPEC-0001: `asn --version` incluye el hash del commit).
//!
//! `ASN_VERSION` es `0.1.0+g<hash>` si se compila dentro de un repositorio Git y `0.1.0` si no
//! (por ejemplo, desde un paquete sin `.git`, o si Git rechaza el repositorio).

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success() && !text.is_empty()).then_some(text)
}

fn main() {
    let version = env!("CARGO_PKG_VERSION");
    let hash = git(&["rev-parse", "--short=12", "HEAD"]);
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        // Recompilar al cambiar de commit o de rama.
        println!("cargo:rerun-if-changed={dir}/HEAD");
        println!("cargo:rerun-if-changed={dir}/refs/heads");
        println!("cargo:rerun-if-changed={dir}/packed-refs");
    }
    println!("cargo:rerun-if-changed=build.rs");
    let full = hash.as_ref().map_or_else(|| version.to_string(), |hash| format!("{version}+g{hash}"));
    println!("cargo:rustc-env=ASN_VERSION={full}");
    println!("cargo:rustc-env=ASN_GIT_HASH={}", hash.unwrap_or_default());
}
