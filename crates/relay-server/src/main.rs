use clap::Parser;
use fastdesk_relay_server::{start_fastdesk_server, RelayServerSettings};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "fastdesk-server", about = "FastDesk Blinded Rendezvous & iroh Relay")]
struct Args {
    #[arg(long, short, default_value = "/etc/fastdesk/server.toml")]
    config: PathBuf,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "fastdesk_relay_server=info,iroh_relay=warn".into()),
        )
        .init();

    let args = Args::parse();
    let settings = if args.config.exists() {
        let raw = fs::read_to_string(&args.config)?;
        toml::from_str::<RelayServerSettings>(&raw)?
    } else {
        tracing::warn!(
            "config {} not found, using defaults (relay 0.0.0.0:3340, rendezvous 0.0.0.0:3341)",
            args.config.display()
        );
        RelayServerSettings::default()
    };

    let srv = start_fastdesk_server(settings).await?;
    tracing::info!(
        "FastDesk server listening: relay={} rendezvous={} url={}",
        srv.relay_addr,
        srv.rendezvous_addr,
        srv.relay_url
    );

    tokio::signal::ctrl_c().await?;
    tracing::info!("Shutting down fastdesk-server");
    srv.shutdown().await;
    Ok(())
}
