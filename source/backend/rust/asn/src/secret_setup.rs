//! Asistentes de credenciales: `asn --auth` y `asn secrets init`.
//!
//! La API key sólo viaja por stdin hacia `sops` y se guarda cifrada; el modelo y el endpoint
//! van en `agent.toml`. Todas las escrituras son atómicas y con permisos 0600.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::json;

use crate::config::{DEFAULT_GOPASS_FILE, DEFAULT_SOPS_FILE};
use crate::env::Env;
use crate::process::{Cmd, CommandRunner};

const DEFAULT_API_BASE: &str = "https://api.openai.com/v1";

#[derive(Debug, thiserror::Error)]
pub enum SecretSetupError {
    #[error("{0}")]
    Setup(String),
    /// Faltan herramientas; el mensaje trae la guía de instalación.
    #[error("{0}")]
    ToolsMissing(String),
}

fn setup<T>(message: impl Into<String>) -> Result<T, SecretSetupError> {
    Err(SecretSetupError::Setup(message.into()))
}

/// Entrada interactiva, sustituible en pruebas.
pub trait Prompter {
    fn ask(&mut self, prompt: &str) -> std::io::Result<String>;
    fn ask_secret(&mut self, prompt: &str) -> std::io::Result<String>;
    fn confirm(&mut self, prompt: &str) -> std::io::Result<bool>;
}

/// Entrada por terminal; la API key se lee sin eco.
#[derive(Debug, Default)]
pub struct TerminalPrompter;

impl Prompter for TerminalPrompter {
    fn ask(&mut self, prompt: &str) -> std::io::Result<String> {
        print!("{prompt}");
        std::io::stdout().flush()?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    }

    fn ask_secret(&mut self, prompt: &str) -> std::io::Result<String> {
        rpassword::prompt_password(prompt)
    }

    fn confirm(&mut self, prompt: &str) -> std::io::Result<bool> {
        let answer = self.ask(&format!("{prompt} [s/N] "))?;
        Ok(matches!(answer.trim().to_lowercase().as_str(), "s" | "si" | "sí" | "y" | "yes"))
    }
}

fn io_error(error: std::io::Error) -> SecretSetupError {
    SecretSetupError::Setup(format!("no se pudo leer la entrada: {error}"))
}

fn install_guidance(missing: &[&str]) -> String {
    let command = if cfg!(target_os = "macos") {
        "brew install sops age".to_string()
    } else if cfg!(target_os = "windows") {
        "Instala SOPS y age con el gestor de paquetes disponible, por ejemplo Scoop o Chocolatey.".into()
    } else if cfg!(target_os = "linux") {
        let distro = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("ID=").map(|id| id.trim().trim_matches('"').to_lowercase()))
            })
            .unwrap_or_default();
        match distro.as_str() {
            "debian" | "ubuntu" | "linuxmint" | "pop" => "sudo apt install age sops".into(),
            "fedora" | "rhel" | "centos" => "sudo dnf install age sops".into(),
            "arch" | "manjaro" | "endeavouros" => "sudo pacman -S age sops".into(),
            _ => "Instala `sops` y `age` con el gestor de paquetes de tu distribución.".into(),
        }
    } else {
        "Instala `sops` y `age` desde sus instrucciones oficiales para tu sistema.".into()
    };
    let names = missing.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
    format!("Faltan {names}. Instálalos y vuelve a ejecutar `asn --auth`.\n{command}")
}

struct Tools {
    sops: PathBuf,
    age_keygen: PathBuf,
}

fn require_auth_tools(runner: &dyn CommandRunner) -> Result<Tools, SecretSetupError> {
    let names = ["sops", "age", "age-keygen"];
    let missing: Vec<&str> = names.into_iter().filter(|n| runner.which(n).is_none()).collect();
    if !missing.is_empty() {
        return Err(SecretSetupError::ToolsMissing(install_guidance(&missing)));
    }
    let find = |name: &str| runner.which(name).unwrap_or_else(|| PathBuf::from(name));
    Ok(Tools { sops: find("sops"), age_keygen: find("age-keygen") })
}

fn require_command(runner: &dyn CommandRunner, name: &str) -> Result<PathBuf, SecretSetupError> {
    runner.which(name).map_or_else(|| setup(format!("No se encontró `{name}` en PATH.")), Ok)
}

