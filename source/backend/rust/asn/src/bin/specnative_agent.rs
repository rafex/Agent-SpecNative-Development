//! `specnative-agent`: el nombre anterior del piloto; arranca sin preflight salvo con `--preflight`.

#[tokio::main]
async fn main() {
    asn::entry::run_process(true).await;
}
