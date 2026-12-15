# Reproducible weak-network profiles

Run the four simulated video paths and the fixed FEC comparison from the repository root.

    cargo test -p fastdesk-core-proto --lib weak_network -- --nocapture

The benchmark runs without sockets, traffic shaping, or a relay service. It uses a fixed seed and a virtual clock. ABR sees a sample every second, taken from the actual reassembler's frame-loss counters and the model's round-trip propagation plus forward queue delay. The modeled encoder produces 120 frames/s with the payload length implied by ABR's target, one keyframe per second, and additional keyframes on modeled frame-recovery requests. The decoder queue is unsampled.

| Scenario | Base RTT | Jitter per forward delivery | Capacity in impaired phase | Loss during impaired phase |
| --- | ---: | ---: | ---: | --- |
| Direct clean | 2 ms | 0 ms | 200 Mbps | None |
| Direct burst | 24 ms | ±2 ms | 200 Mbps | 0.2% independent per datagram and a 13-datagram burst every 15th frame |
| Direct congested | 24 ms | ±2 ms | 16 Mbps | 0.1% independent per datagram and drop-tail at a 32 ms link queue |
| Relay | 60 ms | ±4 ms | 13 Mbps | 0.4% per frame incurs a modeled one-RTT retransmission |

Each run has 8 seconds of warmup, 16 seconds of impairment, and 12 seconds of recovery. Baseline capacity is 200 Mbps for direct and 24 Mbps for relay. The direct runs use the production packetizer, datagram parser, XOR FEC, reassembler and its NACK timing. The relay run uses the production GOP framing and reassembler. Its ordered link models retransmission delay and head-of-line blocking without adding video FEC. The fixed FEC comparison overrides only the actual packetizer group sizes during the direct burst profile.

## Baseline

These are the impaired phase results with the initial ABR policy. Counts attributed to capture time use 1,920 inputs for each row. P95 is measured from capture to ordered reassembly among frames that arrive. Parity is the fraction of modeled sent media bytes, including dropped datagrams and NACK retransmissions. The target is the average of ABR's requested video bitrate per second.

| Scenario | Frames delivered | P95 | Avg. target | FEC parity | IDR requests |
| --- | ---: | ---: | ---: | ---: | ---: |
| Direct clean | 1,920 | 3.1 ms | 49.17 Mbps | 14.8% | 0 |
| Direct burst | 1,904 | 41.4 ms | 49.17 Mbps | 20.5% | 0 |
| Direct congested | 822 | 16.4 ms | 13.79 Mbps | 7.6% | 129 |
| Relay | 1,920 | 884.9 ms | 11.82 Mbps | 0% | 0 |

In the direct burst profile, fixed groups 3, 4, and 6 delivered 1,918, 1,904, and 1,904 frames respectively. Their P95s were 16.3, 41.4, and 42.6 ms, with parity shares of 25.7%, 20.5%, and 14.3%.

Use the profiles to compare policies under a known set of impairments. Separate live QUIC tests are required to validate actual route selection and migration, UDP or relay congestion control, device queues, and encoder or decoder latency. The synthetic encoder has no intra-frame size spikes. The link model omits QUIC flow-control and stream-write deadlines, underlying IP and QUIC byte overhead, and loss or extra jitter on the reverse control path.
