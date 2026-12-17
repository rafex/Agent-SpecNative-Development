#[tokio::main]
async fn main() {
    asn::entry::run_process(false).await;
}
