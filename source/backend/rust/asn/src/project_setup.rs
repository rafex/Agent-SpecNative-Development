//! `asn setup`: instala la skill y registra los servidores MCP en los clientes de IA del proyecto.
//!
//! No sobrescribe configuración ajena: si un servidor ya existe con otros valores, falla sin escribir.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

pub const SKILL_TEXT: &str = include_str!("../resources/specnative-agent/SKILL.md");
pub const HELP_TEXT: &str = include_str!("../resources/specnative-agent/help.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Client {
    Codex,
    Claude,
    OpenCode,
}

impl Client {
    pub const ALL: [Client; 3] = [Client::Codex, Client::Claude, Client::OpenCode];

    pub fn name(self) -> &'static str {
        match self {
            Client::Codex => "codex",
            Client::Claude => "claude",
            Client::OpenCode => "opencode",
        }
    }

    fn skill_path(self) -> PathBuf {
        let base = match self {
            Client::Codex => ".codex",
            Client::Claude => ".claude",
            Client::OpenCode => ".opencode",
        };
        PathBuf::from(base).join("skills/specnative-agent/SKILL.md")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

fn invalid<T>(message: impl Into<String>) -> Result<T, SetupError> {
    Err(SetupError::Invalid(message.into()))
}

const SERVERS: [&str; 2] = ["asn-agent", "specnative"];

fn command_of(name: &str) -> &'static str {
    if name == "asn-agent" { "asn-agent-mcp" } else { "asn-mcp" }
}

fn args() -> Value {
    json!(["--repo", "."])
}

fn parse_json(path: &Path, text: &str, default: Value) -> Result<Value, SetupError> {
    if text.trim().is_empty() {
        return Ok(default);
    }
    serde_json::from_str(text).map_err(|e| SetupError::Invalid(format!("{}: JSON inválido ({e})", path.display())))
}

fn object_entry<'a>(
    path: &Path,
    parent: &'a mut Map<String, Value>,
    key: &str,
) -> Result<&'a mut Map<String, Value>, SetupError> {
    let entry = parent.entry(key).or_insert_with(|| json!({}));
    entry.as_object_mut().ok_or_else(|| SetupError::Invalid(format!("{}: {key} debe ser un objeto", path.display())))
}

fn pretty(value: &Value) -> Result<String, SetupError> {
    serde_json::to_string_pretty(value).map(|text| text + "\n").map_err(|e| SetupError::Invalid(e.to_string()))
}

fn conflict<T>(path: &Path, name: &str) -> Result<T, SetupError> {
    invalid(format!("{}: el servidor {name} ya existe con otra configuración", path.display()))
}

fn merge_claude(path: &Path, text: &str) -> Result<String, SetupError> {
    let mut data = parse_json(path, text, json!({}))?;
    let root = data
        .as_object_mut()
        .ok_or_else(|| SetupError::Invalid(format!("{}: se esperaba un objeto", path.display())))?;
    let servers = object_entry(path, root, "mcpServers")?;
    for name in SERVERS {
        let expected = json!({"command": command_of(name), "args": args()});
        match servers.get(name) {
            Some(actual) => {
                let same = actual.as_object().is_some_and(|o| {
                    o.get("command") == expected.get("command") && o.get("args") == expected.get("args")
                });
                if !same {
                    return conflict(path, name);
                }
            }
            None => {
                servers.insert(name.to_owned(), expected);
            }
        }
    }
    pretty(&data)
}

fn merge_opencode(path: &Path, text: &str) -> Result<String, SetupError> {
    let mut data = parse_json(path, text, json!({"$schema": "https://opencode.ai/config.json"}))?;
    let root = data
        .as_object_mut()
        .ok_or_else(|| SetupError::Invalid(format!("{}: se esperaba un objeto", path.display())))?;
    let mcp = object_entry(path, root, "mcp")?;
    let servers = object_entry(path, mcp, "servers")?;
    for name in SERVERS {
        let expected = json!({"type": "local", "command": [command_of(name), "--repo", "."], "cwd": "."});
        match servers.get(name) {
            Some(actual) => {
                let same = actual.as_object().is_some_and(|o| {
                    o.get("type") == expected.get("type")
                        && o.get("command") == expected.get("command")
                        && o.get("cwd").unwrap_or(&json!(".")) == &json!(".")
                });
                if !same {
                    return conflict(path, name);
                }
            }
            None => {
                servers.insert(name.to_owned(), expected);
            }
        }
    }
    pretty(&data)
}

