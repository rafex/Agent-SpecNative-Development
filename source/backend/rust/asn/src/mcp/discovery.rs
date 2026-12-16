//! Descubrimiento del MCP del framework (DEC-0006): el del proyecto o el global por usuario.

use std::env;
use std::path::{Path, PathBuf};

/// Ruta del MCP propio de un proyecto.
pub const MCP_RELATIVE_PATH: [&str; 2] = [".specnative", "specnative_mcp.py"];

/// Intérprete y script con que se lanza el MCP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpRuntime {
    pub python: PathBuf,
    pub script: PathBuf,
}

fn ancestors(start: &Path) -> Vec<PathBuf> {
    let start = start.canonicalize().unwrap_or_else(|_| start.to_path_buf());
    let base = if start.is_dir() {
        start
    } else {
        start.parent().map(Path::to_path_buf).unwrap_or(start)
    };
    base.ancestors().map(Path::to_path_buf).collect()
}

fn relative_script() -> PathBuf {
    MCP_RELATIVE_PATH.iter().collect()
}

/// El MCP de proyecto más cercano al subir hacia la raíz del sistema de archivos.
pub fn find_local_mcp(start: &Path) -> Option<PathBuf> {
    ancestors(start)
        .into_iter()
        .map(|directory| directory.join(relative_script()))
        .find(|candidate| candidate.is_file())
}

/// Raíz del proyecto: la del MCP más cercano o el directorio indicado.
pub fn resolve_project_repo(start: &Path) -> PathBuf {
    let start = start.canonicalize().unwrap_or_else(|_| start.to_path_buf());
    if let Some(local) = find_local_mcp(&start)
        && let Some(root) = local.parent().and_then(Path::parent)
    {
        return root.to_path_buf();
    }
    if start.is_dir() {
        start
    } else {
        start.parent().map(Path::to_path_buf).unwrap_or(start)
    }
}

/// Plataformas con una convención propia para el runtime global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

/// Variables de entorno que intervienen en la ruta global.
#[derive(Debug, Clone, Default)]
pub struct PathEnv {
    pub home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
}

impl PathEnv {
    pub fn from_process() -> Self {
        let get = |name: &str| env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        Self {
            home: get("HOME").or_else(|| get("USERPROFILE")),
            xdg_data_home: get("XDG_DATA_HOME"),
            local_app_data: get("LOCALAPPDATA"),
        }
    }
}

/// Dónde `install.py --global` del framework deja el MCP compartido.
///
/// Refleja `global_runtime_root()` de `install.py`, un asset de release que no se puede importar;
/// es una convención de rutas, no lógica. `tests/discovery_parity.rs` falla si divergen.
pub fn global_runtime_root(platform: Platform, env: &PathEnv) -> PathBuf {
    let home = env.home.clone().unwrap_or_default();
    match platform {
        Platform::Windows => env
            .local_app_data
            .clone()
            .unwrap_or_else(|| home.join("AppData").join("Local"))
            .join("SpecNative"),
        Platform::MacOs => home
            .join("Library")
            .join("Application Support")
            .join("SpecNative"),
        Platform::Linux => env
            .xdg_data_home
            .clone()
            .unwrap_or_else(|| home.join(".local").join("share"))
            .join("specnative"),
    }
}

fn venv_python(root: &Path, platform: Platform) -> PathBuf {
    match platform {
        Platform::Windows => root.join(".venv").join("Scripts").join("python.exe"),
        _ => root.join(".venv").join("bin").join("python3"),
    }
}

/// El MCP que el framework instaló una vez por usuario, con el Python para el que se instaló.
///
/// Sin venv propio se usa `python3` del PATH (el piloto usaba el intérprete en ejecución).
pub fn find_global_mcp_in(platform: Platform, env: &PathEnv) -> Option<McpRuntime> {
    let root = global_runtime_root(platform, env);
    let script = root.join("specnative_mcp.py");
    if !script.is_file() {
        return None;
    }
    let venv = venv_python(&root, platform);
    let python = if venv.is_file() {
        venv
    } else {
        PathBuf::from("python3")
    };
    Some(McpRuntime { python, script })
}

pub fn find_global_mcp() -> Option<McpRuntime> {
    find_global_mcp_in(Platform::current(), &PathEnv::from_process())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "# framework\n").unwrap();
    }

    #[test]
    fn finds_mcp_in_current_project() {
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join(relative_script());
        touch(&script);
        fs::create_dir_all(tmp.path().join("src")).unwrap();
        let root = tmp.path().canonicalize().unwrap();
        assert_eq!(find_local_mcp(tmp.path()).unwrap(), root.join(relative_script()));
        assert_eq!(resolve_project_repo(&tmp.path().join("src")), root);
    }

    #[test]
    fn finds_nearest_mcp_in_parent() {
        let tmp = tempfile::tempdir().unwrap();
        touch(&tmp.path().join(relative_script()));
        let nested = tmp.path().join("src").join("feature");
        fs::create_dir_all(&nested).unwrap();
        let root = tmp.path().canonicalize().unwrap();
        assert_eq!(find_local_mcp(&nested).unwrap(), root.join(relative_script()));
    }

    #[test]
    fn missing_mcp_keeps_explicit_start_as_project() {
        let tmp = tempfile::tempdir().unwrap();
        let nested = tmp.path().join("src");
        fs::create_dir_all(&nested).unwrap();
        assert!(find_local_mcp(&nested).is_none());
        assert_eq!(resolve_project_repo(&nested), nested.canonicalize().unwrap());
    }

    #[test]
    fn global_runtime_is_found_with_the_python_it_was_installed_for() {
        let tmp = tempfile::tempdir().unwrap();
        let env = PathEnv {
            xdg_data_home: Some(tmp.path().to_path_buf()),
            ..PathEnv::default()
        };
        let root = tmp.path().join("specnative");
        touch(&root.join("specnative_mcp.py"));
        touch(&root.join(".venv").join("bin").join("python3"));
        let runtime = find_global_mcp_in(Platform::Linux, &env).unwrap();
        assert_eq!(runtime.script, root.join("specnative_mcp.py"));
        assert_eq!(runtime.python, root.join(".venv").join("bin").join("python3"));
    }

    #[test]
    fn global_runtime_without_its_own_venv_uses_python3_from_path() {
        let tmp = tempfile::tempdir().unwrap();
        let env = PathEnv {
            xdg_data_home: Some(tmp.path().to_path_buf()),
            ..PathEnv::default()
        };
        touch(&tmp.path().join("specnative").join("specnative_mcp.py"));
        assert_eq!(
            find_global_mcp_in(Platform::Linux, &env).unwrap().python,
            PathBuf::from("python3")
        );
    }

    #[test]
    fn no_global_runtime_means_none() {
        let tmp = tempfile::tempdir().unwrap();
        let env = PathEnv {
            xdg_data_home: Some(tmp.path().to_path_buf()),
            ..PathEnv::default()
        };
        assert!(find_global_mcp_in(Platform::Linux, &env).is_none());
    }

    #[test]
    fn root_follows_each_platform_convention() {
        let env = PathEnv {
            home: Some(PathBuf::from("/h")),
            ..PathEnv::default()
        };
        assert_eq!(
            global_runtime_root(Platform::Linux, &env),
            PathBuf::from("/h/.local/share/specnative")
        );
        assert_eq!(
            global_runtime_root(Platform::MacOs, &env),
            PathBuf::from("/h/Library/Application Support/SpecNative")
        );
        assert_eq!(
            global_runtime_root(Platform::Windows, &env),
            PathBuf::from("/h/AppData/Local/SpecNative")
        );
    }
}
