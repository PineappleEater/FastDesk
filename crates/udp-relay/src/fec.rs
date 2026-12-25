//! Repairs losses without asking for anything twice.
//!
//! Packets go out at once and unchanged. After each burst follow a few repair packets, each a
//! random combination of the packets just sent. Any one of them can replace any one lost packet.
//! Combinations reach back into earlier bursts, so what one burst could not repair, the next can.

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How far back a repair packet reaches, in packets and in time.
const REACH: usize = 48;
const REACH_TIME: Duration = Duration::from_millis(60);
/// A burst is cut into parts of this size, so that a large one is not repaired only at its end.
pub const PART: usize = 16;
/// Packets the receiver remembers to work with repair packets.
const MEMORY: usize = 256;
const MAX_ROWS: usize = 96;
/// How long later packets wait for a missing one. The repair packets of the next picture still help.
const HOLD: Duration = Duration::from_millis(28);
/// Without repair packets there is nothing to wait for.
const REPAIRS_ARE_RECENT: Duration = Duration::from_millis(500);
/// A burst that cannot repair itself this often, in one of a thousand, is left to the next one.
const LEFT_OVER: f64 = 0.015;

/// Products in the field of 256 elements.
fn products() -> &'static [[u8; 256]; 256] {
    static TABLE: OnceLock<Box<[[u8; 256]; 256]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = vec![[0u8; 256]; 256];
        for (a, row) in table.iter_mut().enumerate() {
            for (b, out) in row.iter_mut().enumerate() {
                let (mut x, mut y, mut sum) = (a as u16, b as u16, 0u16);
                while y > 0 {
                    if y & 1 == 1 {
                        sum ^= x;
                    }
                    x <<= 1;
                    if x & 0x100 != 0 {
                        x ^= 0x11d;
                    }
                    y >>= 1;
                }
                *out = sum as u8;
            }
        }
        table.into_boxed_slice().try_into().expect("256 rows")
    })
}

fn inverse(a: u8) -> u8 {
    products()[a as usize].iter().position(|p| *p == 1).unwrap_or(0) as u8
}

/// `into += factor * from`
fn add_scaled(into: &mut [u8], from: &[u8], factor: u8) {
    let row = &products()[factor as usize];
    for (a, b) in into.iter_mut().zip(from) {
        *a ^= row[*b as usize];
    }
}

fn scale(data: &mut [u8], factor: u8) {
    let row = &products()[factor as usize];
    for a in data {
        *a = row[*a as usize];
    }
}

/// The share of packet `seq` in the repair packet with this key. Never zero.
fn share(key: u16, seq: u32) -> u8 {
    let mut x = (u64::from(key) << 32 | u64::from(seq)).wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ x >> 31) % 255) as u8 + 1
}

/// Repair packets for bursts of up to `PART` packets at this loss rate.
fn plan(loss: f64) -> [u8; PART + 1] {
    let mut plan = [0; PART + 1];
    let loss = loss.clamp(0.0, 0.5);
    for (sent, extra) in plan.iter_mut().enumerate().skip(1) {
        // Beyond one repair packet for each packet the bandwidth is better spent elsewhere. A single
        // packet may be a key press with nothing behind it.
        let most = sent.max(2);
        *extra = (0..most).find(|r| too_many_lost(sent + r, *r, loss) <= LEFT_OVER).unwrap_or(most) as u8;
    }
    plan
}

/// The chance that more than `most` of `n` packets are lost.
fn too_many_lost(n: usize, most: usize, loss: f64) -> f64 {
    let mut chance = (1.0 - loss).powi(n as i32);
    let mut fine = chance;
    for k in 1..=most {
        chance *= (n - k + 1) as f64 / k as f64 * loss / (1.0 - loss);
        fine += chance;
    }
    1.0 - fine
}

pub struct Repair<'a> {
    pub first: u32,
    pub count: u8,
    pub key: u16,
    pub data: &'a [u8],
}

/// The sending side of one leg.
pub struct Sender {
    next: u32,
    key: u16,
    recent: VecDeque<(Instant, Vec<u8>)>,
    unrepaired: usize,
    plan: [u8; PART + 1],
    losses: VecDeque<f64>,
    data: Vec<u8>,
}