fn codex_block(name: &str) -> String {
    format!(
        "[mcp_servers.{name}]\ncommand = \"{}\"\nargs = [\"--repo\", \".\"]\ncwd = \".\"\nstartup_timeout_sec = 30\n\
tool_timeout_sec = 120\ndefault_tools_approval_mode = \"writes\"\n",
        command_of(name)
    )
}

fn merge_codex(path: &Path, text: &str) -> Result<String, SetupError> {
    let parsed: toml::Table = if text.trim().is_empty() {
        toml::Table::new()
    } else {
        text.parse().map_err(|e| SetupError::Invalid(format!("{}: TOML inválido ({e})", path.display())))?
    };
    let configured = match parsed.get("mcp_servers") {
        None => None,
        Some(toml::Value::Table(table)) => Some(table),
        Some(_) => return invalid(format!("{}: mcp_servers debe ser una tabla", path.display())),
    };
    for name in SERVERS {
        let Some(actual) = configured.and_then(|c| c.get(name)) else { continue };
        let same = actual.as_table().is_some_and(|t| {
            t.get("command").and_then(toml::Value::as_str) == Some(command_of(name))
                && t.get("args")
                    .and_then(toml::Value::as_array)
                    .is_some_and(|a| a.len() == 2 && a[0].as_str() == Some("--repo") && a[1].as_str() == Some("."))
                && t.get("cwd").and_then(toml::Value::as_str).unwrap_or(".") == "."
        });
        if !same {
            return conflict(path, name);
        }
    }
    let mut result = text.trim_end().to_owned();
    if !text.trim().is_empty() {
        result.push_str("\n\n");
    }
    for name in SERVERS {
        if text.contains(&format!("[mcp_servers.{name}]")) {
            continue;
        }
        result.push_str(&codex_block(name));
        result.push('\n');
    }
    Ok(result)
}

fn existing(path: &Path) -> Result<String, SetupError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

