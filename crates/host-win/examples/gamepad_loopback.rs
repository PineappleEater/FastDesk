//! Synthetic Core gamepad transport loopback on Windows.
//! Run with cargo run -p fastdesk-host-win --example gamepad_loopback.

#[cfg(windows)]
#[path = "gamepad_loopback/run.rs"]
mod run;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(run::run())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("gamepad_loopback requires Windows");
    std::process::exit(1);
}
