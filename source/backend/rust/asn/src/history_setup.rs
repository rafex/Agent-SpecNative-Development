//! Cómo se construye el historial de una sesión según la configuración: el de SQLite del proyecto,
//! con o sin búsqueda vectorial, o ninguno. Lo comparten la CLI y el servidor MCP del agente.

use std::sync::Arc;

use crate::config::Config;
use crate::database::database_path;
use crate::embeddings::HttpEmbedder;
use crate::env::Env;
use crate::history::{History, NullHistory};
use crate::history_store::HistoryStore;
use crate::secrets::ResolvedCredentials;

/// Credencial y URL del endpoint de embeddings: los propios si están configurados y, si no, los del chat.
///
/// `chat` es la credencial del chat ya resuelta, o `None` si todavía no se resolvió: sólo se pide
/// cuando hace falta, como en el piloto.
pub fn embedding_endpoint(
    env: &Env,
    config: &Config,
    chat: impl FnOnce() -> Option<ResolvedCredentials>,
) -> (Option<String>, Option<String>) {
    if config.embedding_no_api_key {
        // Sin credencial: sólo hace falta el proveedor de chat si tampoco hay URL de embeddings.
        let base = config.embedding_api_base.clone().or_else(|| {
            let resolved = if config.api_base.is_none() { chat() } else { None };
            resolved.map_or_else(|| config.api_base.clone(), |credentials| credentials.api_base)
        });
        return (Some(String::new()), base);
    }
    let override_var = config.embedding_api_key_env.as_deref().filter(|name| !name.is_empty());
    let mut key = override_var.and_then(|name| env.get(name)).map(str::to_owned);
    let needs_chat =
        (override_var.is_none() && key.is_none()) || (config.embedding_api_base.is_none() && config.api_base.is_none());
    let resolved = if needs_chat { chat() } else { None };
    if override_var.is_none() {
        key = resolved.as_ref().and_then(|credentials| credentials.api_key.clone());
    }
    let base = config.embedding_api_base.clone().or_else(|| {
        resolved.as_ref().map_or_else(|| config.api_base.clone(), |credentials| credentials.api_base.clone())
    });
    (key.filter(|key| !key.is_empty()), base)
}

/// El embedder del perfil configurado y probado con `asn --test-embeddings`, o por qué no lo hay.
///
/// Lo usa el índice del proyecto. Con el historial desactivado no hay dónde se anotó la prueba,
/// así que basta con que el perfil esté configurado.
pub fn tested_embedder(
    env: &Env,
    config: &Config,
    chat: impl FnOnce() -> Option<ResolvedCredentials>,
) -> Result<HttpEmbedder, String> {
    let Some(model) = config.embedding_model.as_deref().filter(|model| !model.is_empty()) else {
        return Err(
            "no hay perfil de embeddings: configura [agent].embedding_model o SPECNATIVE_AGENT_EMBEDDING_MODEL".into(),
        );
    };
    let (key, base) = embedding_endpoint(env, config, chat);
    let Some(key) = key else {
        return Err("falta la credencial del endpoint de embeddings".into());
    };
    if config.history {
        let tested = HistoryStore::open(&database_path(&config.repo, "memory"))
            .is_ok_and(|store| store.embedding_profile_was_tested(model, base.as_deref()));
        if !tested {
            return Err("el perfil de embeddings no está validado: ejecuta `asn --test-embeddings`".into());
        }
    }
    Ok(HttpEmbedder::new(key, model, base))
}

/// El historial de la sesión, y un aviso si no se pudo abrir.
///
/// La búsqueda vectorial sólo se activa con un perfil de embeddings configurado y validado con
/// `asn --test-embeddings`; en cualquier otro caso queda desactivada y se explica por qué.
/// `injected` (las pruebas) manda sobre todo lo demás.
pub fn history_for(
    env: &Env,
    config: &Config,
    credentials: &ResolvedCredentials,
    injected: Option<&Arc<dyn History>>,
) -> (Arc<dyn History>, Option<String>) {
    if let Some(history) = injected {
        return (history.clone(), None);
    }
    if !config.history {
        return (Arc::new(NullHistory), None);
    }
    let store = match HistoryStore::open(&database_path(&config.repo, "memory")) {
        Ok(store) => store,
        Err(error) => {
            let notice = format!("No se pudo abrir el historial ({error}); continúo sin memoria de conversaciones.");
            return (Arc::new(NullHistory), Some(notice));
        }
    };
    let Some(model) = config.embedding_model.as_deref().filter(|model| !model.is_empty()) else {
        store.disable_vectors(
            "Búsqueda vectorial desactivada; configura [agent].embedding_model o SPECNATIVE_AGENT_EMBEDDING_MODEL.",
        );
        return (Arc::new(store), None);
    };
    let (key, base) = embedding_endpoint(env, config, || Some(credentials.clone()));
    match key {
        None => store
            .disable_vectors("No se pudo configurar embeddings (SecretResolutionError); el historial sigue activo."),
        Some(key) if store.embedding_profile_was_tested(model, base.as_deref()) => {
            let embedder = HttpEmbedder::new(key, model, base).with_call_history(store.clone());
            store.configure_embeddings(Arc::new(embedder));
        }
        Some(_) => store.disable_vectors(
            "Perfil de embeddings sin validar; ejecuta `asn --test-embeddings` para habilitar la búsqueda vectorial.",
        ),
    }
    (Arc::new(store), None)
}
