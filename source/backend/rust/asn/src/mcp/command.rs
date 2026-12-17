//! Cómo se lanza el MCP del framework para un repositorio.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::discovery::{McpRuntime, find_global_mcp, find_local_mcp};
use crate::ports::McpError;

/// Mensaje cuando no hay ningún MCP disponible.
pub const NO_MCP_MESSAGE: &str = "no se encontró el servidor MCP de SpecNative.\n\
Instálalo una vez para tu usuario con el instalador del framework:\n    python3 install.py --global\n\
(https://github.com/rafex/SpecNative-Development/releases). También puedes indicar uno con\n\
--mcp-python y --mcp-script, o dejarlo en .specnative/specnative_mcp.py.";

/// Proceso que sirve el MCP por stdio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
}

impl McpCommand {
    fn new(runtime: &McpRuntime, repo: &Path, extra: &[&str]) -> Self {
        let mut args: Vec<OsString> = vec![
            runtime.script.clone().into_os_string(),
            "--repo".into(),
            repo.as_os_str().to_owned(),
        ];
        args.extend(extra.iter().map(OsString::from));
        Self {
            program: runtime.python.clone(),
            args,
            cwd: repo.to_path_buf(),
        }
    }
}

/// Python para un script de proyecto: el venv del proyecto si existe, si no `python3`.
fn project_python(repo: &Path) -> PathBuf {
    let venv = repo.join(".specnative").join(".venv");
    [venv.join("bin").join("python3"), venv.join("bin").join("python")]
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("python3"))
}

/// Elige el MCP del framework: el indicado, el del proyecto o el global del usuario.
///
/// La descarga de un release verificado (el tercer escalón del piloto) queda para
/// TASK-AGENTE-SPECNATIV-0037.
pub fn resolve_command(
    repo: &Path,
    explicit: Option<&McpRuntime>,
    extra: &[&str],
) -> Result<McpCommand, McpError> {
    resolve_command_with(repo, explicit, extra, find_global_mcp)
}

/// Como [`resolve_command`], con la búsqueda del MCP global inyectable.
pub fn resolve_command_with(
    repo: &Path,
    explicit: Option<&McpRuntime>,
    extra: &[&str],
    global: impl FnOnce() -> Option<McpRuntime>,
) -> Result<McpCommand, McpError> {
    if let Some(runtime) = explicit {
        return Ok(McpCommand::new(runtime, repo, extra));
    }
    if let Some(script) = find_local_mcp(repo) {
        let runtime = McpRuntime {
            python: project_python(repo),
            script,
        };
        return Ok(McpCommand::new(&runtime, repo, extra));
    }
    if let Some(runtime) = global() {
        return Ok(McpCommand::new(&runtime, repo, extra));
    }
    Err(McpError::NotFound(NO_MCP_MESSAGE.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_runtime_wins_and_carries_extra_flags() {
        let runtime = McpRuntime {
            python: PathBuf::from("/venv/python"),
            script: PathBuf::from("/fw/specnative_mcp.py"),
        };
        let command = resolve_command(Path::new("/repo"), Some(&runtime), &["--enable-write-tools"]).unwrap();
        assert_eq!(command.program, PathBuf::from("/venv/python"));
        assert_eq!(
            command.args,
            ["/fw/specnative_mcp.py", "--repo", "/repo", "--enable-write-tools"].map(OsString::from)
        );
        assert_eq!(command.cwd, PathBuf::from("/repo"));
    }

    #[test]
    fn project_script_is_launched_with_the_project_venv_when_present() {
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join(".specnative").join("specnative_mcp.py");
        let python = tmp.path().join(".specnative").join(".venv").join("bin").join("python3");
        std::fs::create_dir_all(python.parent().unwrap()).unwrap();
        std::fs::write(&script, "#").unwrap();
        std::fs::write(&python, "").unwrap();
        let command = resolve_command(tmp.path(), None, &[]).unwrap();
        assert_eq!(command.program, python);
        assert_eq!(command.args[0], script.canonicalize().unwrap().into_os_string());
    }
}
