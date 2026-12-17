#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tercer escalón del MCP (TASK-AGENTE-SPECNATIV-0037) contra un servidor HTTP local y un
//! repositorio Git local: nunca se contacta con GitHub.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use asn::mcp::provider::{self, McpSource, ProviderConfig, UpdateMode};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SCRIPT: &str = "from mcp.server.fastmcp import FastMCP\nmcp = FastMCP('specnative')\n";

fn sha256(content: &[u8]) -> String {
    Sha256::digest(content).iter().map(|b| format!("{b:02x}")).collect()
}

/// Servidor que responde por ruta (construidas con su propia URL base) y anota cada ruta pedida.
async fn server(routes: impl FnOnce(&str) -> HashMap<String, (u16, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes = routes(&base);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..n]);
            }
            let head = String::from_utf8_lossy(&buffer).into_owned();
            let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
            log.lock().unwrap().push(path.clone());
            let (status, body) = routes.get(&path).cloned().unwrap_or((404, b"{}".to_vec()));
            let mut reply =
                format!("HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len())
                    .into_bytes();
            reply.extend_from_slice(&body);
            let _ = socket.write_all(&reply).await;
            let _ = socket.shutdown().await;
        }
    });
    (base, seen)
}

/// Un release con el asset y el digest que se indiquen: devuelve la URL de la API y las rutas pedidas.
async fn release(script: &[u8], digest: &str) -> (String, Arc<Mutex<Vec<String>>>) {
    let script = script.to_vec();
    let digest = digest.to_string();
    let (base, seen) = server(move |base| {
        let json = serde_json::json!({
            "tag_name": "v9.9.9",
            "assets": [
                {"name": "otro.txt", "browser_download_url": format!("{base}/otro"), "digest": "sha256:00"},
                {"name": "specnative_mcp.py", "browser_download_url": format!("{base}/asset"), "digest": format!("sha256:{digest}")}
            ]
        });
        HashMap::from([
            ("/releases/latest".to_string(), (200, json.to_string().into_bytes())),
            ("/asset".to_string(), (200, script)),
        ])
    })
    .await;
    (format!("{base}/releases/latest"), seen)
}

fn config(cache: &Path, api: &str, mode: UpdateMode, ttl: u64) -> ProviderConfig {
    ProviderConfig {
        cache_dir: cache.to_path_buf(),
        mode,
        ttl: Duration::from_secs(ttl),
        release_api_url: api.to_string(),
        repository_url: String::new(),
        git: String::new(),
    }
}

/// URL a la que nadie escucha: la red "falla".
const DOWN: &str = "http://127.0.0.1:9/releases/latest";

fn quiet(_: &str) {}

fn requests(seen: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    seen.lock().unwrap().clone()
}

#[tokio::test]
async fn the_release_asset_is_verified_cached_and_reused_while_fresh() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let (api, seen) = release(SCRIPT.as_bytes(), &sha256(SCRIPT.as_bytes())).await;
    let config = config(&cache, &api, UpdateMode::Auto, 3600);

    let source = provider::resolve_remote_mcp(&config, &quiet).await.unwrap();
    assert_eq!(
        source,
        McpSource {
            kind: "release".into(),
            path: cache.join("specnative_mcp.py"),
            version: "v9.9.9".into(),
            digest: sha256(SCRIPT.as_bytes()),
        }
    );
    assert_eq!(std::fs::read_to_string(&source.path).unwrap(), SCRIPT);
    let metadata: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(cache.join("metadata.json")).unwrap()).unwrap();
    assert_eq!(metadata["source"], "release");
    assert_eq!(metadata["digest"], format!("sha256:{}", sha256(SCRIPT.as_bytes())));
    assert_eq!(requests(&seen), ["/releases/latest", "/asset"]);

    // Vigente: no se vuelve a pedir nada.
    assert_eq!(provider::resolve_remote_mcp(&config, &quiet).await, Some(source.clone()));
    assert_eq!(requests(&seen).len(), 2);

    // force descarga aunque la caché siga vigente.
    let forced = ProviderConfig { mode: UpdateMode::Force, ..config };
    assert_eq!(provider::resolve_remote_mcp(&forced, &quiet).await, Some(source));
    assert_eq!(requests(&seen).len(), 4);
}

#[tokio::test]
async fn a_digest_mismatch_writes_nothing_and_reports_why() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let (api, _) = release(SCRIPT.as_bytes(), &sha256(b"otro contenido")).await;
    let messages = Mutex::new(Vec::new());
    let log = |m: &str| messages.lock().unwrap().push(m.to_string());

    assert_eq!(provider::resolve_remote_mcp(&config(&cache, &api, UpdateMode::Auto, 3600), &log).await, None);
    assert!(!cache.join("specnative_mcp.py").exists(), "un asset no verificado no se guarda");
    let text = messages.lock().unwrap().join("\n");
    assert!(text.contains("digest del asset MCP no coincide"), "{text}");
}

