//! Agente con Rig. Sólo prepara propuestas; nunca escribe archivos.

pub mod prompts;
pub mod propose;
pub mod specnative;

pub use prompts::{Memory, SYSTEM_INSTRUCTIONS, build_task, safe_prompt_for_real_login_imitation, system_prompt};
pub use propose::{DocumentReader, ProposalCollector, ProposeChangeTool};
pub use specnative::{AgentError, SpecNativeAgent, ToolActivity, TurnResult};