fn run_auth_command(runner: &dyn CommandRunner, cmd: Cmd) -> Result<String, SecretSetupError> {
    let name = cmd.program.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    match runner.run(&cmd) {
        Ok(outcome) if outcome.success => Ok(outcome.stdout),
        Ok(_) => setup(format!("`{name}` falló; revisa la configuración de SOPS/age.")),
        Err(_) => setup(format!("No se pudo ejecutar `{name}`.")),
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Ok(())
}

fn age_identity(tools: &Tools, env: &Env, runner: &dyn CommandRunner) -> Result<(PathBuf, String), SecretSetupError> {
    let identity = env.age_identity_file();
    let parent = identity.parent().unwrap_or(Path::new("."));
    let fail = |e: std::io::Error| SecretSetupError::Setup(format!("no se pudo preparar la identidad age: {e}"));
    std::fs::create_dir_all(parent).map_err(fail)?;
    set_mode(parent, 0o700).map_err(fail)?;
    let keygen = |args: &[&str]| Cmd {
        program: tools.age_keygen.clone(),
        args: args.iter().map(ToString::to_string).collect(),
        ..Cmd::default()
    };
    let path = identity.to_string_lossy().into_owned();
    if !identity.exists() {
        run_auth_command(runner, keygen(&["-o", &path]))?;
        set_mode(&identity, 0o600).map_err(fail)?;
    }
    if !identity.is_file() {
        return setup(format!("La identidad age no es un archivo regular: {}", identity.display()));
    }
    set_mode(&identity, 0o600).map_err(fail)?;
    let recipient = run_auth_command(runner, keygen(&["-y", &path]))?.trim().to_string();
    if !recipient.starts_with("age1") {
        return setup("age-keygen no devolvió un recipient age válido.");
    }
    Ok((identity, recipient))
}

fn encrypt_sops(
    runner: &dyn CommandRunner,
    sops: &Path,
    payload: &str,
    target: &Path,
    recipient: Option<&str>,
    identity: Option<&Path>,
    cwd: Option<&Path>,
) -> Result<String, SecretSetupError> {
    let mut args: Vec<String> = ["encrypt", "--input-type", "json", "--output-type", "yaml"].map(String::from).to_vec();
    if let Some(recipient) = recipient {
        args.extend(["--age".into(), recipient.into()]);
    }
    args.extend(["--filename-override".into(), target.to_string_lossy().into_owned()]);
    // En Windows no existe /dev/stdin: se usa un archivo temporal 0600 que se borra al salir.
    let temporary = if cfg!(unix) {
        None
    } else {
        let mut file = tempfile::NamedTempFile::new().map_err(|e| SecretSetupError::Setup(e.to_string()))?;
        file.write_all(payload.as_bytes()).map_err(|e| SecretSetupError::Setup(e.to_string()))?;
        Some(file)
    };
    let input = match &temporary {
        None => {
            args.push("/dev/stdin".into());
            Some(payload.to_string())
        }
        Some(file) => {
            args.push(file.path().to_string_lossy().into_owned());
            None
        }
    };
    let env = identity
        .map(|id| vec![("SOPS_AGE_KEY_FILE".to_string(), id.to_string_lossy().into_owned())])
        .unwrap_or_default();
    run_auth_command(runner, Cmd { program: sops.to_path_buf(), args, cwd: cwd.map(Path::to_path_buf), input, env })
}

fn slug(value: &str) -> String {
    let replaced: String = value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' })
        .collect();
    let mut collapsed = String::new();
    for c in replaced.chars() {
        if !(c == '-' && collapsed.ends_with('-')) {
            collapsed.push(c);
        }
    }
    let trimmed = collapsed.trim_matches(['-', '.']);
    if trimmed.is_empty() { "project".into() } else { trimmed.into() }
}

fn relative(path: &Path, repo: &Path) -> String {
    let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let path_c = canonical(path.parent().unwrap_or(path)).join(path.file_name().unwrap_or_default());
    path_c
        .strip_prefix(canonical(repo))
        .map_or_else(|_| path.to_string_lossy().into_owned(), |p| p.to_string_lossy().replace('\\', "/"))
}

fn is_table_header(line: &str) -> bool {
    static_regex(r"^\s*\[[^\[][^\]]*\]\s*(?:#.*)?$").is_match(line)
}

fn static_regex(pattern: &str) -> Regex {
    // Los patrones son constantes de este módulo; compilarlos no puede fallar.
    #[allow(clippy::expect_used)]
    Regex::new(pattern).expect("patrón constante válido")
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

/// Inserta o reemplaza `model` y `api_base` en `[agent]` conservando el resto del archivo.
pub fn upsert_agent_settings(content: &str, model: &str, api_base: &str) -> Result<String, SecretSetupError> {
    if !content.trim().is_empty() {
        let Ok(parsed) = content.parse::<toml::Table>() else {
            return setup("agent.toml: TOML inválido; no se modificó la configuración.");
        };
        if parsed.get("agent").is_some_and(|agent| !agent.is_table()) {
            return setup("agent.toml: [agent] debe ser una tabla.");
        }
    }
    let mut content = content.to_string();
    let mut lines: Vec<String> = content.split_inclusive('\n').map(String::from).collect();
    let agent_header = static_regex(r"^\s*\[agent\]\s*(?:#.*)?$");
    let (start, end) = if let Some(start) = lines.iter().position(|l| agent_header.is_match(l)) {
        let end = (start + 1..lines.len()).find(|&i| is_table_header(&lines[i])).unwrap_or(lines.len());
        (start, end)
    } else {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        if !content.trim().is_empty() {
            content.push('\n');
        }
        lines = content.split_inclusive('\n').map(String::from).collect();
        let start = lines.len();
        lines.push("[agent]\n".into());
        (start, lines.len())
    };

    let values = [("model", model), ("api_base", api_base)];
    let replacements: BTreeMap<&str, String> =
        values.iter().map(|(key, value)| (*key, format!("{key} = {}\n", json_string(value)))).collect();
    let setting = static_regex(r"^\s*(model|api_base)\s*=.*(?:\n)?$");
    let mut found: Vec<&str> = Vec::new();
    for line in lines.iter_mut().take(end).skip(start + 1) {
        if let Some(caps) = setting.captures(line) {
            let key = if &caps[1] == "model" { "model" } else { "api_base" };
            *line = replacements[key].clone();
            found.push(key);
        }
    }
    let additions: Vec<String> =
        values.iter().filter(|(key, _)| !found.contains(key)).map(|(key, _)| replacements[key].clone()).collect();
    if !additions.is_empty() {
        let mut insertion = end;
        while insertion > start + 1 && lines[insertion - 1].trim().is_empty() {
            insertion -= 1;
        }
        for (offset, addition) in additions.into_iter().enumerate() {
            lines.insert(insertion + offset, addition);
        }
    }
    Ok(lines.concat())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SetupBackend {
    Sops,
    Gopass,
}

impl SetupBackend {
    fn name(self) -> &'static str {
        match self {
            Self::Sops => "sops",
            Self::Gopass => "gopass",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Sops => "file",
            Self::Gopass => "gopass_file",
        }
    }
}

fn secrets_block(backend: SetupBackend, target: &Path, repo: &Path) -> String {
    format!("[secrets]\nbackend = \"{}\"\n{} = \"{}\"\n", backend.name(), backend.key(), relative(target, repo))
}

/// Contenido nuevo de `.specnative/agent.toml` con el bloque `[secrets]` y, si procede, el modelo.
fn agent_config(
    repo: &Path,
    backend: SetupBackend,
    target: &Path,
    replace_existing: bool,
    model: Option<(&str, &str)>,
) -> Result<(PathBuf, String), SecretSetupError> {
    let path = repo.join(".specnative").join("agent.toml");
    let original = std::fs::read_to_string(&path).unwrap_or_default();
    let block = secrets_block(backend, target, repo);
    let mut updated;
    if original.trim().is_empty() {
        updated = block;
    } else {
        let Ok(parsed) = original.parse::<toml::Table>() else {
            return setup(format!("{}: TOML inválido; no se modificó el proyecto.", path.display()));
        };
        match parsed.get("secrets") {
            None => {
                updated = original.clone();
                if !updated.ends_with('\n') {
                    updated.push('\n');
                }
                updated.push('\n');
                updated.push_str(&block);
            }
            Some(existing) => {
                let matches = existing.get("backend").and_then(toml::Value::as_str) == Some(backend.name())
                    && existing.get(backend.key()).and_then(toml::Value::as_str) == Some(&relative(target, repo));
                if matches {
                    updated = original.clone();
                } else if !replace_existing {
                    return setup(format!("{}: ya contiene una configuración [secrets] diferente.", path.display()));
                } else {
                    let lines: Vec<&str> = original.split_inclusive('\n').collect();
                    let Some(start) = lines.iter().position(|l| l.trim() == "[secrets]") else {
                        return setup(format!("{}: no se pudo ubicar la tabla [secrets].", path.display()));
                    };
                    let end = (start + 1..lines.len()).find(|&i| is_table_header(lines[i])).unwrap_or(lines.len());
                    updated = lines[..start].concat() + &block;
                    if end < lines.len() {
                        if !updated.ends_with("\n\n") {
                            updated.push('\n');
                        }
                        updated.push_str(&lines[end..].concat());
                    }
                }
            }
        }
    }
    if let Some((model, api_base)) = model {
        updated = upsert_agent_settings(&updated, model, api_base)?;
    }
    Ok((path, updated))
}

/// Escribe todos los archivos o ninguno: primero temporales 0600, después renombres.
fn atomic_write(updates: &BTreeMap<PathBuf, Vec<u8>>) -> Result<(), SecretSetupError> {
    let fail = |e: std::io::Error| SecretSetupError::Setup(format!("no se pudo escribir: {e}"));
    let mut staged = Vec::new();
    for (path, content) in updates {
        let parent = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent).map_err(fail)?;
        let mut file = tempfile::Builder::new()
            .prefix(&format!(".{}.", path.file_name().unwrap_or_default().to_string_lossy()))
            .tempfile_in(parent)
            .map_err(fail)?;
        set_mode(file.path(), 0o600).map_err(fail)?;
        file.write_all(content).map_err(fail)?;
        staged.push((file, path));
    }
    for (file, path) in staged {
        file.persist(path).map_err(|e| fail(e.error))?;
    }
    Ok(())
}

/// Opciones de `asn secrets init`.
#[derive(Debug, Clone, Default)]
pub struct InitOptions {
    pub secrets_file: Option<PathBuf>,
    pub gopass_file: Option<PathBuf>,
    pub prefix: Option<String>,
}

fn gopass_references(
    runner: &dyn CommandRunner,
    repo: &Path,
    prefix: Option<&str>,
) -> Result<(String, Vec<String>), SecretSetupError> {
    require_command(runner, "gopass")?;
    let default = format!("specnative/{}", slug(&repo.file_name().unwrap_or_default().to_string_lossy()));
    let namespace = prefix.map_or(default, |p| p.trim_matches('/').to_string());
    if namespace.is_empty() {
        return setup("El prefijo gopass no puede estar vacío.");
    }
    let refs = [
        ("model", format!("{namespace}/model")),
        ("api_base", format!("{namespace}/api-base")),
        ("api_key", format!("{namespace}/api-key")),
    ];
    let content =
        refs.iter().fold("[references]\n".to_string(), |acc, (key, value)| acc + &format!("{key} = \"{value}\"\n"));
    let commands = refs.iter().map(|(_, value)| format!("gopass insert {value}")).collect();
    Ok((content, commands))
}

/// Crea las referencias gopass o el archivo SOPS del proyecto y enlaza `agent.toml`.
///
/// Devuelve los archivos escritos y los comandos que el usuario debe ejecutar a mano.
pub fn initialize_secrets(
    repo: &Path,
    backend: &str,
    options: &InitOptions,
    prompter: &mut dyn Prompter,
    runner: &dyn CommandRunner,
) -> Result<(Vec<PathBuf>, Vec<String>), SecretSetupError> {
    let Ok(repo) = repo.canonicalize() else {
        return setup(format!("El proyecto no existe: {}", repo.display()));
    };
    if !repo.is_dir() {
        return setup(format!("El proyecto no existe: {}", repo.display()));
    }
    let backend = match backend {
        "sops" => SetupBackend::Sops,
        "gopass" => SetupBackend::Gopass,
        _ => return setup("El backend debe ser `sops` o `gopass`."),
    };
    let chosen = match backend {
        SetupBackend::Sops => options.secrets_file.clone().unwrap_or_else(|| DEFAULT_SOPS_FILE.into()),
        SetupBackend::Gopass => options.gopass_file.clone().unwrap_or_else(|| DEFAULT_GOPASS_FILE.into()),
    };
    let target = if chosen.is_absolute() { chosen } else { repo.join(chosen) };
    if target.exists() {
        return setup(format!("{} ya existe; no se sobrescribirá.", target.display()));
    }

    let mut instructions = Vec::new();
    let mut model: Option<(String, String)> = None;
    let content = match backend {
        SetupBackend::Sops => {
            require_command(runner, "sops")?;
            require_command(runner, "age")?;
            let name = prompter.ask("Modelo: ").map_err(io_error)?.trim().to_string();
            let api_base = prompter.ask("API base (opcional): ").map_err(io_error)?.trim().to_string();
            let api_key = prompter.ask_secret("API key: ").map_err(io_error)?;
            if name.is_empty() {
                return setup("El modelo no puede estar vacío.");
            }
            if api_key.is_empty() {
                return setup("La API key no puede estar vacía.");
            }
            let sops = require_command(runner, "sops")?;
            let payload = json!({ "api_key": api_key }).to_string();
            let encrypted = encrypt_sops(runner, &sops, &payload, &target, None, None, Some(&repo))?;
            if encrypted.trim().is_empty() {
                return setup("SOPS no pudo cifrar las credenciales; revisa la configuración de age.");
            }
            model = Some((name, if api_base.is_empty() { DEFAULT_API_BASE.into() } else { api_base }));
            encrypted
        }
        SetupBackend::Gopass => {
            let (content, commands) = gopass_references(runner, &repo, options.prefix.as_deref())?;
            instructions = commands;
            content
        }
    };
    let (config_path, config_content) =
        agent_config(&repo, backend, &target, false, model.as_ref().map(|(m, b)| (m.as_str(), b.as_str())))?;
    let mut updates = BTreeMap::from([(target, content.into_bytes())]);
    if std::fs::read(&config_path).ok().as_deref() != Some(config_content.as_bytes()) {
        updates.insert(config_path, config_content.into_bytes());
    }
    atomic_write(&updates)?;
    Ok((updates.into_keys().collect(), instructions))
}

/// Pide modelo, endpoint y API key y los guarda cifrados, global o para un proyecto.
///
/// Devuelve los archivos escritos y si el usuario canceló el reemplazo.
pub fn authenticate(
    repo: Option<&Path>,
    env: &Env,
    prompter: &mut dyn Prompter,
    runner: &dyn CommandRunner,
) -> Result<(Vec<PathBuf>, bool), SecretSetupError> {
    let project = match repo {
        Some(path) => match path.canonicalize() {
            Ok(resolved) if resolved.is_dir() => Some(resolved),
            _ => return setup(format!("El proyecto no existe: {}", path.display())),
        },
        None => None,
    };
    let target = project.as_ref().map_or_else(|| env.global_sops_file(), |p| p.join(DEFAULT_SOPS_FILE));
    let config_would_change = match &project {
        Some(project) => {
            let (path, updated) = agent_config(project, SetupBackend::Sops, &target, true, None)?;
            path.exists() && std::fs::read(&path).ok().as_deref() != Some(updated.as_bytes())
        }
        None => false,
    };
    if target.exists() || config_would_change {
        let parent = target.parent().unwrap_or(Path::new("."));
        let question = format!("¿Reemplazar las credenciales/configuración ASN en {}?", parent.display());
        if !prompter.confirm(&question).map_err(io_error)? {
            return Ok((Vec::new(), true));
        }
    }
    let tools = require_auth_tools(runner)?;

    let model = prompter.ask("Modelo: ").map_err(io_error)?.trim().to_string();
    let api_base = prompter.ask("API base (opcional; vacío para OpenAI): ").map_err(io_error)?.trim().to_string();
    let api_key = prompter.ask_secret("API key (entrada oculta): ").map_err(io_error)?;
    if model.is_empty() {
        return setup("El modelo no puede estar vacío.");
    }
    if api_key.is_empty() {
        return setup("La API key no puede estar vacía.");
    }
    let api_base = if api_base.is_empty() { DEFAULT_API_BASE.to_string() } else { api_base };

    let (identity, recipient) = age_identity(&tools, env, runner)?;
    let payload = json!({ "api_key": api_key }).to_string();
    let encrypted = encrypt_sops(runner, &tools.sops, &payload, &target, Some(&recipient), Some(&identity), None)?;
    if encrypted.trim().is_empty() {
        return setup("SOPS no devolvió un archivo cifrado.");
    }
    let mut updates = BTreeMap::from([(target.clone(), encrypted.into_bytes())]);
    let (config_path, config_content) = match &project {
        Some(project) => agent_config(project, SetupBackend::Sops, &target, true, Some((&model, &api_base)))?,
        None => {
            let path = env.global_agent_config_file();
            let original = std::fs::read_to_string(&path).unwrap_or_default();
            (path, upsert_agent_settings(&original, &model, &api_base)?)
        }
    };
    updates.insert(config_path, config_content.into_bytes());
    if project.is_none() {
        let parent = target.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent).map_err(|e| SecretSetupError::Setup(e.to_string()))?;
        set_mode(parent, 0o700).map_err(|e| SecretSetupError::Setup(e.to_string()))?;
    }
    atomic_write(&updates)?;
    Ok((updates.into_keys().collect(), false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::Outcome;
    use crate::secrets::testing::FakeRunner;

    /// Entrada guionizada; falla si se pide algo que no debía pedirse.
    struct Script {
        model: &'static str,
        api_base: &'static str,
        key: &'static str,
        replace: Option<bool>,
        asked: Vec<String>,
    }

    impl Script {
        fn new(replace: Option<bool>) -> Self {
            Self {
                model: "model-id",
                api_base: "https://api.example/v1",
                key: "api-secret",
                replace,
                asked: Vec::new(),
            }
        }
    }

    impl Prompter for Script {
        fn ask(&mut self, prompt: &str) -> std::io::Result<String> {
            self.asked.push(prompt.to_string());
            Ok(if prompt.starts_with("Modelo") { self.model } else { self.api_base }.to_string())
        }

        fn ask_secret(&mut self, prompt: &str) -> std::io::Result<String> {
            self.asked.push(prompt.to_string());
            Ok(self.key.to_string())
        }

        fn confirm(&mut self, _prompt: &str) -> std::io::Result<bool> {
            Ok(self.replace.expect("no debía pedirse confirmación"))
        }
    }

    fn age_runner() -> FakeRunner {
        FakeRunner::new(|cmd| {
            let args = &cmd.args;
            if args.first().map(String::as_str) == Some("-o") {
                std::fs::write(&args[1], "AGE-SECRET-KEY-test\n").unwrap();
                return Outcome { success: true, stdout: String::new() };
            }
            let stdout = if args.first().map(String::as_str) == Some("-y") {
                "age1recipient\n"
            } else {
                "sops: encrypted output\n"
            };
            Outcome { success: true, stdout: stdout.into() }
        })
    }

    fn env(tmp: &Path) -> Env {
        Env::with_home(tmp.join("home"))
    }

    #[test]
    fn gopass_init_creates_references_and_does_not_store_secrets() {
        let tmp = tempfile::tempdir().unwrap();
        let options = InitOptions { prefix: Some("specnative/demo".into()), ..InitOptions::default() };
        let (_, instructions) =
            initialize_secrets(tmp.path(), "gopass", &options, &mut Script::new(None), &FakeRunner::ok("")).unwrap();
        let refs = std::fs::read_to_string(tmp.path().join(".specnative/agent.gopass.toml")).unwrap();
        assert!(refs.contains("api-key"));
        assert!(std::fs::read_to_string(tmp.path().join(".specnative/agent.toml")).unwrap().contains("[secrets]"));
        assert_eq!(
            instructions,
            [
                "gopass insert specnative/demo/model",
                "gopass insert specnative/demo/api-base",
                "gopass insert specnative/demo/api-key"
            ]
        );
    }

    #[test]
    fn sops_init_encrypts_in_memory_and_updates_config() {
        let tmp = tempfile::tempdir().unwrap();
        let runner = FakeRunner::ok("sops: encrypted output\n");
        let mut script = Script::new(None);
        script.model = "model";
        script.api_base = "https://api";
        script.key = "secret-key";
        let (changed, instructions) =
            initialize_secrets(tmp.path(), "sops", &InitOptions::default(), &mut script, &runner).unwrap();
        assert!(instructions.is_empty());
        let secrets = tmp.path().canonicalize().unwrap().join(".specnative/agent.secrets.yaml");
        let stored = std::fs::read_to_string(&secrets).unwrap();
        assert_eq!(stored, "sops: encrypted output\n");
        assert!(!stored.contains("secret-key"));
        let call = &runner.calls()[0];
        assert_eq!(
            call.args,
            [
                "encrypt",
                "--input-type",
                "json",
                "--output-type",
                "yaml",
                "--filename-override",
                &secrets.to_string_lossy(),
                "/dev/stdin"
            ]
        );
        assert!(call.input.as_deref().unwrap().contains("secret-key"));
        assert_eq!(changed.len(), 2);
        let config = std::fs::read_to_string(tmp.path().join(".specnative/agent.toml")).unwrap();
        assert!(config.contains("model = \"model\"") && config.contains("api_base = \"https://api\""));
        assert!(!config.contains("secret-key"));
    }

    #[test]
    fn init_refuses_to_overwrite_an_existing_target() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join(".specnative")).unwrap();
        std::fs::write(tmp.path().join(".specnative/agent.gopass.toml"), "x").unwrap();
        let error = initialize_secrets(
            tmp.path(),
            "gopass",
            &InitOptions::default(),
            &mut Script::new(None),
            &FakeRunner::ok(""),
        )
        .unwrap_err();
        assert!(error.to_string().contains("no se sobrescribirá"));
    }

    #[test]
    fn auth_creates_global_sops_file_and_age_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        let runner = age_runner();
        let (changed, cancelled) = authenticate(None, &env, &mut Script::new(None), &runner).unwrap();
        assert!(!cancelled);
        let target = env.global_sops_file();
        assert_eq!(changed, [target.clone(), target.parent().unwrap().join("agent.toml")]);
        let stored = std::fs::read_to_string(&target).unwrap();
        assert_eq!(stored, "sops: encrypted output\n");
        assert!(!stored.contains("api-secret"));
        let identity = env.age_identity_file();
        assert_eq!(std::fs::read_to_string(&identity).unwrap(), "AGE-SECRET-KEY-test\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(identity.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(target.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let calls = runner.calls();
        let encrypt = calls.last().unwrap();
        assert!(encrypt.args.contains(&"--age".to_string()) && encrypt.args.contains(&"age1recipient".to_string()));
        assert!(encrypt.env.contains(&("SOPS_AGE_KEY_FILE".into(), identity.to_string_lossy().into_owned())));
        assert!(encrypt.input.as_deref().unwrap().contains("api-secret"));
        let global = std::fs::read_to_string(env.global_agent_config_file()).unwrap();
        assert!(global.contains("[agent]") && global.contains("model = \"model-id\""));
    }

    #[test]
    fn auth_can_write_project_scoped_credentials() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        std::fs::create_dir_all(env.age_identity_file().parent().unwrap()).unwrap();
        std::fs::write(env.age_identity_file(), "AGE-SECRET-KEY-test\n").unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let (changed, cancelled) =
            authenticate(Some(&repo), &env, &mut Script::new(Some(false)), &age_runner()).unwrap();
        assert!(!cancelled);
        let repo = repo.canonicalize().unwrap();
        assert!(changed.contains(&repo.join(".specnative/agent.secrets.yaml")));
        assert!(changed.contains(&repo.join(".specnative/agent.toml")));
        let config = std::fs::read_to_string(repo.join(".specnative/agent.toml")).unwrap();
        assert!(config.contains("backend = \"sops\""));
    }

    #[test]
    fn auth_replacement_requires_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        std::fs::create_dir_all(env.global_sops_file().parent().unwrap()).unwrap();
        std::fs::write(env.global_sops_file(), "old encrypted data").unwrap();
        let runner = FakeRunner::failing().without("sops");
        let mut script = Script::new(Some(false));
        let (changed, cancelled) = authenticate(None, &env, &mut script, &runner).unwrap();
        assert!(cancelled && changed.is_empty());
        assert!(script.asked.is_empty(), "no debe pedir credenciales");
        assert_eq!(std::fs::read_to_string(env.global_sops_file()).unwrap(), "old encrypted data");
    }

    #[test]
    fn auth_replaces_the_existing_global_file_after_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        std::fs::create_dir_all(env.global_sops_file().parent().unwrap()).unwrap();
        std::fs::write(env.global_sops_file(), "old encrypted data").unwrap();
        std::fs::create_dir_all(env.age_identity_file().parent().unwrap()).unwrap();
        std::fs::write(env.age_identity_file(), "AGE-SECRET-KEY-test").unwrap();
        let (changed, cancelled) = authenticate(None, &env, &mut Script::new(Some(true)), &age_runner()).unwrap();
        assert!(!cancelled && changed.len() == 2);
        assert_eq!(std::fs::read_to_string(env.global_sops_file()).unwrap(), "sops: encrypted output\n");
    }

    #[test]
    fn auth_missing_tools_reports_install_guidance() {
        let tmp = tempfile::tempdir().unwrap();
        let runner = FakeRunner::ok("").without("sops");
        let error = authenticate(None, &env(tmp.path()), &mut Script::new(None), &runner).unwrap_err();
        assert!(matches!(error, SecretSetupError::ToolsMissing(_)));
        assert!(error.to_string().contains("Instálalos y vuelve a ejecutar `asn --auth`"));
    }

    #[test]
    fn auth_rejects_empty_model_or_key() {
        let tmp = tempfile::tempdir().unwrap();
        let mut no_model = Script::new(None);
        no_model.model = "";
        assert!(authenticate(None, &env(tmp.path()), &mut no_model, &age_runner()).is_err());
        let mut no_key = Script::new(None);
        no_key.key = "";
        assert!(authenticate(None, &env(tmp.path()), &mut no_key, &age_runner()).is_err());
    }

    #[test]
    fn upsert_adds_a_new_agent_table_and_preserves_other_content() {
        let result = upsert_agent_settings("[mcp]\npython = \"p\"\nscript = \"s\"\n", "m", "https://b").unwrap();
        assert!(result.starts_with("[mcp]\npython = \"p\""));
        assert!(result.ends_with("[agent]\nmodel = \"m\"\napi_base = \"https://b\"\n"));
        let parsed: toml::Table = result.parse().unwrap();
        assert_eq!(parsed["agent"]["model"].as_str(), Some("m"));
    }

    #[test]
    fn upsert_replaces_existing_keys_in_place_and_keeps_comments() {
        let original = "[agent]\n# modelo\nmodel = \"old\"\nmax_steps = 12\n\n[secrets]\nbackend = \"sops\"\n";
        let result = upsert_agent_settings(original, "new", "https://b").unwrap();
        assert_eq!(
            result,
            "[agent]\n# modelo\nmodel = \"new\"\nmax_steps = 12\napi_base = \"https://b\"\n\n[secrets]\nbackend = \"sops\"\n"
        );
    }

    #[test]
    fn upsert_rejects_invalid_toml_without_touching_it() {
        assert!(upsert_agent_settings("[agent\nmodel =", "m", "b").is_err());
        assert!(upsert_agent_settings("agent = 3\n", "m", "b").is_err());
    }

    #[test]
    fn a_different_secrets_table_needs_replace_permission() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join(".specnative")).unwrap();
        std::fs::write(
            tmp.path().join(".specnative/agent.toml"),
            "[agent]\nmax_steps = 3\n\n[secrets]\nbackend = \"gopass\"\ngopass_file = \"x.toml\"\n\n[mcp]\npython = \"p\"\nscript = \"s\"\n",
        )
        .unwrap();
        let repo = tmp.path().canonicalize().unwrap();
        let target = repo.join(".specnative/agent.secrets.yaml");
        assert!(agent_config(&repo, SetupBackend::Sops, &target, false, None).is_err());
        let (_, text) = agent_config(&repo, SetupBackend::Sops, &target, true, None).unwrap();
        let parsed: toml::Table = text.parse().unwrap();
        assert_eq!(parsed["secrets"]["backend"].as_str(), Some("sops"));
        assert_eq!(parsed["secrets"]["file"].as_str(), Some(".specnative/agent.secrets.yaml"));
        assert_eq!(parsed["mcp"]["python"].as_str(), Some("p"));
        assert_eq!(parsed["agent"]["max_steps"].as_integer(), Some(3));
    }

    #[test]
    fn slug_matches_the_pilot_rules() {
        assert_eq!(slug("My Project!"), "My-Project");
        assert_eq!(slug("..."), "project");
        assert_eq!(slug("a__b.c"), "a__b.c");
    }
}