fn plan(
    updates: &mut BTreeMap<PathBuf, Vec<u8>>,
    path: PathBuf,
    content: &str,
    replace_existing: bool,
) -> Result<(), SetupError> {
    let encoded = content.as_bytes();
    match fs::read(&path) {
        Ok(current) if current == encoded => {}
        Ok(_) if !replace_existing => {
            return invalid(format!("{}: existe y no coincide con la integración ASN", path.display()));
        }
        Ok(_) => {
            updates.insert(path, encoded.to_vec());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            updates.insert(path, encoded.to_vec());
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

/// Escribe todo o nada: primero archivos temporales, luego los reemplazos.
fn atomic_write(updates: &BTreeMap<PathBuf, Vec<u8>>) -> Result<(), SetupError> {
    let mut staged = Vec::new();
    for (path, content) in updates {
        let parent = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(content)?;
        staged.push((file, path));
    }
    for (file, path) in staged {
        file.persist(path).map_err(|e| SetupError::Io(e.error))?;
    }
    Ok(())
}

/// Instala la integración y devuelve los archivos creados o actualizados, ordenados.
pub fn setup_project(repo: &Path, clients: &BTreeSet<Client>) -> Result<Vec<PathBuf>, SetupError> {
    let repo =
        repo.canonicalize().map_err(|_| SetupError::Invalid(format!("El proyecto no existe: {}", repo.display())))?;
    if !repo.is_dir() {
        return invalid(format!("El proyecto no existe: {}", repo.display()));
    }
    if clients.is_empty() {
        return invalid("Clientes inválidos; usa: claude, codex, opencode");
    }
    let mut updates = BTreeMap::new();
    for client in clients {
        plan(&mut updates, repo.join(client.skill_path()), SKILL_TEXT, false)?;
    }
    if clients.contains(&Client::Codex) {
        let path = repo.join(".codex/config.toml");
        let merged = merge_codex(&path, &existing(&path)?)?;
        plan(&mut updates, path, &merged, true)?;
    }
    if clients.contains(&Client::Claude) {
        let path = repo.join(".mcp.json");
        let merged = merge_claude(&path, &existing(&path)?)?;
        plan(&mut updates, path, &merged, true)?;
    }
    if clients.contains(&Client::OpenCode) {
        let path = repo.join("opencode.json");
        let merged = merge_opencode(&path, &existing(&path)?)?;
        plan(&mut updates, path, &merged, true)?;
    }
    atomic_write(&updates)?;
    Ok(updates.into_keys().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> BTreeSet<Client> {
        Client::ALL.into_iter().collect()
    }

    fn relative(repo: &Path, changed: &[PathBuf]) -> Vec<String> {
        let root = repo.canonicalize().unwrap();
        changed.iter().map(|p| p.strip_prefix(&root).unwrap().display().to_string()).collect()
    }

    #[test]
    fn a_fresh_project_gets_every_client_integration() {
        let tmp = tempfile::tempdir().unwrap();
        let changed = setup_project(tmp.path(), &all()).unwrap();
        assert_eq!(
            relative(tmp.path(), &changed),
            [
                ".claude/skills/specnative-agent/SKILL.md",
                ".codex/config.toml",
                ".codex/skills/specnative-agent/SKILL.md",
                ".mcp.json",
                ".opencode/skills/specnative-agent/SKILL.md",
                "opencode.json",
            ]
        );
        let claude: Value = serde_json::from_str(&fs::read_to_string(tmp.path().join(".mcp.json")).unwrap()).unwrap();
        assert_eq!(claude["mcpServers"]["asn-agent"], json!({"command": "asn-agent-mcp", "args": ["--repo", "."]}));
        assert_eq!(claude["mcpServers"]["specnative"]["command"], "asn-mcp");
        let codex: toml::Table = fs::read_to_string(tmp.path().join(".codex/config.toml")).unwrap().parse().unwrap();
        assert_eq!(codex["mcp_servers"]["asn-agent"]["default_tools_approval_mode"].as_str(), Some("writes"));
        let opencode: Value =
            serde_json::from_str(&fs::read_to_string(tmp.path().join("opencode.json")).unwrap()).unwrap();
        assert_eq!(opencode["$schema"], "https://opencode.ai/config.json");
        assert_eq!(opencode["mcp"]["servers"]["asn-agent"]["command"], json!(["asn-agent-mcp", "--repo", "."]));
    }

    #[test]
    fn running_setup_twice_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        setup_project(tmp.path(), &all()).unwrap();
        assert!(setup_project(tmp.path(), &all()).unwrap().is_empty());
    }

    #[test]
    fn existing_settings_and_key_order_are_preserved() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".mcp.json"), r#"{"zeta": 1, "mcpServers": {"otro": {"command": "x"}}, "alfa": 2}"#)
            .unwrap();
        fs::create_dir_all(tmp.path().join(".codex")).unwrap();
        fs::write(tmp.path().join(".codex/config.toml"), "model = \"gpt\"\n").unwrap();
        setup_project(tmp.path(), &all()).unwrap();

        let text = fs::read_to_string(tmp.path().join(".mcp.json")).unwrap();
        assert!(
            text.find("zeta").unwrap() < text.find("mcpServers").unwrap()
                && text.find("mcpServers").unwrap() < text.find("alfa").unwrap()
        );
        assert!(text.contains("\"otro\""));
        let codex = fs::read_to_string(tmp.path().join(".codex/config.toml")).unwrap();
        assert!(codex.starts_with("model = \"gpt\"\n\n[mcp_servers.asn-agent]"), "{codex}");
    }

    #[test]
    fn a_conflicting_server_aborts_without_writing_anything() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".mcp.json"), r#"{"mcpServers": {"asn-agent": {"command": "otro", "args": []}}}"#)
            .unwrap();
        let error = setup_project(tmp.path(), &all()).unwrap_err().to_string();
        assert!(error.contains("el servidor asn-agent ya existe con otra configuración"), "{error}");
        assert!(!tmp.path().join(".claude").exists() && !tmp.path().join("opencode.json").exists());
    }

    #[test]
    fn a_modified_skill_is_not_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let skill = tmp.path().join(".claude/skills/specnative-agent/SKILL.md");
        fs::create_dir_all(skill.parent().unwrap()).unwrap();
        fs::write(&skill, "personalizada").unwrap();
        let error = setup_project(tmp.path(), &Client::ALL.into_iter().collect()).unwrap_err().to_string();
        assert!(error.contains("no coincide con la integración ASN"), "{error}");
        assert_eq!(fs::read_to_string(&skill).unwrap(), "personalizada");
    }

    #[test]
    fn invalid_input_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(setup_project(&tmp.path().join("no-existe"), &all()).unwrap_err().to_string().contains("no existe"));
        assert!(setup_project(tmp.path(), &BTreeSet::new()).is_err());
        fs::write(tmp.path().join(".mcp.json"), "{no es json").unwrap();
        assert!(
            setup_project(tmp.path(), &[Client::Claude].into_iter().collect())
                .unwrap_err()
                .to_string()
                .contains("JSON inválido")
        );
    }
}
