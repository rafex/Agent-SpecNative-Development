//! Tercer escalón del descubrimiento: el MCP del último release, verificado y cacheado.
//!
//! Sólo se usa cuando no hay un MCP indicado, ni del proyecto, ni global. Descarga
//! `specnative_mcp.py` del último release de SpecNative comprobando el SHA-256 que publica
//! GitHub, lo guarda en la caché XDG con caducidad y, si la red falla, recurre a un `git clone`
//! superficial y, por último, a la última copia cacheada que siga íntegra.
//!
//! Variables: `SPECNATIVE_MCP_UPDATE` (`auto`, `never`, `force`), `SPECNATIVE_MCP_CACHE_TTL`
//! (segundos, 24 h por omisión) y `SPECNATIVE_MCP_CACHE_DIR`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rig_reqwest::reqwest;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::discovery::McpRuntime;
use crate::ports::McpError;

pub const RELEASE_API_URL: &str = "https://api.github.com/repos/rafex/SpecNative-Development/releases/latest";
pub const REPOSITORY_URL: &str = "https://github.com/rafex/SpecNative-Development.git";
pub const RELEASE_ASSET: &str = "specnative_mcp.py";
pub const DEFAULT_TTL: u64 = 24 * 60 * 60;
const USER_AGENT: &str = "asn-mcp-updater";
/// Un MCP real pesa decenas de KB; el tope evita llenar el disco con una respuesta anómala.
const MAX_ASSET_BYTES: usize = 8 * 1024 * 1024;

/// Cuándo se consulta la red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateMode {
    /// Usa la caché mientras no caduque.
    Auto,
    /// Nunca descarga: sólo la caché.
    Never,
    /// Descarga siempre, aunque la caché siga vigente.
    Force,
}

/// De dónde y cómo se obtiene el MCP remoto. `from_env` es la configuración real; las pruebas
/// apuntan las URL a un servidor local.
#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub cache_dir: PathBuf,
    pub mode: UpdateMode,
    pub ttl: Duration,
    pub release_api_url: String,
    pub repository_url: String,
    /// Programa `git` para el fallback; vacío lo desactiva.
    pub git: String,
}

