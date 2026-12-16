//! Entorno del proceso y rutas del usuario, inyectables para las pruebas.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Variables de entorno y directorio del usuario.
#[derive(Debug, Clone, Default)]
pub struct Env {
    vars: BTreeMap<String, String>,
    home: PathBuf,
}

impl Env {
    /// Entorno real del proceso.
    pub fn from_process() -> Self {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_default();
        Self {
            vars: std::env::vars().collect(),
            home,
        }
    }

    /// Entorno vacío con un `home` dado (pruebas).
    pub fn with_home(home: impl Into<PathBuf>) -> Self {
        Self {
            vars: BTreeMap::new(),
            home: home.into(),
        }
    }

    pub fn set(mut self, name: &str, value: &str) -> Self {
        self.vars.insert(name.to_string(), value.to_string());
        self
    }

    /// Valor de la variable aunque esté vacía.
    pub fn get_raw(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str)
    }

    /// Valor de la variable; una variable vacía cuenta como ausente.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.get_raw(name).filter(|value| !value.is_empty())
    }

    /// Variables como pares, para pasarlas a un proceso hijo.
    pub fn vars(&self) -> impl Iterator<Item = (&String, &String)> {
        self.vars.iter()
    }

    pub fn home(&self) -> &std::path::Path {
        &self.home
    }

    fn config_home(&self) -> PathBuf {
        self.get("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.home.join(".config"))
    }

    /// Credenciales globales cifradas con SOPS.
    pub fn global_sops_file(&self) -> PathBuf {
        self.config_home().join("asn").join("agent.secrets.yaml")
    }

    /// Configuración global del agente.
    pub fn global_agent_config_file(&self) -> PathBuf {
        self.config_home().join("asn").join("agent.toml")
    }

    /// Identidad age con la que ASN cifra y descifra.
    pub fn age_identity_file(&self) -> PathBuf {
        self.home.join(".age").join("asn-key.txt")
    }
}
