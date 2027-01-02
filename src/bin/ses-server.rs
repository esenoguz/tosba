#[cfg(not(target_os = "linux"))]
fn main() {
    println!("SES sunucusu Linux üzerinde çalışır.");
}
#[cfg(target_os = "linux")]
#[path = "../game.rs"]
mod game;
#[cfg(target_os = "linux")]
#[path = "../relay.rs"]
mod relay;
#[cfg(target_os = "linux")]
#[path = "../server.rs"]
mod server;
#[cfg(target_os = "linux")]
#[path = "../wire.rs"]
mod wire;

#[cfg(target_os = "linux")]
#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    server::run().await
}
