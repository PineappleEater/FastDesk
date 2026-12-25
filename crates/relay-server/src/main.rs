use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use clap::Parser;
use fastdesk_relay_server::{start_fastdesk_server, RelayServerSettings};
use serde_json::json;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;

const EXAMPLE_SERVER_TOML: &str = r#"# FastDesk Zero-Knowledge Rendezvous & iroh Relay Configuration
# Server operator CANNOT decrypt workspace hostnames, LAN/P2P IPs, screenshots, video, or clipboard.

relay_bind = "0.0.0.0:3340"
rendezvous_bind = "0.0.0.0:3341"
# Public URL reachable by clients (replace with your VPS public IP or HTTPS domain)
public_relay_url = "http://203.0.113.10:3340"
region_label = "my-vps"
# The relay also works over UDP, which does not stall when a long line loses packets.
# Devices try the port number of public_relay_url, so open that one for UDP as well.
# udp_relay_bind = "0.0.0.0:3340"   # default: like relay_bind. "" turns it off.

# Set require_invite = true to require an access token for relay & discovery
require_invite = true
invite_codes = ["FD-CHANGE-ME-TOKEN"]

# Per-client relay bandwidth cap in Mbps (0 = uncapped; direct P2P is always uncapped)
relay_client_max_mbps = 25

# Monthly relay quota per invite code in GiB (0 = unlimited). By default only
# the existing, in-memory rendezvous estimate is tracked.
monthly_quota_gb = 50
# Opt in to real relay ingress metering with a private, writable directory
# and nonempty, high-entropy invite_codes. See crates/relay-server/README.md.
# usage_ledger_path = "/var/lib/fastdesk/relay-usage.json"
# Optional v2 device-group directory. Membership and encrypted profiles survive
# restarts. This API remains disabled when this path is omitted.
# device_group_ledger_path = "/var/lib/fastdesk/device-groups.json"
# Max concurrent metered relay connections per invite code (default: 64)
# max_conns_per_invite = 64
max_peers_per_room = 32
max_rooms = 4096
"#;

#[derive(Debug, Parser)]
#[command(
    name = "fastdesk-server",
    about = "FastDesk Blinded Rendezvous & iroh Relay"
)]
struct Args {
    #[arg(long, short, default_value = "/etc/fastdesk/server.toml")]
    config: PathBuf,

    /// Print a ready-to-edit example /etc/fastdesk/server.toml configuration and exit
    #[arg(long)]
    print_example_config: bool,

    /// Print the fastdesk://relay?data=... client import URI for the loaded config and exit
    #[arg(long)]
    print_uri: bool,

    /// Override the access token embedded into --print-uri (defaults to the first configured invite_code)
    #[arg(long)]
    token: Option<String>,
}

fn derive_rendezvous_url(public_relay_url: &str, rendezvous_port: u16) -> String {
    let trimmed = public_relay_url.trim().trim_end_matches('/');
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return trimmed.to_string();
    };
    let (authority, _path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    // Reverse-proxied HTTPS domains without an explicit port (e.g. https://relay.example.com)
    // serve both relay and rendezvous on the same origin.
    if authority.starts_with('[') {
        if let Some(end_bracket) = authority.find(']') {
            let after = &authority[end_bracket + 1..];
            if after.starts_with(':') {
                let host = &authority[..=end_bracket];
                return format!("{scheme}://{host}:{rendezvous_port}");
            }
        }
        return format!("{scheme}://{authority}");
    }
    if let Some((host, _port)) = authority.rsplit_once(':') {
        format!("{scheme}://{host}:{rendezvous_port}")
    } else {
        format!("{scheme}://{authority}")
    }
}

fn configured_rendezvous_port(settings: &RelayServerSettings, bound_port: Option<u16>) -> u16 {
    if let Some(p) = bound_port {
        return p;
    }
    settings
        .rendezvous_bind
        .parse::<SocketAddr>()
        .map(|a| a.port())
        .or_else(|_| {
            settings
                .rendezvous_bind
                .rsplit_once(':')
                .and_then(|(_, p)| p.parse::<u16>().ok())
                .ok_or(())
        })
        .unwrap_or(3341)
}

fn build_relay_import_uri(
    settings: &RelayServerSettings,
    bound_rendezvous_port: Option<u16>,
    token_override: Option<&str>,
) -> Option<String> {
    let relay_url = settings
        .public_relay_url
        .as_deref()
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())?;
    let rv_port = configured_rendezvous_port(settings, bound_rendezvous_port);
    let rendezvous_url = derive_rendezvous_url(relay_url, rv_port);
    let access_token = token_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            settings
                .invite_codes
                .iter()
                .map(|s| s.trim())
                .find(|s| !s.is_empty())
        })
        .unwrap_or("");
    let payload = json!({
        "v": 1,
        "relay_url": relay_url,
        "rendezvous_url": rendezvous_url,
        "access_token": access_token,
        "region_label": settings.region_label.trim(),
    });
    let raw = serde_json::to_vec(&payload).ok()?;
    Some(format!(
        "fastdesk://relay?data={}",
        URL_SAFE_NO_PAD.encode(raw)
    ))
}

