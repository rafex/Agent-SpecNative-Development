//! `asn history …` y `asn index …`: la memoria SQLite y el índice del proyecto. Mismas salidas que
//! el piloto (`cli.py`).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::cli::{Cli, Context, HistoryAction, IndexAction, SearchMode};
use crate::config::load_config;
use crate::controller::Terminal;
use crate::database::{database_path, restrict};
use crate::embeddings::{Embedder, HttpEmbedder};
use crate::history_setup;
use crate::history_store::HistoryStore;
use crate::mcp::discovery::McpRuntime;
use crate::mcp::{ProcessConnector, SpecNativeMcp, resolve_project_repo};
use crate::project_index::{self, Stored};
use crate::project_search;
use crate::project_search::{Hit, IndexNotReady};
use crate::project_vectors::{self, Strategy};
use crate::secrets::resolve_credentials;
use crate::vectors::profile_fingerprint;

fn project_repo(cli: &Cli, ctx: &Context) -> PathBuf {
    cli.repo.as_deref().map_or_else(
        || resolve_project_repo(&ctx.cwd),
        |path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf()),
    )
}

fn text(record: &Map<String, Value>, key: &str) -> String {
    match record.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn truthy_number(value: Option<&Value>) -> bool {
    value.and_then(Value::as_f64).is_some_and(|n| n != 0.0)
}

pub fn run_history<T: Terminal>(cli: &Cli, action: &HistoryAction, ctx: &Context, term: &mut T) -> i32 {
    let repo = project_repo(cli, ctx);
    let store = match HistoryStore::open(&database_path(&repo, "memory")) {
        Ok(store) => store,
        Err(error) => {
            term.say(&format!("No se pudo abrir el historial: {error}"));
            return 2;
        }
    };
    let outcome = match action {
        HistoryAction::List => list(&store, term),
        HistoryAction::Export { output } => export(&store, output.as_deref(), term),
        HistoryAction::Clear { yes } => clear(&store, *yes, term),
    };
    match outcome {
        Ok(code) => code,
        Err(error) => {
            term.say(&format!("Error en el historial: {error}"));
            2
        }
    }
}

fn list<T: Terminal>(store: &HistoryStore, term: &mut T) -> Result<i32, crate::history_store::HistoryError> {
    let records = store.list_records(100)?;
    term.say(&format!("Llamadas al modelo: {}; turnos guardados: {}", records.calls.len(), records.turns.len()));
    for call in &records.calls {
        let status = if truthy_number(call.get("success")) {
            "ok".to_string()
        } else {
            let kind = text(call, "error_type");
            if kind.is_empty() { "error".to_string() } else { kind }
        };
        let request_type =
            Some(text(call, "request_type")).filter(|kind| !kind.is_empty()).unwrap_or_else(|| "chat".into());
        let cached = if truthy_number(call.get("cached_tokens")) {
            format!("  caché={} tokens", text(call, "cached_tokens"))
        } else {
            String::new()
        };
        let model = Some(text(call, "model")).filter(|model| !model.is_empty()).unwrap_or_else(|| "?".into());
        let elapsed = call.get("elapsed_ms").and_then(Value::as_f64).unwrap_or_default();
        term.say(&format!("{}  [{request_type}]  {model}  {elapsed:.0} ms  {status}{cached}", text(call, "timestamp")));
    }
    for turn in &records.turns {
        let prompt: String = text(turn, "user_message").replace('\n', " ").chars().take(100).collect();
        term.say(&format!("{}  {}  {prompt}", text(turn, "timestamp"), text(turn, "initiative")));
    }
    if let Some(error) = store.vector_error() {
        term.say(&format!("Memoria vectorial: {error}"));
    }
    Ok(0)
}

fn write_private(path: &Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(content.as_bytes())?;
    restrict(path, 0o600);
    Ok(())
}

fn export<T: Terminal>(
    store: &HistoryStore,
    output: Option<&Path>,
    term: &mut T,
) -> Result<i32, crate::history_store::HistoryError> {
    let content = store.export_jsonl()?;
    match output {
        Some(path) => match write_private(path, &content) {
            Ok(()) => term.say(&format!("Historial exportado a {}", path.display())),
            Err(error) => {
                term.say(&format!("No se pudo exportar el historial a {}: {error}", path.display()));
                return Ok(2);
            }
        },
        None if content.is_empty() => {}
        None => term.say(content.trim_end_matches('\n')),
    }
    Ok(0)
}

fn clear<T: Terminal>(
    store: &HistoryStore,
    yes: bool,
    term: &mut T,
) -> Result<i32, crate::history_store::HistoryError> {
    if !yes {
        let answer = term.read_line("¿Borrar llamadas, turnos y vectores locales? [s/N] ").unwrap_or_default();
        if !matches!(answer.trim().to_lowercase().as_str(), "s" | "si" | "sí" | "y" | "yes") {
            term.say("Borrado cancelado.");
            return Ok(0);
        }
    }
    store.clear()?;
    term.say("Historial local borrado.");
    Ok(0)
}

fn relative(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo).unwrap_or(path).display().to_string()
}