impl Sender {
    /// The first packet has this number. Until the first report the line is taken for a bad one.
    pub fn new(first: u32) -> Self {
        Self { next: first, key: 0, recent: VecDeque::new(), unrepaired: 0, plan: plan(0.15), losses: VecDeque::new(), data: Vec::new() }
    }

    /// Takes the share of packets the other side did not get lately. Losses come and go within
    /// seconds, so the worst of the last few reports counts.
    pub fn set_loss(&mut self, loss: f64) {
        self.losses.push_back(loss);
        if self.losses.len() > 4 {
            self.losses.pop_front();
        }
        self.plan = plan(self.losses.iter().copied().fold(0.0, f64::max));
    }

    /// Notes a packet and returns its number.
    pub fn push(&mut self, packet: &[u8], now: Instant) -> u32 {
        // The length is part of it, because packets differ in size.
        let mut data = Vec::with_capacity(packet.len() + 2);
        data.extend_from_slice(&(packet.len() as u16).to_be_bytes());
        data.extend_from_slice(packet);
        self.recent.push_back((now, data));
        while self.recent.len() > REACH
            || self.recent.front().is_some_and(|(at, _)| now.duration_since(*at) > REACH_TIME)
        {
            self.recent.pop_front();
        }
        self.unrepaired += 1;
        let seq = self.next;
        self.next = self.next.wrapping_add(1);
        seq
    }

    /// Packets without a repair packet so far.
    pub fn unrepaired(&self) -> usize {
        self.unrepaired
    }

    /// Ends a burst.
    pub fn repair(&mut self, mut send: impl FnMut(Repair<'_>)) {
        let extra = self.plan[self.unrepaired.min(PART)];
        self.unrepaired = 0;
        let first = self.next.wrapping_sub(self.recent.len() as u32);
        let longest = self.recent.iter().map(|(_, p)| p.len()).max().unwrap_or(0);
        for _ in 0..extra {
            self.key = self.key.wrapping_add(1);
            self.data.clear();
            self.data.resize(longest, 0);
            for (i, (_, packet)) in self.recent.iter().enumerate() {
                add_scaled(&mut self.data, packet, share(self.key, first.wrapping_add(i as u32)));
            }
            send(Repair { first, count: self.recent.len() as u8, key: self.key, data: &self.data });
        }
    }
}

/// A repair packet with the known packets taken out. The first share is always one.
struct Row {
    missing: Vec<(u32, u8)>,
    data: Vec<u8>,
}

/// The receiving side of one leg. Hands packets on in order as far as that is worth the wait.
pub struct Receiver {
    /// The next packet to hand on.
    next: Option<u32>,
    /// One more than the newest packet.
    end: u32,
    /// By number modulo `MEMORY`: when it was here, and the packet with its length in front.
    known: Vec<Option<(u32, Instant, Vec<u8>)>>,
    rows: Vec<Row>,
    repair_seen: Option<Instant>,
    /// When to stop waiting for the packet `next`.
    give_up_at: Option<Instant>,
    counted: (u32, u32),
    pub recovered: u64,
    pub given_up: u64,
}

fn before(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}

impl Default for Receiver {
    fn default() -> Self {
        Self {
            next: None,
            end: 0,
            known: (0..MEMORY).map(|_| None).collect(),
            rows: Vec::new(),
            repair_seen: None,
            give_up_at: None,
            counted: (0, 0),
            recovered: 0,
            given_up: 0,
        }
    }
}

impl Receiver {
    fn known(&self, seq: u32) -> Option<&[u8]> {
        self.known[seq as usize % MEMORY].as_ref().filter(|(s, ..)| *s == seq).map(|(.., d)| &d[..])
    }

    /// Too long ago to be of any use.
    fn forgotten(&self, seq: u32) -> bool {
        before(seq, self.end.wrapping_sub(MEMORY as u32))
    }

    pub fn packet(&mut self, seq: u32, packet: &[u8], now: Instant, mut deliver: impl FnMut(&[u8])) {
        let next = *self.next.get_or_insert_with(|| {
            self.end = seq;
            seq
        });
        if before(seq, self.end) {
            if self.forgotten(seq) || self.known(seq).is_some() {
                return;
            }
        } else {
            // Packets come in the order they were sent unless some are missing.
            self.counted.1 = self.counted.1.saturating_add(seq.wrapping_sub(self.end) + 1);
            self.end = seq.wrapping_add(1);
        }
        self.counted.0 = self.counted.0.saturating_add(1);
        let mut data = Vec::with_capacity(packet.len() + 2);
        data.extend_from_slice(&(packet.len() as u16).to_be_bytes());
        data.extend_from_slice(packet);
        self.learn(seq, data, next, now, &mut deliver);
        self.release(now, &mut deliver);
    }

