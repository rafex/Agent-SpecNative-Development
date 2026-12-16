use std::sync::Arc;

use asn::cli::{Cli, Context, run};
use asn::controller::StdTerminal;
use asn::env::Env;
use asn::failure_log::FailureLog;
use asn::history::NullHistory;
use asn::process::SystemRunner;
use asn::secret_setup::TerminalPrompter;
use clap::Parser;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let env = Env::from_process();
    let ctx = Context {
        failures: Arc::new(FailureLog::for_process(&env)),
        env,
        runner: Arc::new(SystemRunner),
        cwd: std::env::current_dir().unwrap_or_else(|_| ".".into()),
        history: Arc::new(NullHistory),
    };
    let mut terminal = StdTerminal;
    let code = run(cli, &ctx, &mut terminal, &mut TerminalPrompter).await;
    std::process::exit(code);
}
