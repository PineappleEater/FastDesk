# Self-hosted relay usage

The default server keeps its in-memory estimates for rendezvous operations. To meter actual relay payload, configure a single server process with a private writable directory and a public URL that matches what clients use. Add these settings to [the example configuration](../../installers/server/fastdesk-server.toml.example) and replace the example invite with a long random token.

```toml
public_relay_url = "https://relay.example.org"
require_invite = true
invite_codes = ["replace-with-a-long-random-invite"]
monthly_quota_gb = 30
usage_ledger_path = "/var/lib/fastdesk/relay-usage.json"
```

Use a TLS reverse proxy for this HTTP listener. Preserve WebSocket upgrades, authorization and relay protocol headers. Keep the ledger and its sibling lock file on a local filesystem, outside the web root. A second writer, invalid ledger, missing parent directory or future month prevents startup. Removing the optional setting restores the stock iroh listener and its legacy estimates. The stored file remains available for a subsequent metered restart.

## Relay over UDP

The iroh relay runs over TCP. When a long line loses packets, TCP keeps everything behind a lost packet waiting, and pictures arrive late and in heaps. The server therefore also relays over UDP (`crates/udp-relay`). Each leg, between a device and the server, repairs its own losses with a few extra packets. Their number follows the measured loss. A line without losses carries none.

- Devices try UDP at the port number of the relay's public address and use the relay over TCP where that does not answer. Older clients and servers are not affected. `GET /health` shows the port as `udp_relay_port`.
- Open UDP `3340` in the firewall. Behind a TLS proxy, set `udp_relay_bind` to the public port, `0.0.0.0:443` for example, if the proxy does not use it for HTTP/3.
- A device signs a cookie with its iroh key and proves that it knows an invite code without sending it. Before that the server stores nothing and never answers with more bytes than it got.
- Invite codes, the bandwidth cap and the usage ledger apply as below. A packet is charged once to its sender, and repair packets are free.

## Reading the counters

- `GET /v1/quota` with `X-Invite-Code` returns `used_bytes` and `limit_bytes`. One GiB is 1,073,741,824 bytes. Zero disables the limit and keeps counting.
- A connection is bound to its authenticated invite until it closes. Multiple devices using one invite share a budget, up to `max_conns_per_invite` concurrent metered relay connections per invite (default 64; excess upgrades receive HTTP 429). Each iroh datagram payload entering the relay is charged once to the sender, including packets for an offline recipient. A receiver pays only for its own uploads. Direct application traffic, rendezvous estimates, WebSocket headers and relay ping messages are excluded. A client using a direct desktop stream can still send separate discovery datagrams over a relay.
- A quota check happens before the next inbound relay frame. An accepted frame can cross the limit, as can frames being processed concurrently. Exhaustion blocks new sessions and the next inbound frame. The invite verification endpoint reports its usage with HTTP 403. The bandwidth cap still applies on each connection. The opt-in transport cannot emit iroh's optional rate-limited notification.
- Usage resets at the change of UTC month. Counters on open connections keep their last offsets. The server checkpoints every two seconds and drains on Ctrl-C or Unix SIGTERM. A crash can lose increments since the last successful checkpoint. Checkpoint errors suspend admission and further incoming frames until a successful retry.
- The versioned JSON file stores BLAKE3 digests of invite codes and byte counts. Treat the file as sensitive, since short codes can be guessed. No payloads or device addresses are needed for accounting.

The meter is intended for a self-hosted usage budget. It measures relay payload and cannot reproduce a network provider's total bill. Run `cargo test -p fastdesk-relay-server` to exercise authenticated forwarding, restart, rollover, reconnect and exhaustion on loopback.