    pub fn repair(&mut self, repair: Repair<'_>, now: Instant, mut deliver: impl FnMut(&[u8])) {
        self.repair_seen = Some(now);
        let last = repair.first.wrapping_add(u32::from(repair.count));
        let next = *self.next.get_or_insert_with(|| {
            self.end = repair.first;
            repair.first
        });
        if repair.count == 0 || self.forgotten(repair.first) || last.wrapping_sub(self.end) as i32 > MEMORY as i32 {
            return;
        }
        let numbers = (0..u32::from(repair.count)).map(|i| repair.first.wrapping_add(i));
        let missing: Vec<(u32, u8)> =
            numbers.clone().filter(|seq| self.known(*seq).is_none()).map(|seq| (seq, share(repair.key, seq))).collect();
        if missing.is_empty() {
            return;
        }
        let mut data = repair.data.to_vec();
        for seq in numbers {
            if let Some(packet) = self.known(seq) {
                if packet.len() > data.len() {
                    return;
                }
                add_scaled(&mut data, packet, share(repair.key, seq));
            }
        }
        // The end of the burst itself may be missing.
        if before(self.end, last) {
            self.counted.1 = self.counted.1.saturating_add(last.wrapping_sub(self.end));
            self.end = last;
        }
        self.add_row(Row { missing, data });
        self.solve(next, now, &mut deliver);
        self.release(now, &mut deliver);
    }

    fn add_row(&mut self, mut row: Row) {
        for other in &self.rows {
            let pivot = other.missing[0].0;
            if let Some((_, factor)) = row.missing.iter().copied().find(|(seq, _)| *seq == pivot) {
                row.subtract(other, factor);
            }
        }
        if row.missing.is_empty() {
            return;
        }
        row.normalize();
        let pivot = row.missing[0].0;
        for other in &mut self.rows {
            if let Some((_, factor)) = other.missing.iter().copied().find(|(seq, _)| *seq == pivot) {
                other.subtract(&row, factor);
            }
        }
        if self.rows.len() >= MAX_ROWS {
            self.rows.remove(0);
        }
        self.rows.push(row);
    }

    /// Takes a packet that just became known out of all rows.
    fn learn(&mut self, seq: u32, data: Vec<u8>, next: u32, now: Instant, deliver: &mut impl FnMut(&[u8])) {
        let mut open = Vec::new();
        self.rows.retain_mut(|row| {
            let Some(at) = row.missing.iter().position(|(s, _)| *s == seq) else { return true };
            let (_, factor) = row.missing.remove(at);
            if row.data.len() < data.len() {
                row.data.resize(data.len(), 0);
            }
            add_scaled(&mut row.data, &data, factor);
            if at > 0 {
                return true;
            }
            if !row.missing.is_empty() {
                open.push(Row { missing: std::mem::take(&mut row.missing), data: std::mem::take(&mut row.data) });
            }
            false
        });
        if before(seq, next) {
            // Later packets did not wait for it.
            deliver(&data[2..]);
        }
        self.known[seq as usize % MEMORY] = Some((seq, now, data));
        for row in open {
            self.add_row(row);
        }
        self.solve(next, now, deliver);
    }

    fn solve(&mut self, next: u32, now: Instant, deliver: &mut impl FnMut(&[u8])) {
        while let Some(at) = self.rows.iter().position(|row| row.missing.len() == 1) {
            let Row { missing, mut data } = self.rows.swap_remove(at);
            let seq = missing[0].0;
            let length = data.get(..2).map_or(usize::MAX, |l| usize::from(u16::from_be_bytes([l[0], l[1]])) + 2);
            if length > data.len() || self.forgotten(seq) || self.known(seq).is_some() {
                continue;
            }
            data.truncate(length);
            self.recovered += 1;
            self.learn(seq, data, next, now, deliver);
        }
    }