/// El embedder del perfil probado y el prefijo de consultas, con la configuración del proyecto.
fn index_embedder(cli: &Cli, ctx: &Context, repo: &Path) -> Result<(HttpEmbedder, Option<String>), String> {
    let config = load_config(repo, &crate::cli::load_options(cli), &ctx.env).map_err(|e| e.to_string())?;
    let embedder = history_setup::tested_embedder(&ctx.env, &config, || {
        resolve_credentials(&config, &ctx.env, ctx.runner.as_ref()).ok()
    })?;
    Ok((embedder, config.embedding_query_prefix.clone()))
}

/// Vectoriza el índice recién construido si hay un perfil de embeddings; un fallo sólo avisa.
fn vectorize_index<T: Terminal>(cli: &Cli, ctx: &Context, repo: &Path, term: &mut T) {
    let configured = load_config(repo, &crate::cli::load_options(cli), &ctx.env)
        .is_ok_and(|config| config.embedding_model.as_deref().is_some_and(|model| !model.is_empty()));
    if !configured {
        return;
    }
    let outcome = index_embedder(cli, ctx, repo)
        .and_then(|(embedder, _)| project_vectors::vectorize(repo, &embedder).map_err(|e| e.to_string()));
    match outcome {
        Ok(report) => term.say(&format!(
            "  Vectores: {} (dimensión {}; peticiones al endpoint: {}, de la caché: {})",
            report.vectors, report.dimension, report.requests, report.cached
        )),
        Err(error) => term.say(&format!("  Aviso: sin búsqueda por significado: {error}.")),
    }
}

/// Busca en el índice según el modo; para buscar por significado vectoriza la consulta.
///
/// Sin modo explícito usa la búsqueda híbrida si hay un perfil probado con vectores en el
/// índice y, si no, por palabras; si el endpoint falla a mitad, esa consulta va por palabras.
/// `notice` explica por qué no se buscó por significado.
struct Searcher {
    mode: SearchMode,
    automatic: bool,
    meaning: Option<(HttpEmbedder, Option<String>)>,
    notice: std::cell::RefCell<Option<String>>,
}

