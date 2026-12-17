//! Registro de fallas en JSONL privado (0600) con rotación y directorios de respaldo.
//!
//! Nunca escribe credenciales: el texto se sanea (tokens, `Bearer`, campos secretos, URLs).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use regex::Regex;
use serde_json::{Value, json};

use crate::env::Env;
use crate::mcp::discovery::Platform;

pub const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;
pub const BACKUP_COUNT: usize = 5;
const LOG_NAME: &str = "asn-failures.jsonl";

struct Patterns {
    bearer: Regex,
    token: Regex,
    secret_field: Regex,
    url: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| Patterns {
        // Los patrones son constantes: compilarlos no puede fallar.
        bearer: Regex::new(r"(?i)(\bBearer\s+)[A-Za-z0-9._~+/=-]+").unwrap_or_else(|e| unreachable!("{e}")),
        token: Regex::new(r"\b(?:gsk_|sk-proj-|sk-)[A-Za-z0-9_-]{8,}\b").unwrap_or_else(|e| unreachable!("{e}")),
        secret_field: Regex::new(
            r#"(?i)(["']?\b(?:api[_-]?key|access[_-]?token|token|secret)["']?\s*[=:]\s*["']?)[^\s,;&}"']+"#,
        )
        .unwrap_or_else(|e| unreachable!("{e}")),
        url: Regex::new(r#"https?://[^\s<>"']+"#).unwrap_or_else(|e| unreachable!("{e}")),
    })
}

/// URL sin credenciales, con los valores de la consulta ocultos y sin fragmento.
pub fn safe_url(value: &str) -> String {
    match crate::provider_check::parse_url(value) {
        Some(url) => crate::provider_check::display_url(&url),
        None => "[URL OCULTA]".to_owned(),
    }
}

pub fn sanitize_text(value: &str, api_key: Option<&str>) -> String {
    let p = patterns();
    let mut text = p.secret_field.replace_all(value, "${1}[OCULTO]").into_owned();
    text = p.bearer.replace_all(&text, "${1}[CREDENCIAL OCULTA]").into_owned();
    text = p.token.replace_all(&text, "[CREDENCIAL OCULTA]").into_owned();
    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        text = text.replace(key, "[CREDENCIAL OCULTA]");
    }
    p.url
        .replace_all(&text, |caps: &regex::Captures<'_>| safe_url(caps[0].trim_end_matches(['.', ',', ';', ':', ')'])))
        .into_owned()
}

/// Directorios candidatos, en orden: del sistema, del usuario y temporal.
pub fn log_directory_candidates(platform: Platform, env: &Env) -> Vec<PathBuf> {
    let user = match platform {
        Platform::MacOs => env.home().join("Library").join("Logs").join("asn"),
        _ => {
            let state = env
                .get("XDG_STATE_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| env.home().join(".local").join("state"));
            state.join("asn").join("logs")
        }
    };
    let mut candidates = vec![PathBuf::from("/var/log/asn"), user, PathBuf::from("/tmp/asn")];
    candidates.dedup();
    candidates
}

/// Lo que se registra de una falla.
#[derive(Debug, Clone, Default)]
pub struct Failure<'a> {
    pub operation: &'a str,
    pub message: String,
    pub error_type: &'a str,
    pub model: Option<&'a str>,
    pub endpoint: Option<&'a str>,
    pub api_key: Option<&'a str>,
    pub reasoning_effort: Option<&'a str>,
    pub attempts: usize,
    pub detail: Option<String>,
}