    /// Hands on everything that has nothing left to wait for.
    pub fn release(&mut self, now: Instant, deliver: &mut impl FnMut(&[u8])) {
        let Some(mut next) = self.next else { return };
        let oldest = self.end.wrapping_sub(MEMORY as u32);
        if before(next, oldest) {
            self.given_up += u64::from(oldest.wrapping_sub(next));
            next = oldest;
        }
        let hope = self.repair_seen.is_some_and(|at| now.duration_since(at) < REPAIRS_ARE_RECENT);
        self.give_up_at = None;
        while next != self.end {
            if let Some(packet) = self.known(next) {
                deliver(&packet[2..]);
                next = next.wrapping_add(1);
                continue;
            }
            // The first packet behind the gap has waited longest.
            let ahead = (0..self.end.wrapping_sub(next)).map(|i| next.wrapping_add(i));
            let waiting = ahead.filter_map(|seq| self.known[seq as usize % MEMORY].as_ref().filter(|(s, ..)| *s == seq));
            let Some((behind, since)) = waiting.map(|(s, at, _)| (*s, *at)).next() else { break };
            let full = self.end.wrapping_sub(next) as usize >= MEMORY / 2;
            if hope && !full && now.duration_since(since) < HOLD {
                self.give_up_at = Some(since + HOLD);
                break;
            }
            self.given_up += u64::from(behind.wrapping_sub(next));
            next = behind;
        }
        self.next = Some(next);
        self.rows.retain(|row| row.missing.iter().all(|(seq, _)| !before(*seq, oldest)));
    }

    /// When `release` has something to do even if nothing arrives.
    pub fn deadline(&self) -> Option<Instant> {
        self.give_up_at
    }

    /// Packets that arrived and packets that were sent since the last call.
    pub fn take_count(&mut self) -> (u32, u32) {
        std::mem::take(&mut self.counted)
    }
}

impl Row {
    fn subtract(&mut self, other: &Row, factor: u8) {
        if self.data.len() < other.data.len() {
            self.data.resize(other.data.len(), 0);
        }
        add_scaled(&mut self.data, &other.data, factor);
        for (seq, theirs) in &other.missing {
            let change = products()[factor as usize][*theirs as usize];
            match self.missing.iter_mut().find(|(s, _)| s == seq) {
                Some((_, mine)) => *mine ^= change,
                None => self.missing.push((*seq, change)),
            }
        }
        self.missing.retain(|(_, share)| *share != 0);
    }