fn load_settings(
    config_path: &PathBuf,
) -> Result<(RelayServerSettings, bool), Box<dyn std::error::Error>> {
    if config_path.exists() {
        let raw = fs::read_to_string(config_path)?;
        Ok((toml::from_str::<RelayServerSettings>(&raw)?, true))
    } else {
        Ok((RelayServerSettings::default(), false))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    if args.print_example_config {
        print!("{EXAMPLE_SERVER_TOML}");
        return Ok(());
    }

    if args.print_uri {
        let (settings, loaded) = load_settings(&args.config)?;
        if !loaded {
            eprintln!(
                "Warning: config {} not found; set public_relay_url to generate an import URI.",
                args.config.display()
            );
        }
        match build_relay_import_uri(&settings, None, args.token.as_deref()) {
            Some(uri) => {
                println!("{uri}");
                return Ok(());
            }
            None => {
                return Err(
                    "public_relay_url is not configured; set it in server.toml (see --print-example-config)"
                        .into(),
                );
            }
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                "fastdesk_server=info,fastdesk_relay_server=info,iroh_relay=warn".into()
            }),
        )
        .init();

    let (settings, loaded) = load_settings(&args.config)?;
    if !loaded {
        tracing::warn!(
            "config {} not found, using defaults (relay {}, rendezvous {}). Run --print-example-config to generate a template.",
            args.config.display(),
            settings.relay_bind,
            settings.rendezvous_bind
        );
    }

    let srv = start_fastdesk_server(settings.clone()).await?;
    tracing::info!(
        "FastDesk server listening: relay={} rendezvous={} url={}",
        srv.relay_addr,
        srv.rendezvous_addr,
        srv.relay_url
    );
    match build_relay_import_uri(
        &settings,
        Some(srv.rendezvous_addr.port()),
        args.token.as_deref(),
    ) {
        Some(uri) => {
            tracing::info!("Client import URI (Workspace -> Self-Hosted Relay): {uri}");
        }
        None => {
            tracing::info!(
                "Set public_relay_url in {} (or run --print-example-config) to print a ready-to-import fastdesk://relay URI.",
                args.config.display()
            );
        }
    }

    #[cfg(unix)]
    {
        // Service managers normally send SIGTERM. Drain the relay and save
        // the last sample exactly as for an interactive Ctrl-C shutdown.
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    tracing::info!("Shutting down fastdesk-server");
    srv.try_shutdown().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_parses_cleanly() {
        let cfg = toml::from_str::<RelayServerSettings>(EXAMPLE_SERVER_TOML)
            .expect("EXAMPLE_SERVER_TOML must deserialize cleanly");
        assert_eq!(cfg.relay_bind, "0.0.0.0:3340");
        assert_eq!(cfg.rendezvous_bind, "0.0.0.0:3341");
        assert_eq!(
            cfg.public_relay_url.as_deref(),
            Some("http://203.0.113.10:3340")
        );
        assert!(cfg.require_invite);
        assert_eq!(cfg.invite_codes, vec!["FD-CHANGE-ME-TOKEN"]);

        let repo_example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../installers/server/fastdesk-server.toml.example");
        let file_contents =
            fs::read_to_string(&repo_example).expect("read installers example config");
        assert_eq!(
            file_contents, EXAMPLE_SERVER_TOML,
            "installers/server/fastdesk-server.toml.example must stay consistent with --print-example-config"
        );
        toml::from_str::<RelayServerSettings>(&file_contents)
            .expect("installers example config must deserialize cleanly");
    }

    #[test]
    fn import_uri_derives_ip_port_and_https_domain_rendezvous_urls() {
        let ip_cfg = RelayServerSettings {
            public_relay_url: Some("http://203.0.113.10:3340/".into()),
            rendezvous_bind: "0.0.0.0:4341".into(),
            region_label: "sg".into(),
            invite_codes: vec![" FD-ABC ".into()],
            ..Default::default()
        };
        let uri = build_relay_import_uri(&ip_cfg, None, None).expect("ip uri");
        let b64 = uri.strip_prefix("fastdesk://relay?data=").expect("prefix");
        let val: serde_json::Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(b64).unwrap()).unwrap();
        assert_eq!(val["v"], 1);
        assert_eq!(val["relay_url"], "http://203.0.113.10:3340");
        assert_eq!(val["rendezvous_url"], "http://203.0.113.10:4341");
        assert_eq!(val["access_token"], "FD-ABC");
        assert_eq!(val["region_label"], "sg");

        let domain_cfg = RelayServerSettings {
            public_relay_url: Some("https://relay.example.com".into()),
            region_label: "hk".into(),
            ..Default::default()
        };
        let uri2 =
            build_relay_import_uri(&domain_cfg, Some(3341), Some("TOK-2")).expect("domain uri");
        let b64_2 = uri2.strip_prefix("fastdesk://relay?data=").expect("prefix");
        let val2: serde_json::Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(b64_2).unwrap()).unwrap();
        assert_eq!(val2["relay_url"], "https://relay.example.com");
        assert_eq!(val2["rendezvous_url"], "https://relay.example.com");
        assert_eq!(val2["access_token"], "TOK-2");
    }

    #[test]
    fn import_uri_is_none_without_public_relay_url() {
        let cfg = RelayServerSettings::default();
        assert!(build_relay_import_uri(&cfg, Some(3341), None).is_none());
    }
}
