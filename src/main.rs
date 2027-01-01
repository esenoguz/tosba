#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod client;
mod device;
mod live;
mod model;
mod peer;
mod screen;
mod settings;
mod ui;
mod wire;
fn main() -> anyhow::Result<()> {
    client::run()
}