impl<'a> Failure<'a> {
    pub fn new(operation: &'a str, error: &(dyn std::error::Error + 'static)) -> Self {
        Self {
            operation,
            message: error.to_string(),
            error_type: "Error",
            attempts: 1,
            detail: None,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn model(mut self, model: &'a str) -> Self {
        self.model = Some(model).filter(|m| !m.is_empty());
        self
    }
    #[must_use]
    pub fn endpoint(mut self, endpoint: Option<&'a str>) -> Self {
        self.endpoint = endpoint;
        self
    }
    #[must_use]
    pub fn api_key(mut self, api_key: Option<&'a str>) -> Self {
        self.api_key = api_key;
        self
    }
    #[must_use]
    pub fn reasoning_effort(mut self, effort: Option<&'a str>) -> Self {
        self.reasoning_effort = effort;
        self
    }
    #[must_use]
    pub fn attempts(mut self, attempts: usize) -> Self {
        self.attempts = attempts.max(1);
        self
    }
    #[must_use]
    pub fn error_type(mut self, error_type: &'a str) -> Self {
        self.error_type = error_type;
        self
    }
}

pub struct FailureLog {
    directories: Vec<PathBuf>,
    max_bytes: u64,
    backup_count: usize,
    state: Mutex<usize>,
}

impl FailureLog {
    pub fn new(directories: Vec<PathBuf>) -> Self {
        Self { directories, max_bytes: MAX_LOG_BYTES, backup_count: BACKUP_COUNT, state: Mutex::new(0) }
    }

    pub fn for_process(env: &Env) -> Self {
        Self::new(log_directory_candidates(Platform::current(), env))
    }

    #[must_use]
    pub fn with_limits(mut self, max_bytes: u64, backup_count: usize) -> Self {
        self.max_bytes = max_bytes;
        self.backup_count = backup_count;
        self
    }

    /// Dónde se escribió el último registro, si alguno se pudo escribir.
    pub fn path(&self) -> Option<PathBuf> {
        let index = *self.state.lock().unwrap_or_else(PoisonError::into_inner);
        self.directories.get(index).map(|d| d.join(LOG_NAME)).filter(|p| p.exists())
    }

    pub fn record(&self, failure: &Failure<'_>) {
        let event = json!({
            "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false),
            "level": "ERROR",
            "operation": failure.operation,
            "model": failure.model,
            "endpoint": failure.endpoint.map(safe_url),
            "error_type": failure.error_type,
            "message": sanitize_text(&failure.message.chars().take(2000).collect::<String>(), failure.api_key),
            "reasoning_effort": failure.reasoning_effort,
            "attempts": failure.attempts.max(1),
            "traceback": failure.detail.as_deref().map(|d| sanitize_text(d, failure.api_key)),
        });
        let mut line = event.to_string();
        line.push('\n');
        let mut index = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while *index < self.directories.len() {
            if self.append(&self.directories[*index], &line).is_ok() {
                return;
            }
            *index += 1;
        }
        eprintln!(
            "ASN: no se pudo guardar el log de fallas en ninguna ubicación; revise los permisos de /var/log/asn, \
los logs del usuario y /tmp/asn."
        );
    }

    fn append(&self, directory: &Path, line: &str) -> std::io::Result<()> {
        create_private_dir(directory)?;
        let path = directory.join(LOG_NAME);
        let current = fs::metadata(&path).map_or(0, |m| m.len());
        if current > 0 && current + line.len() as u64 > self.max_bytes {
            self.rotate(&path)?;
        }
        let mut file = open_private(&path)?;
        file.write_all(line.as_bytes())
    }

    fn rotate(&self, path: &Path) -> std::io::Result<()> {
        let backup = |n: usize| PathBuf::from(format!("{}.{n}", path.display()));
        if self.backup_count == 0 {
            return fs::remove_file(path);
        }
        let _ = fs::remove_file(backup(self.backup_count));
        for n in (1..self.backup_count).rev() {
            if backup(n).exists() {
                fs::rename(backup(n), backup(n + 1))?;
            }
        }
        fs::rename(path, backup(1))
    }
}

#[cfg(unix)]
fn create_private_dir(directory: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new().recursive(true).mode(0o700).create(directory)?;
    fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn create_private_dir(directory: &Path) -> std::io::Result<()> {
    fs::create_dir_all(directory)
}

#[cfg(unix)]
fn open_private(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(not(unix))]
fn open_private(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// Lee los registros de un log como JSON (para pruebas y diagnóstico).
pub fn read_events(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .map(|text| text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_removed_from_free_text() {
        let text = "fallo Authorization: Bearer abc.def-123 con api_key=sk-proj-ABCDEFGH12345 y gsk_abcdefgh1234 \
en https://u:p@x.example/v1?key=SECRET#f. Fin";
        let clean = sanitize_text(text, Some("clave-literal"));
        for leaked in ["abc.def-123", "ABCDEFGH12345", "gsk_abcdefgh1234", "SECRET", "u:p@"] {
            assert!(!clean.contains(leaked), "{leaked} se filtró en: {clean}");
        }
        assert!(clean.contains("[OCULTO]") || clean.contains("[CREDENCIAL OCULTA]"));
        assert_eq!(sanitize_text("usa clave-literal aquí", Some("clave-literal")), "usa [CREDENCIAL OCULTA] aquí");
    }

    #[test]
    fn candidate_directories_follow_the_platform_convention() {
        let env = Env::with_home("/home/u");
        assert_eq!(
            log_directory_candidates(Platform::Linux, &env),
            [PathBuf::from("/var/log/asn"), "/home/u/.local/state/asn/logs".into(), "/tmp/asn".into()]
        );
        let xdg = Env::with_home("/home/u").set("XDG_STATE_HOME", "/state");
        assert_eq!(log_directory_candidates(Platform::Linux, &xdg)[1], PathBuf::from("/state/asn/logs"));
        let relative = Env::with_home("/home/u").set("XDG_STATE_HOME", "relativo");
        assert_eq!(
            log_directory_candidates(Platform::Linux, &relative)[1],
            PathBuf::from("/home/u/.local/state/asn/logs")
        );
        assert_eq!(log_directory_candidates(Platform::MacOs, &env)[1], PathBuf::from("/home/u/Library/Logs/asn"));
    }

    fn failure<'a>(message: &str) -> Failure<'a> {
        Failure {
            operation: "demo",
            message: message.to_owned(),
            error_type: "Error",
            attempts: 1,
            ..Failure::default()
        }
    }

    #[test]
    fn a_record_is_private_sanitized_json() {
        let tmp = tempfile::tempdir().unwrap();
        let log = FailureLog::new(vec![tmp.path().join("logs")]);
        let mut f = failure("falló con Bearer tok123456 en https://x.example/v1?k=SECRET");
        f.endpoint = Some("https://user:pw@x.example/v1?key=SECRET");
        f.model = Some("gpt-x");
        f.attempts = 0;
        log.record(&f);

        let path = log.path().unwrap();
        let events = read_events(&path);
        assert_eq!(events.len(), 1);
        let text = events[0].to_string();
        assert!(!text.contains("tok123456") && !text.contains("SECRET") && !text.contains("pw@"), "{text}");
        assert_eq!(events[0]["operation"], "demo");
        assert_eq!(events[0]["attempts"], 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn an_unwritable_directory_falls_back_to_the_next_one() {
        let tmp = tempfile::tempdir().unwrap();
        let blocker = tmp.path().join("archivo");
        fs::write(&blocker, "no es un directorio").unwrap();
        let log = FailureLog::new(vec![blocker.join("logs"), tmp.path().join("respaldo")]);
        log.record(&failure("uno"));
        log.record(&failure("dos"));
        assert_eq!(log.path().unwrap(), tmp.path().join("respaldo").join(LOG_NAME));
        assert_eq!(read_events(&log.path().unwrap()).len(), 2);
    }

    #[test]
    fn the_log_rotates_and_keeps_a_bounded_number_of_backups() {
        let tmp = tempfile::tempdir().unwrap();
        let log = FailureLog::new(vec![tmp.path().to_path_buf()]).with_limits(600, 2);
        for n in 0..12 {
            log.record(&failure(&format!("falla número {n} {}", "x".repeat(150))));
        }
        let names: Vec<_> = {
            let mut v: Vec<_> = fs::read_dir(tmp.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        assert_eq!(names, ["asn-failures.jsonl", "asn-failures.jsonl.1", "asn-failures.jsonl.2"]);
        let newest = read_events(&tmp.path().join(LOG_NAME));
        assert!(newest.last().unwrap()["message"].as_str().unwrap().contains("número 11"));
        assert!(fs::metadata(tmp.path().join(LOG_NAME)).unwrap().len() <= 600);
    }
}
