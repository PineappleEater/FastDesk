use super::*;
use crate::abr::{AdaptiveBitrateController, NetworkSample};
use std::collections::VecDeque;

const FPS: u64 = 120;
const SECOND: u64 = 1_000_000;
const WARMUP: u64 = 8;
const TROUBLE: u64 = 16;
const FINISH: u64 = 36;
const SEED: u64 = 0x6d6f_6465_6c2d_6c6b;

#[derive(Clone, Copy)]
struct Link {
    one_way_us: u64,
    jitter_us: u64,
    capacity_kbps: u64,
    loss_ppm: u64,
    // Every Nth frame loses a contiguous 13-packet run inside its packet train.
    burst_every_frames: u32,
}

const LAN: Link = Link {
    one_way_us: 1_000,
    jitter_us: 0,
    capacity_kbps: 200_000,
    loss_ppm: 0,
    burst_every_frames: 0,
};
const WAN: Link = Link {
    one_way_us: 12_000,
    jitter_us: 2_000,
    ..LAN
};
const RELAY: Link = Link {
    one_way_us: 30_000,
    jitter_us: 4_000,
    capacity_kbps: 24_000,
    ..LAN
};

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    relay: bool,
    normal: Link,
    recovery: Option<Link>,
    impaired: Link,
}

const SCENARIOS: [Scenario; 4] = [
    Scenario {
        name: "direct-clean",
        relay: false,
        normal: LAN,
        recovery: None,
        impaired: LAN,
    },
    Scenario {
        name: "direct-burst",
        relay: false,
        normal: WAN,
        recovery: None,
        impaired: Link {
            loss_ppm: 2_000,
            burst_every_frames: 15,
            ..WAN
        },
    },
    Scenario {
        name: "direct-congested",
        relay: false,
        normal: WAN,
        recovery: None,
        impaired: Link {
            capacity_kbps: 16_000,
            loss_ppm: 1_000,
            ..WAN
        },
    },
    Scenario {
        name: "relay",
        relay: true,
        normal: RELAY,
        recovery: None,
        impaired: Link {
            capacity_kbps: 13_000,
            loss_ppm: 4_000,
            ..RELAY
        },
    },
];

#[derive(Default)]
struct Phase {
    sent: u32,
    received: u32,
    fec_recovered: u32,
    nack_recovered: u64,
    loss_events: u32,
    idr_requests: u32,
    sent_bytes: u64,
    parity_bytes: u64,
    rtt_ms: Vec<u32>,
    target_kbps: Vec<u32>,
    fec_groups: Vec<u8>,
    latency_us: Vec<u64>,
}

fn phase(time_us: u64) -> usize {
    let second = time_us / SECOND;
    if second < WARMUP {
        0
    } else if second < WARMUP + TROUBLE {
        1
    } else {
        2
    }
}

fn scenario_link(scenario: Scenario, time_us: u64) -> Link {
    match phase(time_us) {
        1 => scenario.impaired,
        2 => scenario.recovery.unwrap_or(scenario.normal),
        _ => scenario.normal,
    }
}

