//! Puerto de la memoria de conversaciones. La implementación SQLite llega en TASK-AGENTE-SPECNATIV-0034;
//! mientras tanto, [`NullHistory`] no recuerda ni guarda nada.

use crate::agent::Memory;
use crate::history_store::CallRecord;

pub trait History: Send + Sync {
    /// Recuerdos relevantes para el mensaje, de conversaciones anteriores.
    fn recall(&self, message: &str, initiative: &str) -> Vec<Memory>;

    /// Guarda un turno completado.
    fn record_turn(&self, user_message: &str, assistant_text: &str, initiative: &str, session_id: &str);

    /// Anota una llamada al modelo de chat; por defecto no se guarda nada.
    fn record_call(&self, _call: &CallRecord) {}

    /// Motivo por el que la búsqueda vectorial está degradada, si lo está.
    fn vector_error(&self) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NullHistory;

impl History for NullHistory {
    fn recall(&self, _message: &str, _initiative: &str) -> Vec<Memory> {
        Vec::new()
    }

    fn record_turn(&self, _user_message: &str, _assistant_text: &str, _initiative: &str, _session_id: &str) {}
}
