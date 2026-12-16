//! User-mode microphone prototype. Only --capture opens a real device.
#[cfg(windows)]
use fastdesk_host_win as _;
#[cfg(windows)]
#[path = "mic_loopback/run.rs"]
mod run;

#[cfg(windows)]
#[path = "mic_loopback/scheduler.rs"]
mod scheduler;
#[cfg(windows)]
use scheduler::prioritize_current_thread;
#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    prioritize_current_thread();
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .on_thread_start(prioritize_current_thread)
        .enable_all()
        .build()?
        .block_on(run::run())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("mic_loopback requires Windows");
    std::process::exit(1);
}