impl Searcher {
    fn new(cli: &Cli, ctx: &Context, repo: &Path, mode: Option<SearchMode>) -> Result<Self, String> {
        let words = |notice: Option<String>| Self {
            mode: SearchMode::Words,
            automatic: true,
            meaning: None,
            notice: std::cell::RefCell::new(notice),
        };
        let Some(mode) = mode else {
            let configured = load_config(repo, &crate::cli::load_options(cli), &ctx.env)
                .is_ok_and(|config| config.embedding_model.as_deref().is_some_and(|model| !model.is_empty()));
            if !configured {
                return Ok(words(None));
            }
            return Ok(match index_embedder(cli, ctx, repo) {
                Err(error) => words(Some(error)),
                Ok((embedder, prefix)) => {
                    if project_vectors::has_vectors(repo, &profile_fingerprint(embedder.model(), embedder.base_url())) {
                        Self {
                            mode: SearchMode::Hybrid,
                            automatic: true,
                            meaning: Some((embedder, prefix)),
                            notice: std::cell::RefCell::new(None),
                        }
                    } else {
                        words(Some("el índice no tiene vectores de este perfil: ejecuta `asn index build`".into()))
                    }
                }
            });
        };
        let meaning = match mode {
            SearchMode::Words => None,
            SearchMode::Hybrid | SearchMode::Meaning | SearchMode::MeaningFlat => Some(index_embedder(cli, ctx, repo)?),
        };
        Ok(Self { mode, automatic: false, meaning, notice: std::cell::RefCell::new(None) })
    }

    fn search(&self, repo: &Path, query: &str, limit: usize) -> Result<Vec<Hit>, IndexNotReady> {
        let Some((embedder, prefix)) = &self.meaning else { return project_search::search(repo, query, limit) };
        let text = format!("{}{query}", prefix.as_deref().unwrap_or_default());
        let vector = match embedder.embed(&text) {
            Ok(vector) => vector,
            Err(error) if self.automatic => {
                *self.notice.borrow_mut() = Some(format!("no se pudo vectorizar la consulta ({})", error.kind()));
                return project_search::search(repo, query, limit);
            }
            Err(error) => return Err(IndexNotReady(format!("no se pudo vectorizar la consulta ({})", error.kind()))),
        };
        let fingerprint = profile_fingerprint(embedder.model(), embedder.base_url());
        match self.mode {
            SearchMode::Hybrid => project_vectors::search_hybrid(repo, query, &vector, &fingerprint, limit),
            SearchMode::MeaningFlat => {
                project_vectors::search_vectors(repo, &vector, &fingerprint, Strategy::Flat, limit)
            }
            SearchMode::Meaning | SearchMode::Words => {
                project_vectors::search_vectors(repo, &vector, &fingerprint, Strategy::Hierarchical, limit)
            }
        }
    }

    /// Aviso de por qué se buscó por palabras en lugar de por significado, si lo hubo.
    fn say_notice<T: Terminal>(&self, term: &mut T) {
        if let Some(notice) = self.notice.borrow().as_deref() {
            term.say(&format!("Aviso: búsqueda por palabras; sin búsqueda por significado: {notice}."));
        }
    }
}

