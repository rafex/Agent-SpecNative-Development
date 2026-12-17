//! Tipos y reglas puras del agente. Sin E/S.

pub mod intent;
pub mod proposal;
pub mod templates;

pub use intent::{TemplateCommand, parse_template_command};
pub use proposal::{COMPLETE, ChangeMode, CompositionError, Document, Proposal};
pub use templates::spec_template_names;