    fn normalize(&mut self) {
        let factor = inverse(self.missing[0].1);
        scale(&mut self.data, factor);
        for (_, share) in &mut self.missing {
            *share = products()[factor as usize][*share as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which packets of a steady stream between two cities got lost, one sign for each.
    const LINE: &str = include_str!("../tests/lossy-line.txt");

    struct Outcome {
        sent: usize,
        missing: usize,
        late: usize,
        repairs: usize,
        out_of_order: usize,
    }

    /// Pictures of `size` packets, sixty times a second, over the recorded line.
    fn run(size: usize, pictures: usize, lost: &dyn Fn(usize) -> bool) -> Outcome {
        let start = Instant::now();
        let ms = |t: f64| start + Duration::from_secs_f64(t / 1000.0);
        let (mut sender, mut receiver) = (Sender::new(u32::MAX - 100), Receiver::default());
        let (mut slot, mut repairs) = (0, 0);
        let mut got: Vec<(u32, f64)> = Vec::new();
        for picture in 0..pictures {
            let at = picture as f64 * 1000.0 / 60.0;
            for i in 0..size {
                let id = (picture * size + i) as u32;
                let mut packet = id.to_be_bytes().to_vec();
                packet.resize(4 + (id as usize * 37) % 900, id as u8);
                let t = at + i as f64 * 0.2;
                let seq = sender.push(&packet, ms(t));
                let mut take = |p: &[u8]| {
                    let id = u32::from_be_bytes(p[..4].try_into().unwrap());
                    assert!(p[4..].iter().all(|b| *b == id as u8) && p.len() == 4 + (id as usize * 37) % 900);
                    got.push((id, t));
                };
                if !lost(slot) {
                    receiver.packet(seq, &packet, ms(t), &mut take);
                }
                slot += 1;
                if sender.unrepaired() == PART || i + 1 == size {
                    let t = if i + 1 == size { t + 1.5 } else { t };
                    let mut take = |p: &[u8]| got.push((u32::from_be_bytes(p[..4].try_into().unwrap()), t));
                    sender.repair(|repair| {
                        repairs += 1;
                        if !lost(slot) {
                            receiver.repair(repair, ms(t), &mut take);
                        }
                        slot += 1;
                    });
                }
            }
            for wait in [5.0, 8.0, 11.0, 14.0] {
                let t = at + size as f64 * 0.2 + wait;
                receiver.release(ms(t), &mut |p: &[u8]| got.push((u32::from_be_bytes(p[..4].try_into().unwrap()), t)));
            }
            if picture % 30 == 29 {
                let (arrived, sent) = receiver.take_count();
                sender.set_loss(1.0 - f64::from(arrived) / f64::from(sent.max(1)));
            }
        }
        // The last pictures have nothing behind them that could repair them.
        let sent = (pictures - 3) * size;
        let mut when = vec![None; pictures * size];
        for (id, t) in &got {
            assert!(when[*id as usize].replace(*t).is_none(), "{id} twice");
        }
        let late = (0..sent).filter(|id| when[*id].is_some_and(|t| t - (id / size) as f64 * 1000.0 / 60.0 > 12.0)).count();
        Outcome {
            sent,
            missing: when[..sent].iter().filter(|t| t.is_none()).count(),
            late,
            repairs,
            out_of_order: got.windows(2).filter(|w| w[1].0 < w[0].0).count(),
        }
    }

    #[test]
    fn a_line_that_loses_every_seventh_packet_is_repaired() {
        let line: Vec<bool> = LINE.bytes().filter(|b| *b != b'\n').map(|b| b == b'x').collect();
        for (size, most) in [(1, 2.0), (3, 1.0), (7, 0.9), (14, 0.7), (40, 0.7)] {
            let o = run(size, (20_000 / size).min(1000), &|slot| line[slot % line.len()]);
            println!(
                "{size:2} packets: {} sent, {} repair packets, {} missing, {} late, {} out of order",
                o.sent, o.repairs, o.missing, o.late, o.out_of_order
            );
            assert!(o.missing * 200 <= o.sent, "{size}: {} of {} missing", o.missing, o.sent);
            assert!(o.late * 12 <= o.sent, "{size}: {} of {} late", o.late, o.sent);
            assert!(o.repairs as f64 <= o.sent as f64 * most * 1.15 + 20.0, "{size}: {} for {}", o.repairs, o.sent);
        }
    }

    #[test]
    fn a_clean_line_costs_nothing() {
        let o = run(7, 600, &|_| false);
        assert_eq!((o.missing, o.late, o.out_of_order), (0, 0, 0));
        // Until the first report.
        assert!(o.repairs <= 30 * 5, "{}", o.repairs);
    }

    #[test]
    fn an_outage_passes() {
        let o = run(7, 600, &|slot| (2000..2900).contains(&slot));
        assert!((500..=900).contains(&o.missing), "{}", o.missing);
        assert!(o.late < 60, "{}", o.late);
    }

    #[test]
    fn repair_plans_are_modest() {
        assert_eq!(plan(0.0), [0; PART + 1]);
        assert_eq!(plan(0.001)[7], 0);
        assert_eq!(plan(0.01)[7], 1);
        assert_eq!(plan(0.02)[1], 1);
        assert!((3..=5).contains(&plan(0.15)[7]), "{:?}", plan(0.15));
        for (sent, extra) in plan(0.9).iter().enumerate() {
            assert!(usize::from(*extra) <= sent.max(2) && (sent > 0 || *extra == 0));
        }
    }

    #[test]
    fn nonsense_does_no_harm() {
        let now = Instant::now();
        let mut receiver = Receiver::default();
        let mut seed = 7u64;
        let mut random = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        for _ in 0..20_000 {
            let data: Vec<u8> = (0..random() % 40).map(|_| random() as u8).collect();
            let first = if random() % 50 == 0 { random() } else { random() % 600 };
            if random() % 2 == 0 {
                receiver.packet(first, &data, now, |_| {});
            } else {
                receiver.repair(Repair { first, count: random() as u8, key: random() as u16, data: &data }, now, |_| {});
            }
        }
        assert!(receiver.rows.len() <= MAX_ROWS);
    }
}
