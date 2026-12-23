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

## Adaptive bitrate and FEC comparison

The command above reproduces the baseline on commit 1225392 and the optimized policy on this branch. The simulator now passes the same per-sample NACK recovery count as the desktop controller. FEC adds parity when a direct path recovers several NACKed frames with little RTT inflation. It steps back down after the burst subsides. ABR cuts sooner when RTT rises above the path baseline, cuts more when severe frame loss confirms congestion, and uses bounded bitrate probes after a cut. The cooldown remains six samples.

| Metric | Baseline | Optimized |
| --- | ---: | ---: |
| Clean direct frames delivered during the middle phase | 1,920/1,920 | 1,920/1,920 |
| Clean direct P95, parity share, and average target | 3.1 ms, 14.8%, 49.17 Mbps | 3.1 ms, 14.8%, 49.17 Mbps |
| Direct burst frames delivered | 1,904/1,920 | 1,917/1,920 |
| Direct burst P95 | 41.4 ms | 16.4 ms |
| Direct burst frames with NACK recovery, parity share | 114, 20.5% | 11, 25.5% |
| Congested direct frames delivered, IDR requests | 822/1,920, 129 | 1,342/1,920, 66 |
| Congested direct P95 among delivered frames | 16.4 ms | 17.1 ms |
| Direct average target in the 12-second recovery after congestion | 19.77 Mbps | 14.25 Mbps |
| Relay P95 during impairment | 884.9 ms | 39.3 ms |
| Relay average target during recovery | 12.23 Mbps | 11.03 Mbps |

The optimized policy trades extra parity for lower burst latency, and combines the conservative 6 Mbps relay startup / gentle ramp-up policy (`#35`) with direct-path congestion backoff and NACK-driven burst FEC (`#31`). Its recovery probes temper the return to peak video quality after direct congestion. Both policies delivered all 1,440 direct frames in recovery. The relay model delivered all 1,920 frames during impairment with minimal queueing delay (`39.3 ms` P95 vs. `884.9 ms` baseline and `461.4 ms` prior to `#35`).

The persistent direct test holds the 16 Mbps bottleneck for all 28 seconds after warmup. The baseline delivered 1,646 of 3,360 with 200 IDR requests and a 16.2 ms P95 among delivered frames. The optimized policy delivered 2,426 with 108 IDR requests and a 20.0 ms P95. It held FEC at group 4 while probing. The baseline can be replayed on commit 1225392 by setting TROUBLE to 28 and FINISH to 48 in the model.

## Limits that follow the round trip

The receiver waits for a missing shard for one round trip, but never less than the limits above, and up to 300 ms of round trip counts. A keyframe is kept for up to 1.5 seconds while its shards still arrive. Phones, tablets and computers share this receiver and the bitrate controller.

The host measures how long the oldest frame has waited in the QUIC send queue. Above 120 ms it lowers the encoder bitrate to what the path carried in the last 400 ms, and raises it by a quarter each second once the queue is short. If the wait still doubles, it drops the queued frames and continues with a new keyframe. Without this, the 2 MiB queue sheds the oldest datagrams, a piece of every frame, and no picture completes while the connection looks healthy.

The mobile core and the host were also run against each other over a shaped loopback link, at 60 frames/s of constant motion with a 20 Mbps preset. Ranges cover three runs of 30 seconds.

| Link | Before | After |
| --- | --- | --- |
| Relay, 1.5 Mbps, 200 ms RTT, 0.5% loss | 3 fps, median delay 5.5–6.0 s | 57–59 fps, median delay 124–195 ms |
| Direct, 6 Mbps, 80 ms RTT, 1% loss | No picture | 59–60 fps, median delay 52–79 ms |

A further check sent the same stream from a computer behind a real cross-border route to the public relay and back. The route carried about 0.5 Mbps. In 20 seconds the old version showed almost no pictures, with gaps of up to 8.8 seconds. The new one ran at 52–60 fps with a median delay of 144–163 ms over the run. The first 10 seconds were slower, at 1–2 seconds. The lowest bitrate is 400 kbps on a relay and 600 kbps on a direct path.