// Give frames and packet slots stable draws even when a policy changes the number of shards.
fn draw(frame_id: u32, slot: usize, channel: u64) -> u64 {
    let mut value = SEED
        ^ (u64::from(frame_id) << 32)
        ^ (slot as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ channel.wrapping_mul(0xd134_2543_de82_ef95);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn jittered_delay(link: Link, frame_id: u32, slot: usize) -> u64 {
    link.one_way_us - link.jitter_us + draw(frame_id, slot, 0) % (link.jitter_us * 2 + 1)
}

fn payload(frame_id: u32, len: usize) -> Vec<u8> {
    (0..len)
        .map(|offset| {
            (offset as u32)
                .wrapping_mul(frame_id | 1)
                .wrapping_add(frame_id) as u8
        })
        .collect()
}

enum Delivery {
    Datagram(Bytes),
    StreamFrame(Bytes),
    Nack(VideoNackPacket),
}

struct Simulation {
    scenario: Scenario,
    reassembler: VideoReassembler,
    deliveries: BTreeMap<(u64, u64), Delivery>,
    sequence: u64,
    expected_lengths: Vec<usize>,
    cached_data: VecDeque<(u32, Vec<Bytes>)>,
    departure_us: u64,
    stream_arrival_us: u64,
    force_idr_at_us: Option<u64>,
    last_idr_request_us: Option<u64>,
    phases: [Phase; 3],
}

impl Simulation {
    fn schedule(&mut self, at_us: u64, delivery: Delivery) {
        self.deliveries.insert((at_us, self.sequence), delivery);
        self.sequence += 1;
    }

    fn transmit_datagram(
        &mut self,
        now_us: u64,
        frame_id: u32,
        slot: usize,
        packet: Bytes,
        retransmitted: bool,
    ) {
        let link = scenario_link(self.scenario, now_us);
        let stats = &mut self.phases[phase(now_us)];
        let start_us = self.departure_us.max(now_us);
        stats.sent_bytes += packet.len() as u64;
        if packet[1] == DGRAM_KIND_VIDEO_PARITY {
            stats.parity_bytes += packet.len() as u64;
        }
        // Drop-tail datagram queue. Frames are captured independently of service of this queue.
        if start_us - now_us >= 32_000 {
            stats.loss_events += 1;
            return;
        }
        self.departure_us = start_us + (packet.len() as u64 * 8_000).div_ceil(link.capacity_kbps);
        let burst = !retransmitted
            && link.burst_every_frames != 0
            && frame_id % link.burst_every_frames == 0
            && (3..16).contains(&slot);
        if burst
            || draw(frame_id, slot, if retransmitted { 2 } else { 1 }) % 1_000_000 < link.loss_ppm
        {
            stats.loss_events += 1;
            return;
        }
        let arrival_us = self.departure_us + jittered_delay(link, frame_id, slot);
        self.schedule(arrival_us, Delivery::Datagram(packet));
    }

    fn capture(&mut self, now_us: u64, id: u32, target_kbps: u32, fec: u8) {
        let forced_idr = self
            .force_idr_at_us
            .is_some_and(|deadline| now_us >= deadline);
        if forced_idr {
            self.force_idr_at_us = None;
        }
        let keyframe = forced_idr || (id - 1) % FPS as u32 == 0;
        let len = target_kbps as usize * 1_000 / 8 / FPS as usize;
        self.expected_lengths.push(len);
        self.phases[phase(now_us)].sent += 1;
        let meta = VideoFrameMeta {
            frame_id: id,
            codec: VideoCodec::Hevc,
            flags: if keyframe { VIDEO_FLAG_KEYFRAME } else { 0 },
            capture_ts_us: now_us as u32,
        };
        let body = payload(id, len);
        if self.scenario.relay {
            let link = scenario_link(self.scenario, now_us);
            let framed = encode_gop_stream_frame(meta, &body);
            let stats = &mut self.phases[phase(now_us)];
            stats.sent_bytes += framed.len() as u64;
            self.departure_us = self.departure_us.max(now_us)
                + (framed.len() as u64 * 8_000).div_ceil(link.capacity_kbps);
            // A seeded loss event adds one RTT before this reliable frame can be read.
            // Following frames cannot overtake it on the same stream.
            let retry_delay_us = if draw(id, 0, 1) % 1_000_000 < link.loss_ppm {
                stats.loss_events += 1;
                2 * link.one_way_us
            } else {
                0
            };
            self.stream_arrival_us = self
                .stream_arrival_us
                .max(self.departure_us + jittered_delay(link, id, 0) + retry_delay_us);
            self.schedule(self.stream_arrival_us, Delivery::StreamFrame(framed));
        } else {
            let shard_capacity = video_shard_capacity(1_200, fec).unwrap();
            let packets = packetize_video_frame(meta, &body, shard_capacity, fec);
            let data = packets
                .iter()
                .take_while(|packet| packet[1] == DGRAM_KIND_VIDEO_DATA);
            if self.cached_data.len() == 24 {
                self.cached_data.pop_front();
            }
            self.cached_data.push_back((id, data.cloned().collect()));
            for (slot, packet) in packets.into_iter().enumerate() {
                self.transmit_datagram(now_us, id, slot, packet, false);
            }
        }
    }

    fn handle_event(&mut self, now_us: u64, event: ReassembleEvent) {
        let link = scenario_link(self.scenario, now_us);
        for frame in event.frames {
            let capture_us = u64::from(frame.meta.capture_ts_us);
            let stats = &mut self.phases[phase(capture_us)];
            assert_eq!(
                frame.payload.as_ref(),
                payload(
                    frame.meta.frame_id,
                    self.expected_lengths[frame.meta.frame_id as usize - 1]
                )
            );
            stats.received += 1;
            stats.fec_recovered += u32::from(frame.recovered_via_fec);
            stats.latency_us.push(now_us - capture_us);
        }
        if event.request_idr
            && self
                .last_idr_request_us
                .is_none_or(|last| now_us - last >= 65_000)
        {
            self.phases[phase(now_us)].idr_requests += 1;
            self.last_idr_request_us = Some(now_us);
            self.force_idr_at_us = Some(now_us + link.one_way_us);
        }
        for nack in event.nacks {
            self.schedule(now_us + link.one_way_us, Delivery::Nack(nack));
        }
    }

    fn receive(&mut self, now_us: u64, delivery: Delivery) {
        let event = match delivery {
            Delivery::Datagram(packet) => {
                let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
                    parse_media_datagram(packet)
                else {
                    panic!("expected a video shard emitted by packetize_video_frame");
                };
                self.reassembler.push_shard(header, payload)
            }
            Delivery::StreamFrame(framed) => {
                let (meta, len) =
                    decode_gop_stream_header(framed[..16].try_into().unwrap()).unwrap();
                assert_eq!(framed.len(), 16 + len);
                self.reassembler.push_external_frame(VideoFrame {
                    meta,
                    payload: framed.slice(16..),
                    recovered_via_fec: false,
                })
            }
            Delivery::Nack(nack) => {
                if let Some((_, data)) =
                    self.cached_data.iter().find(|(id, _)| *id == nack.frame_id)
                {
                    let packets: Vec<_> = nack
                        .missing_shards
                        .into_iter()
                        .map(|index| (index as usize, data[index as usize].clone()))
                        .collect();
                    for (slot, packet) in packets {
                        self.transmit_datagram(now_us, nack.frame_id, slot, packet, true);
                    }
                }
                return;
            }
        };
        self.handle_event(now_us, event);
    }
}

fn run(scenario: Scenario, fixed_group: Option<u8>) -> [Phase; 3] {
    let mut sim = Simulation {
        scenario,
        reassembler: VideoReassembler::default(),
        deliveries: BTreeMap::new(),
        sequence: 0,
        expected_lengths: Vec::new(),
        cached_data: VecDeque::new(),
        departure_us: 0,
        stream_arrival_us: 0,
        force_idr_at_us: None,
        last_idr_request_us: None,
        phases: Default::default(),
    };
    let start = Instant::now();
    let mut abr = AdaptiveBitrateController::new(0, scenario.relay);
    // The simulated links carry 200 Mbps at most, parity included.
    abr.set_ceiling(50_000);
    let mut captures = 0;
    let mut next_poll_us = 0;
    let mut next_sample_us = SECOND;
    let mut queue_total_us = 0;
    let mut queue_samples = 0;
    let mut last_nack_recovered = 0;
    loop {
        let capture_us = if captures < FINISH * FPS {
            captures * SECOND / FPS
        } else {
            u64::MAX
        };
        let arrival_us = sim
            .deliveries
            .first_key_value()
            .map_or(u64::MAX, |(key, _)| key.0);
        let now_us = capture_us
            .min(arrival_us)
            .min(next_poll_us)
            .min(next_sample_us);
        if now_us >= (FINISH + 3) * SECOND {
            break;
        }
        sim.reassembler.test_time = Some(start + Duration::from_micros(now_us));
        if now_us == arrival_us {
            let (_, delivery) = sim.deliveries.pop_first().unwrap();
            sim.receive(now_us, delivery);
        } else if now_us == next_sample_us {
            let link = scenario_link(scenario, now_us - 1);
            // RTT samples reflect the preceding second's forward queue delay.
            let rtt_ms = (2 * link.one_way_us + queue_total_us / queue_samples.max(1))
                .div_ceil(1_000) as u32;
            let stats = &mut sim.phases[phase(now_us - 1)];
            stats.target_kbps.push(abr.current_bitrate_kbps());
            stats
                .fec_groups
                .push(fixed_group.unwrap_or_else(|| abr.current_fec_group_size()));
            stats.rtt_ms.push(rtt_ms);
            let (nack_recovered, _) = sim.reassembler.smoothness_stats();
            let interval_nack_recovered = nack_recovered - last_nack_recovered;
            stats.nack_recovered += interval_nack_recovered;
            last_nack_recovered = nack_recovered;
            abr.on_sample_with_nack_recoveries(
                NetworkSample {
                    rtt_ms,
                    loss_ppm: sim.reassembler.take_loss_ppm(),
                    is_relay: scenario.relay,
                    is_lan: false,
                    client_queue_frames: None,
                    observed_rx_kbps: None,
                    peak_rx_kbps: None,
                },
                interval_nack_recovered,
            );
            queue_total_us = 0;
            queue_samples = 0;
            next_sample_us = if now_us < FINISH * SECOND {
                now_us + SECOND
            } else {
                u64::MAX
            };
        } else if now_us == capture_us {
            queue_total_us += sim.departure_us.saturating_sub(now_us);
            queue_samples += 1;
            sim.capture(
                now_us,
                captures as u32 + 1,
                abr.current_bitrate_kbps(),
                fixed_group.unwrap_or_else(|| abr.current_fec_group_size()),
            );
            captures += 1;
        } else {
            let event = sim.reassembler.poll_nacks();
            sim.handle_event(now_us, event);
            next_poll_us += 2_000;
        }
    }
    sim.phases
}

fn p95_us(samples: &mut [u64]) -> u64 {
    samples.sort_unstable();
    let index = (samples.len() * 95).div_ceil(100).saturating_sub(1);
    samples.get(index).copied().unwrap_or(0)
}

fn summarize(name: &str, phase: &str, stats: &mut Phase) -> u64 {
    let p95 = p95_us(&mut stats.latency_us);
    let p95_ms = p95 as f64 / 1_000.0;
    let rate_kbps = stats.target_kbps.iter().sum::<u32>() / stats.target_kbps.len() as u32;
    let parity_pct = 100.0 * stats.parity_bytes as f64 / stats.sent_bytes as f64;
    println!(
        "{name} {phase}: delivered={}/{} capture_to_reassembly_p95_ms={p95_ms:.1} loss_events={} fec_recovered={} nack_recovered={} idr_requests={} parity_pct={parity_pct:.1} avg_target_kbps={rate_kbps} rtt_ms={:?} target_kbps={:?} fec_groups={:?}",
        stats.received, stats.sent, stats.loss_events, stats.fec_recovered, stats.nack_recovered, stats.idr_requests,
        stats.rtt_ms, stats.target_kbps, stats.fec_groups,
    );
    p95
}

#[test]
fn weak_network_profiles() {
    for scenario in SCENARIOS {
        let mut stats = run(scenario, None);
        for (phase, phase_stats) in ["warmup", "impaired", "recovery"]
            .into_iter()
            .zip(&mut stats)
        {
            summarize(scenario.name, phase, phase_stats);
        }
        assert!(stats.iter().all(|s| s.received <= s.sent));
        assert!(stats.iter().all(|s| s.sent > 0 && s.received > 0));
        let [warmup, impaired, recovery] = &mut stats;
        match scenario.name {
            "direct-clean" => {
                for stats in [warmup, impaired, recovery] {
                    assert_eq!(stats.received, stats.sent);
                    assert_eq!(stats.loss_events, 0);
                    assert!(p95_us(&mut stats.latency_us) < 4_000);
                }
            }
            "direct-burst" => {
                assert!(impaired.loss_events > 0);
                assert!(impaired.received >= 1_910);
                assert!(p95_us(&mut impaired.latency_us) < 20_000);
                assert!(impaired.fec_groups.contains(&3));
                assert!(!warmup.fec_groups.contains(&3));
                assert_eq!(recovery.fec_groups.last(), Some(&4));
            }
            "direct-congested" => {
                assert!(impaired.loss_events > 0);
                assert!(impaired.received >= 1_200);
                assert!(impaired.idr_requests < 100);
                assert!(!impaired.fec_groups.contains(&3));
                assert_eq!(recovery.received, recovery.sent);
                assert!(
                    recovery.target_kbps.iter().sum::<u32>()
                        >= 13_000 * (FINISH - WARMUP - TROUBLE) as u32
                );
            }
            "relay" => {
                assert!(impaired.loss_events > 0);
                assert!(p95_us(&mut impaired.latency_us) < 500_000);
                for stats in [warmup, impaired, recovery] {
                    assert_eq!(stats.received, stats.sent);
                    assert_eq!(stats.parity_bytes, 0);
                }
            }
            _ => unreachable!("unknown weak-network profile"),
        }
    }
}

#[test]
fn weak_network_fixed_fec_comparison() {
    let [strong, default, _] = [3, 4, 6].map(|group| {
        let [_, mut impaired, _] = run(SCENARIOS[1], Some(group));
        let p95 = summarize(
            "direct-burst",
            &format!("impaired/fixed-fec-{group}"),
            &mut impaired,
        );
        (p95, impaired.received, impaired.parity_bytes)
    });
    let (strong_p95, strong_received, strong_parity) = strong;
    let (default_p95, default_received, default_parity) = default;
    assert!(strong_received > default_received);
    assert!(strong_p95 < default_p95);
    assert!(strong_parity > default_parity);
}

#[test]
fn weak_network_persistent_direct_bottleneck() {
    let ordinary = SCENARIOS[2];
    let link_stays_congested = Scenario {
        recovery: Some(ordinary.impaired),
        ..ordinary
    };
    let [_, mut impaired, recovery] = run(link_stays_congested, None);
    impaired.sent += recovery.sent;
    impaired.received += recovery.received;
    impaired.idr_requests += recovery.idr_requests;
    impaired.latency_us.extend(recovery.latency_us);
    impaired.fec_groups.extend(recovery.fec_groups);
    let p95 = p95_us(&mut impaired.latency_us);
    println!(
        "direct-congested persistent: delivered={}/{} capture_to_reassembly_p95_us={p95} idr_requests={}",
        impaired.received, impaired.sent, impaired.idr_requests,
    );
    assert!(impaired.received >= 2_750);
    // Pictures that waited for a keyframe on its way count too, and are later than the others.
    assert!(impaired.latency_us.iter().filter(|us| **us < 25_000).count() >= 2_500);
    assert!(p95 < 50_000);
    assert!(impaired.idr_requests < 45);
    assert!(!impaired.fec_groups.contains(&3));
}
