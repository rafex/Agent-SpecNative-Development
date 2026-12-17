//! `asn-agent-mcp`: el agente ASN como servidor MCP por stdio.

use clap::Parser;

#[tokio::main]
async fn main() {
    let args = asn::agent_mcp_server::ServerArgs::parse();
    std::process::exit(asn::agent_mcp_server::run(args, asn::env::Env::from_process()).await);
}