#[tokio::test]
async fn an_expired_cache_is_used_when_the_network_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let (api, _) = release(SCRIPT.as_bytes(), &sha256(SCRIPT.as_bytes())).await;
    // TTL 0: la copia queda caducada en cuanto se escribe.
    let first = provider::resolve_remote_mcp(&config(&cache, &api, UpdateMode::Auto, 0), &quiet).await.unwrap();

    let messages = Mutex::new(Vec::new());
    let log = |m: &str| messages.lock().unwrap().push(m.to_string());
    let offline = config(&cache, DOWN, UpdateMode::Auto, 0);
    assert_eq!(provider::resolve_remote_mcp(&offline, &log).await, Some(first));
    assert!(messages.lock().unwrap().iter().any(|m| m.contains("última copia cacheada (v9.9.9)")));
}

#[tokio::test]
async fn never_uses_only_the_cache_and_never_touches_the_network() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let (api, seen) = release(SCRIPT.as_bytes(), &sha256(SCRIPT.as_bytes())).await;
    assert_eq!(provider::resolve_remote_mcp(&config(&cache, &api, UpdateMode::Never, 3600), &quiet).await, None);
    assert!(requests(&seen).is_empty());
}

#[tokio::test]
async fn without_a_release_a_shallow_clone_of_the_repository_is_used() {
    let tmp = tempfile::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    std::fs::create_dir_all(origin.join("tools")).unwrap();
    std::fs::write(origin.join("tools").join("specnative_mcp.py"), SCRIPT).unwrap();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(["-c", "user.name=asn", "-c", "user.email=asn@example.invalid", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&origin)
            .output()
            .unwrap();
        assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
        String::from_utf8_lossy(&status.stdout).trim().to_string()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "mcp"]);
    let head = git(&["rev-parse", "--short", "HEAD"]);

    let cache = tmp.path().join("cache");
    let config = ProviderConfig {
        repository_url: format!("file://{}", origin.display()),
        git: "git".into(),
        ..config(&cache, DOWN, UpdateMode::Auto, 3600)
    };
    let source = provider::resolve_remote_mcp(&config, &quiet).await.unwrap();
    assert_eq!((source.kind.as_str(), source.version.as_str()), ("repository", head.as_str()));
    assert_eq!(std::fs::read_to_string(source.path).unwrap(), SCRIPT);
    let leftovers: Vec<_> = std::fs::read_dir(tmp.path())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|name| name.starts_with("asn-mcp-repository-"))
        .collect();
    assert!(leftovers.is_empty(), "el clon temporal se borra: {leftovers:?}");
}

/// Un "python" que acepta `-c` (la comprobación de la librería) e imprime sus argumentos.
fn fake_python(path: &Path, has_mcp: bool) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let check = if has_mcp { "exit 0" } else { "exit 1" };
    std::fs::write(path, format!("#!/bin/sh\nif [ \"$1\" = \"-c\" ]; then {check}; fi\necho \"MCP $*\"\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn the_runtime_needs_a_python_with_the_mcp_library() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let (api, _) = release(SCRIPT.as_bytes(), &sha256(SCRIPT.as_bytes())).await;
    let config = config(&cache, &api, UpdateMode::Auto, 3600);
    let python = cache.join(".venv").join("bin").join("python3");

    fake_python(&python, false);
    let error = provider::remote_runtime(&config, &quiet).await.unwrap_err().to_string();
    assert!(error.contains("no tiene la librería `mcp`") && error.contains("python3 -m venv"), "{error}");

    fake_python(&python, true);
    let runtime = provider::remote_runtime(&config, &quiet).await.unwrap();
    assert_eq!((runtime.python, runtime.script), (python, cache.join("specnative_mcp.py")));
}

#[tokio::test]
async fn asn_mcp_launches_the_cached_release_when_there_is_no_other_server() {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let cache: PathBuf = home.path().join(".cache").join("asn").join("mcp");
    let (api, _) = release(SCRIPT.as_bytes(), &sha256(SCRIPT.as_bytes())).await;
    provider::resolve_remote_mcp(&config(&cache, &api, UpdateMode::Auto, 3600), &quiet).await.unwrap();
    fake_python(&cache.join(".venv").join("bin").join("python3"), true);

    let out = Command::new(env!("CARGO_BIN_EXE_asn-mcp"))
        .args(["--repo", repo.path().to_str().unwrap(), "--enable-write-tools"])
        .env("HOME", home.path())
        .env("XDG_DATA_HOME", home.path().join("data"))
        .env_remove("XDG_CACHE_HOME")
        .env_remove("SPECNATIVE_MCP_CACHE_DIR")
        .env("SPECNATIVE_MCP_UPDATE", "never")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let repo_path = repo.path().canonicalize().unwrap();
    assert_eq!(
        stdout.trim(),
        format!(
            "MCP {} --repo {} --enable-write-tools",
            cache.join("specnative_mcp.py").display(),
            repo_path.display()
        )
    );
}