/// Copia del MCP lista para usarse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSource {
    /// `release` o `repository`.
    pub kind: String,
    pub path: PathBuf,
    pub version: String,
    pub digest: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Metadata {
    source: String,
    version: String,
    digest: String,
    fetched_at: f64,
    expires_at: f64,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn sha256_hex(content: &[u8]) -> String {
    Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `SPECNATIVE_MCP_CACHE_DIR`, `$XDG_CACHE_HOME/asn/mcp` o `~/.cache/asn/mcp`.
pub fn cache_directory(var: impl Fn(&str) -> Option<String>) -> PathBuf {
    let present = |name: &str| var(name).filter(|value| !value.is_empty());
    if let Some(dir) = present("SPECNATIVE_MCP_CACHE_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(xdg) = present("XDG_CACHE_HOME") {
        return PathBuf::from(xdg).join("asn").join("mcp");
    }
    PathBuf::from(present("HOME").unwrap_or_else(|| ".".into())).join(".cache").join("asn").join("mcp")
}

impl ProviderConfig {
    /// Configuración leída de las variables de entorno, con avisos para valores inválidos.
    pub fn from_env(log: &dyn Fn(&str)) -> Self {
        Self::from_vars(|name| std::env::var(name).ok(), log)
    }

    pub fn from_vars(var: impl Fn(&str) -> Option<String>, log: &dyn Fn(&str)) -> Self {
        let mode = match var("SPECNATIVE_MCP_UPDATE").unwrap_or_else(|| "auto".into()).to_lowercase().as_str() {
            "auto" => UpdateMode::Auto,
            "never" => UpdateMode::Never,
            "force" => UpdateMode::Force,
            other => {
                log(&format!("valor SPECNATIVE_MCP_UPDATE inválido: {other}; se usará auto"));
                UpdateMode::Auto
            }
        };
        let ttl = match var("SPECNATIVE_MCP_CACHE_TTL") {
            None => DEFAULT_TTL,
            Some(value) => value.trim().parse::<i64>().map(|secs| secs.max(0).unsigned_abs()).unwrap_or_else(|_| {
                log(&format!("valor SPECNATIVE_MCP_CACHE_TTL inválido: {value}; se usará {DEFAULT_TTL}"));
                DEFAULT_TTL
            }),
        };
        Self {
            cache_dir: cache_directory(&var),
            mode,
            ttl: Duration::from_secs(ttl),
            release_api_url: RELEASE_API_URL.into(),
            repository_url: REPOSITORY_URL.into(),
            git: "git".into(),
        }
    }

    fn script_path(&self) -> PathBuf {
        self.cache_dir.join(RELEASE_ASSET)
    }

    fn metadata_path(&self) -> PathBuf {
        self.cache_dir.join("metadata.json")
    }

    fn read_metadata(&self) -> Option<Metadata> {
        serde_json::from_slice(&std::fs::read(self.metadata_path()).ok()?).ok()
    }
}

/// Un MCP no vacío y en texto; la integridad la garantiza el SHA-256.
fn plausible_script(content: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(content).map_err(|_| "el MCP descargado no es texto UTF-8".to_string())?;
    if !text.contains("FastMCP") {
        return Err("el archivo descargado no parece el servidor MCP de SpecNative".into());
    }
    Ok(())
}

/// La copia cacheada, sólo si su contenido coincide con el digest que se registró al guardarla.
pub fn cached_source(config: &ProviderConfig, log: &(dyn Fn(&str) + Sync)) -> Option<McpSource> {
    let metadata = config.read_metadata()?;
    let path = config.script_path();
    let content = std::fs::read(&path).ok()?;
    let actual = sha256_hex(&content);
    let expected = metadata.digest.trim_start_matches("sha256:");
    if expected.is_empty() || expected != actual || plausible_script(&content).is_err() {
        log("la copia MCP cacheada no supera la verificación de integridad");
        return None;
    }
    Some(McpSource { kind: metadata.source, path, version: metadata.version, digest: actual })
}

fn cache_is_fresh(config: &ProviderConfig) -> bool {
    config.read_metadata().is_some_and(|metadata| metadata.expires_at > now())
}

/// Escribe script y metadatos de forma atómica (archivo temporal + rename en el mismo directorio).
fn write_cache(config: &ProviderConfig, content: &[u8], source: &str, version: &str) -> Result<McpSource, String> {
    plausible_script(content)?;
    let digest = sha256_hex(content);
    let dir = &config.cache_dir;
    std::fs::create_dir_all(dir).map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    let persist = |bytes: &[u8], target: PathBuf| -> Result<(), String> {
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| format!("caché MCP: {e}"))?;
        file.write_all(bytes).map_err(|e| format!("caché MCP: {e}"))?;
        file.persist(&target).map_err(|e| format!("caché MCP: {}", e.error))?;
        Ok(())
    };
    persist(content, config.script_path())?;
    let fetched = now();
    let metadata = Metadata {
        source: source.into(),
        version: version.into(),
        digest: format!("sha256:{digest}"),
        fetched_at: fetched,
        expires_at: fetched + config.ttl.as_secs_f64(),
    };
    let mut json = serde_json::to_vec_pretty(&metadata).map_err(|e| format!("caché MCP: {e}"))?;
    json.push(b'\n');
    persist(&json, config.metadata_path())?;
    Ok(McpSource { kind: source.into(), path: config.script_path(), version: version.into(), digest })
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        // La descarga del asset redirige al almacenamiento de GitHub; no se envía ninguna credencial.
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| format!("no se pudo preparar el cliente HTTP: {e}"))
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

async fn download_release(config: &ProviderConfig) -> Result<McpSource, String> {
    let client = http()?;
    let response = client
        .get(&config.release_api_url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("no se pudo consultar el último release: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("la consulta del último release respondió {}", response.status()));
    }
    let release: Release = response.json().await.map_err(|e| format!("respuesta de releases inválida: {e}"))?;
    let tag = if release.tag_name.is_empty() { "latest".to_string() } else { release.tag_name };
    let asset = release
        .assets
        .into_iter()
        .find(|asset| asset.name == RELEASE_ASSET)
        .ok_or_else(|| format!("el release {tag} no contiene {RELEASE_ASSET}"))?;
    let declared = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase);
    let (Some(declared), false) = (declared, asset.browser_download_url.is_empty()) else {
        return Err("el asset MCP no tiene URL o digest SHA-256 verificable".into());
    };
    let response = client
        .get(&asset.browser_download_url)
        .send()
        .await
        .map_err(|e| format!("no se pudo descargar {RELEASE_ASSET}: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("la descarga de {RELEASE_ASSET} respondió {}", response.status()));
    }
    let content = response.bytes().await.map_err(|e| format!("descarga de {RELEASE_ASSET} incompleta: {e}"))?;
    if content.len() > MAX_ASSET_BYTES {
        return Err(format!("{RELEASE_ASSET} supera el tamaño máximo esperado"));
    }
    if sha256_hex(&content) != declared {
        return Err("el digest del asset MCP no coincide con el publicado por GitHub".into());
    }
    write_cache(config, &content, "release", &tag)
}

async fn git(config: &ProviderConfig, args: &[&std::ffi::OsStr], timeout: Duration) -> Result<String, String> {
    let output = tokio::time::timeout(
        timeout,
        tokio::process::Command::new(&config.git)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "git no respondió a tiempo".to_string())?
    .map_err(|e| format!("no se pudo ejecutar git: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git falló: {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

async fn clone_repository(config: &ProviderConfig) -> Result<McpSource, String> {
    if config.git.is_empty() {
        return Err("fallback Git desactivado".into());
    }
    let parent = config.cache_dir.parent().unwrap_or(&config.cache_dir);
    std::fs::create_dir_all(parent).map_err(|e| format!("no se pudo crear {}: {e}", parent.display()))?;
    let temporary = tempfile::Builder::new()
        .prefix("asn-mcp-repository-")
        .tempdir_in(parent)
        .map_err(|e| format!("no se pudo crear un directorio temporal: {e}"))?;
    let checkout = temporary.path().join("source");
    let os = |s: &'static str| std::ffi::OsStr::new(s);
    git(
        config,
        &[
            os("clone"),
            os("--depth"),
            os("1"),
            os("--branch"),
            os("main"),
            os("--"),
            config.repository_url.as_ref(),
            checkout.as_os_str(),
        ],
        Duration::from_secs(60),
    )
    .await?;
    let script = checkout.join("tools").join(RELEASE_ASSET);
    let content = std::fs::read(&script).map_err(|_| format!("el repositorio no contiene tools/{RELEASE_ASSET}"))?;
    let version = git(
        config,
        &[os("-C"), checkout.as_os_str(), os("rev-parse"), os("--short"), os("HEAD")],
        Duration::from_secs(10),
    )
    .await?;
    write_cache(config, &content, "repository", &version)
}

/// El MCP descargado o cacheado, o `None` (con los motivos registrados) si no hay ninguno usable.
pub async fn resolve_remote_mcp(config: &ProviderConfig, log: &(dyn Fn(&str) + Sync)) -> Option<McpSource> {
    let cached = cached_source(config, log);
    match config.mode {
        UpdateMode::Never => {
            if let Some(source) = &cached {
                log(&format!("usando MCP cacheado ({})", display_version(source)));
            }
            return cached;
        }
        UpdateMode::Auto if cached.is_some() && cache_is_fresh(config) => return cached,
        _ => {}
    }

    let mut failures = Vec::new();
    match download_release(config).await {
        Ok(source) => {
            log(&format!("MCP actualizado desde el release {}", source.version));
            return Some(source);
        }
        Err(error) => failures.push(format!("release: {error}")),
    }
    match clone_repository(config).await {
        Ok(source) => {
            log(&format!("MCP actualizado desde el repositorio ({})", source.version));
            return Some(source);
        }
        Err(error) => failures.push(format!("repositorio: {error}")),
    }
    if let Some(source) = cached {
        log(&format!("no se pudo actualizar el MCP; se usa la última copia cacheada ({})", display_version(&source)));
        return Some(source);
    }
    for failure in failures {
        log(&format!("no se pudo obtener el MCP: {failure}"));
    }
    None
}

fn display_version(source: &McpSource) -> &str {
    if source.version.is_empty() { "sin versión" } else { &source.version }
}

/// Python con que se lanza la copia descargada: el venv de la caché si existe, si no `python3`.
pub fn remote_python(config: &ProviderConfig) -> PathBuf {
    let venv = config.cache_dir.join(".venv").join("bin");
    [venv.join("python3"), venv.join("python")]
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("python3"))
}

/// Instrucciones cuando el Python elegido no tiene la librería `mcp`.
pub fn missing_library_message(python: &Path, cache_dir: &Path) -> String {
    let venv = cache_dir.join(".venv");
    format!(
        "se obtuvo el MCP de SpecNative, pero {} no tiene la librería `mcp`.\n\
         Prepara un entorno para él una sola vez:\n    python3 -m venv {venv}\n    {pip} install \"mcp>=1.0,<2.0\"\n\
         o instala el MCP global con `python3 install.py --global` del framework.",
        python.display(),
        venv = venv.display(),
        pip = venv.join("bin").join("pip").display(),
    )
}

async fn has_mcp_library(python: &Path) -> bool {
    tokio::process::Command::new(python)
        .args(["-c", "import mcp.server.fastmcp"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .is_ok_and(|status| status.success())
}

/// Tercer escalón completo: MCP remoto verificado más un Python capaz de ejecutarlo.
pub async fn remote_runtime(config: &ProviderConfig, log: &(dyn Fn(&str) + Sync)) -> Result<McpRuntime, McpError> {
    let Some(source) = resolve_remote_mcp(config, log).await else {
        return Err(McpError::NotFound(super::command::NO_MCP_MESSAGE.to_string()));
    };
    let python = remote_python(config);
    if !has_mcp_library(&python).await {
        return Err(McpError::NotFound(missing_library_message(&python, &config.cache_dir)));
    }
    Ok(McpRuntime { python, script: source.path })
}

/// Registro por stderr con el prefijo del lanzador, como el piloto.
pub fn stderr_log(message: &str) {
    eprintln!("asn-mcp: {message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |name| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    #[test]
    fn cache_directory_follows_the_override_then_xdg_then_home() {
        assert_eq!(cache_directory(vars(&[("SPECNATIVE_MCP_CACHE_DIR", "/c"), ("HOME", "/h")])), PathBuf::from("/c"));
        assert_eq!(cache_directory(vars(&[("XDG_CACHE_HOME", "/x"), ("HOME", "/h")])), PathBuf::from("/x/asn/mcp"));
        assert_eq!(cache_directory(vars(&[("HOME", "/h")])), PathBuf::from("/h/.cache/asn/mcp"));
    }

    #[test]
    fn invalid_settings_fall_back_to_the_defaults_and_say_so() {
        let messages = std::sync::Mutex::new(Vec::new());
        let log = |m: &str| messages.lock().unwrap().push(m.to_string());
        let config = ProviderConfig::from_vars(
            vars(&[("SPECNATIVE_MCP_UPDATE", "a veces"), ("SPECNATIVE_MCP_CACHE_TTL", "x")]),
            &log,
        );
        assert_eq!(config.mode, UpdateMode::Auto);
        assert_eq!(config.ttl, Duration::from_secs(DEFAULT_TTL));
        assert_eq!(messages.lock().unwrap().len(), 2);
        let config = ProviderConfig::from_vars(
            vars(&[("SPECNATIVE_MCP_UPDATE", "NEVER"), ("SPECNATIVE_MCP_CACHE_TTL", "-5")]),
            &log,
        );
        assert_eq!((config.mode, config.ttl), (UpdateMode::Never, Duration::ZERO));
    }

    #[test]
    fn a_tampered_cache_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let config =
            ProviderConfig::from_vars(vars(&[("SPECNATIVE_MCP_CACHE_DIR", tmp.path().to_str().unwrap())]), &|_| {});
        let source = write_cache(&config, b"mcp = FastMCP()\n", "release", "v1").unwrap();
        assert_eq!(cached_source(&config, &|_| {}), Some(source));
        std::fs::write(config.script_path(), b"mcp = FastMCP()\nimport os\n").unwrap();
        assert_eq!(cached_source(&config, &|_| {}), None);
    }

    #[test]
    fn content_that_is_not_the_server_is_refused() {
        assert!(plausible_script(b"<html>rate limited</html>").is_err());
        assert!(plausible_script(&[0xff, 0xfe]).is_err());
    }
}
