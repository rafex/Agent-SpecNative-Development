//! `asn-mcp`: lanza el servidor MCP del framework (el del proyecto o el global del usuario).

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::exit(asn::launcher::run(&args));
}
