#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod client;
mod control;
mod device;
mod game;
mod live;
mod model;
mod peer;
mod screen;
mod settings;
mod ui;
mod update;
mod upgrade;
mod wire;
fn main() -> anyhow::Result<()> {
    std::hint::black_box(concat!(
        "TOSBA-WIN-VERSION=",
        env!("CARGO_PKG_VERSION"),
        "\0"
    ));
    let Some(_instance) = ui::instance::acquire()? else {
        return Ok(());
    };
    if crate::upgrade::startup() {
        return Ok(());
    }
    client::run()?;
    // Relaunch only after the old window has gone so the single-instance gate hands over cleanly.
    upgrade::finish()
}
