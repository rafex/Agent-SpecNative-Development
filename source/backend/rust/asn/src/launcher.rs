//! `asn-mcp`: lanza el servidor MCP del framework con la misma resolución que `asn`.
//!
//! Los clientes de IA (Codex, Claude, opencode) registran este comando para no depender de una ruta
//! concreta. Nunca arranca un servidor propio: sin MCP del proyecto ni global descarga el del último
//! release verificado ([`crate::mcp::provider`]) y, si tampoco puede, explica cómo instalarlo.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::mcp::command::{McpCommand, NO_MCP_MESSAGE, resolve_command_with};
use crate::mcp::discovery::{McpRuntime, find_global_mcp, resolve_project_repo};
use crate::mcp::provider::{self, ProviderConfig};
use crate::ports::McpError;

/// Separa `--repo` del resto, que viaja intacto al servidor (como `parse_known_args` del piloto).
pub fn split_args(args: &[OsString]) -> (Option<PathBuf>, Vec<OsString>) {
    let mut repo = None;
    let mut extra = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy();
        if text == "--repo" {
            match iter.next() {
                Some(value) => repo = Some(PathBuf::from(value)),
                None => extra.push(arg.clone()),
            }
        } else if let Some(value) = text.strip_prefix("--repo=") {
            repo = Some(PathBuf::from(value));
        } else {
            extra.push(arg.clone());
        }
    }
    (repo, extra)
}

/// El comando a ejecutar para estos argumentos, con el MCP global inyectable para las pruebas.
pub fn plan(
    args: &[OsString],
    cwd: &Path,
    global: impl FnOnce() -> Option<McpRuntime>,
) -> Result<McpCommand, McpError> {
    let (repo, extra) = split_args(args);
    let repo = match repo {
        Some(path) => path.canonicalize().unwrap_or(path),
        None => resolve_project_repo(cwd),
    };
    let extra: Vec<String> = extra.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
    let extra: Vec<&str> = extra.iter().map(String::as_str).collect();
    resolve_command_with(&repo, None, &extra, global)
}

/// Resuelve y reemplaza este proceso por el servidor. Sólo vuelve si algo falla: devuelve el código.
pub fn run(args: &[OsString]) -> i32 {
    use std::os::unix::process::CommandExt;

    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
    match plan(args, &cwd, find_global_mcp).or_else(|error| match error {
        McpError::NotFound(_) => plan(args, &cwd, remote_runtime),
        other => Err(other),
    }) {
        Ok(command) => {
            // Sin cambiar de directorio: el servidor recibe el repositorio con `--repo`.
            let error = std::process::Command::new(&command.program).args(&command.args).exec();
            eprintln!("asn-mcp: no se pudo iniciar {}: {error}", command.program.display());
            2
        }
        Err(McpError::NotFound(message)) => {
            eprintln!("asn-mcp: {}", if message.is_empty() { NO_MCP_MESSAGE } else { &message });
            2
        }
        Err(error) => {
            eprintln!("asn-mcp: {error}");
            2
        }
    }
}

/// Tercer escalón para el lanzador síncrono; los motivos de un fallo ya quedan en stderr.
fn remote_runtime() -> Option<McpRuntime> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    let config = ProviderConfig::from_env(&provider::stderr_log);
    match runtime.block_on(provider::remote_runtime(&config, &provider::stderr_log)) {
        Ok(found) => Some(found),
        Err(McpError::NotFound(message)) if message != NO_MCP_MESSAGE => {
            provider::stderr_log(&message);
            None
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn global() -> Option<McpRuntime> {
        Some(McpRuntime { python: "/g/python".into(), script: "/g/mcp.py".into() })
    }

    #[test]
    fn repo_is_taken_out_and_everything_else_is_kept_in_order() {
        let (repo, extra) = split_args(&os(&["--enable-write-tools", "--repo", "/r", "--x=1"]));
        assert_eq!(repo, Some(PathBuf::from("/r")));
        assert_eq!(extra, os(&["--enable-write-tools", "--x=1"]));
        assert_eq!(split_args(&os(&["--repo=/otro"])).0, Some(PathBuf::from("/otro")));
        assert_eq!(split_args(&os(&["--repo"])).1, os(&["--repo"]), "sin valor no se traga nada");
    }

    #[test]
    fn the_project_script_is_selected_before_the_global_runtime() {
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join(".specnative").join("specnative_mcp.py");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "#").unwrap();
        let command = plan(&os(&["--repo", tmp.path().to_str().unwrap()]), tmp.path(), global).unwrap();
        assert_eq!(command.args[0], script.canonicalize().unwrap().into_os_string());
    }

    #[test]
    fn the_global_runtime_comes_second_and_extra_arguments_reach_the_server() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().canonicalize().unwrap();
        let command =
            plan(&os(&["--repo", repo.to_str().unwrap(), "--enable-write-tools"]), tmp.path(), global).unwrap();
        assert_eq!(command.program, PathBuf::from("/g/python"));
        assert_eq!(
            command.args,
            ["/g/mcp.py", "--repo", repo.to_str().unwrap(), "--enable-write-tools"].map(OsString::from)
        );
    }

    #[test]
    fn without_a_repo_option_the_project_of_the_working_directory_is_used() {
        let tmp = tempfile::tempdir().unwrap();
        let command = plan(&[], tmp.path(), global).unwrap();
        assert_eq!(command.args[1], OsString::from("--repo"));
        assert_eq!(command.args[2], tmp.path().canonicalize().unwrap().into_os_string());
    }

    #[test]
    fn without_any_server_it_explains_how_to_install_one() {
        let tmp = tempfile::tempdir().unwrap();
        let error = plan(&[], tmp.path(), || None).unwrap_err().to_string();
        assert!(error.contains("install.py --global") && error.contains("--mcp-python"), "{error}");
    }
}
