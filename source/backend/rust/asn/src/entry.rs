//! Puntos de entrada de los ejecutables `asn` y `specnative-agent`: sólo difieren en el preflight.

use std::sync::Arc;

use clap::Parser;

use crate::cli::{Cli, Context, run};
use crate::controller::StdTerminal;
use crate::env::Env;
use crate::failure_log::FailureLog;
use crate::process::SystemRunner;
use crate::secret_setup::TerminalPrompter;

/// Ejecuta la CLI con los argumentos del proceso y termina con su código de salida.
///
/// `asn` valida siempre el repositorio antes de iniciar el modelo; `specnative-agent`, el nombre
/// anterior del piloto, sólo lo hace con `--preflight`.
pub async fn run_process(optional_preflight: bool) -> ! {
    let mut cli = Cli::parse();
    cli.optional_preflight = optional_preflight;
    let env = Env::from_process();
    let ctx = Context {
        failures: Arc::new(FailureLog::for_process(&env)),
        env,
        runner: Arc::new(SystemRunner),
        cwd: std::env::current_dir().unwrap_or_else(|_| ".".into()),
        history: None,
    };
    let mut terminal = StdTerminal::default();
    let code = run(cli, &ctx, &mut terminal, &mut TerminalPrompter).await;
    std::process::exit(code);
}