pub async fn run_index<T: Terminal>(cli: &Cli, action: &IndexAction, ctx: &Context, term: &mut T) -> i32 {
    let repo = project_repo(cli, ctx);
    let searcher = |mode: Option<SearchMode>, term: &mut T| match Searcher::new(cli, ctx, &repo, mode) {
        Ok(searcher) => Some(searcher),
        Err(error) => {
            term.say(&format!("No se puede buscar por significado: {error}."));
            None
        }
    };
    match action {
        IndexAction::Search { query, limit, mode } => {
            let Some(searcher) = searcher(*mode, term) else { return 2 };
            let found = searcher.search(&repo, query, (*limit).max(1));
            searcher.say_notice(term);
            match found {
                Err(error) => {
                    term.say(&format!("No se puede buscar: {error}."));
                    1
                }
                Ok(hits) if hits.is_empty() => {
                    term.say("Sin resultados.");
                    0
                }
                Ok(hits) => {
                    for (number, hit) in hits.iter().enumerate() {
                        term.say(&format!("{}. {}  ›  {}\n   {}", number + 1, hit.path, hit.heading, hit.snippet));
                    }
                    0
                }
            }
        }
        IndexAction::Eval { queries, mode } => {
            let set = match std::fs::read_to_string(queries)
                .map_err(|e| e.to_string())
                .and_then(|text| serde_json::from_str::<crate::search_eval::EvalSet>(&text).map_err(|e| e.to_string()))
            {
                Ok(set) => set,
                Err(error) => {
                    term.say(&format!("No se pudo leer el conjunto de evaluación {}: {error}", queries.display()));
                    return 2;
                }
            };
            let Some(searcher) = searcher(*mode, term) else { return 2 };
            let evaluated = crate::search_eval::evaluate(&set, |query, limit| searcher.search(&repo, query, limit));
            searcher.say_notice(term);
            match evaluated {
                Ok(report) => {
                    term.say(&format!(
                        "Búsqueda {} en {}",
                        searcher.mode.label(),
                        relative(&repo, &project_index::index_path(&repo))
                    ));
                    term.say(&report.render());
                    0
                }
                Err(error) => {
                    term.say(&format!("No se puede evaluar: {error}."));
                    1
                }
            }
        }
        IndexAction::Status => {
            let target = relative(&repo, &project_index::index_path(&repo));
            let stored = project_index::stored(&repo);
            // Sin índice legible no hay nada que comparar: no hace falta arrancar el MCP.
            let current = if matches!(stored, Stored::Built { .. }) {
                match snapshot(cli, ctx, &repo, term).await {
                    Ok(snapshot) => Some(snapshot),
                    Err(code) => return code,
                }
            } else {
                None
            };
            let (up_to_date, reason) = project_index::is_current(&stored, current.as_ref());
            term.say(&format!("Índice del proyecto {target}: {reason}"));
            i32::from(!up_to_date)
        }
        IndexAction::Build => {
            let captured = match snapshot(cli, ctx, &repo, term).await {
                Ok(snapshot) => snapshot,
                Err(code) => return code,
            };
            let report = match project_index::build(&repo, &captured) {
                Ok(report) => report,
                Err(error) => {
                    term.say(&format!("No se pudo construir el índice: {error}"));
                    return 2;
                }
            };
            term.say(&format!("Índice del proyecto reconstruido en {}", relative(&repo, &report.path)));
            term.say(&format!(
                "  {}",
                report.counts.iter().map(|(name, count)| format!("{name}: {count}")).collect::<Vec<_>>().join(", ")
            ));
            if report.dangling_dependencies > 0 {
                term.say(&format!(
                    "  Aviso: {} dependencia(s) apuntan a tareas que no existen.",
                    report.dangling_dependencies
                ));
            }
            for warning in &report.warnings {
                term.say(&format!("  Aviso: {warning}"));
            }
            vectorize_index(cli, ctx, &repo, term);
            0
        }
    }
}

/// Pide el export al MCP y lee los documentos que declara. El error es el código de salida.
async fn snapshot<T: Terminal>(
    cli: &Cli,
    ctx: &Context,
    repo: &Path,
    term: &mut T,
) -> Result<project_index::Snapshot, i32> {
    let explicit = match (&cli.mcp_python, &cli.mcp_script) {
        (Some(python), Some(script)) => Some(McpRuntime { python: python.clone(), script: script.clone() }),
        _ => None,
    };
    let mcp = match SpecNativeMcp::connect(
        ProcessConnector::new(repo.to_path_buf(), explicit).with_provider(crate::cli::provider_config(&ctx.env)),
    )
    .await
    {
        Ok(mcp) => mcp,
        Err(error) => {
            term.say(&format!("No se pudo conectar con el MCP de SpecNative: {error}"));
            return Err(2);
        }
    };
    let fetched = project_index::fetch_source(&mcp).await;
    mcp.close().await;
    let result = fetched.and_then(|(data, warnings)| project_index::snapshot(repo, data, warnings));
    result.map_err(|error| {
        term.say(&format!("No se pudo leer el export del MCP: {error}"));
        2
    })
}
