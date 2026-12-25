//! One leg of the way: a device and the relay, after registration. The same on both ends.

use crate::{
    fec::{Receiver, Repair, Sender, PART},
    wire::{self, MAX_PAYLOAD},
};
use std::time::{Duration, Instant};

/// A burst is over when nothing followed for this long.
const BURST_GAP: Duration = Duration::from_micros(1500);
/// Losses in fewer packets than this mean little.
const ENOUGH: u32 = 25;
const NO_NEWS: u16 = u16::MAX;
const WHEN_CROWDED: f64 = 0.01;

pub struct Leg {
    tag: u32,
    out: Sender,
    inn: Receiver,
    last_push: Option<Instant>,
    counted: (u32, u32),
    buf: Vec<u8>,
    crowded: bool,
    /// Shares of lost packets as last reported, before repair.
    pub lost_out: f64,
    pub lost_in: f64,
}

impl Leg {
    pub fn new(tag: u32) -> Self {
        Self {
            tag,
            out: Sender::new(0),
            inn: Receiver::default(),
            last_push: None,
            counted: (0, 0),
            buf: Vec::new(),
            crowded: false,
            lost_out: 0.0,
            lost_in: 0.0,
        }
    }

    pub fn tag(&self) -> u32 {
        self.tag
    }

    pub fn recovered(&self) -> u64 {
        self.inn.recovered
    }

    pub fn given_up(&self) -> u64 {
        self.inn.given_up
    }

    /// `peer` is the receiver on the way to the relay, and the sender on the way from it.
    pub fn send(&mut self, peer: u64, payload: &[u8], now: Instant, line: &mut dyn FnMut(&[u8])) {
        if payload.is_empty() || payload.len() > MAX_PAYLOAD {
            return;
        }
        self.buf.clear();
        self.buf.push(wire::PACKET);
        self.buf.extend_from_slice(&self.tag.to_be_bytes());
        self.buf.extend_from_slice(&[0; 4]);
        self.buf.extend_from_slice(&peer.to_be_bytes());
        self.buf.extend_from_slice(payload);
        let seq = self.out.push(&self.buf[9..], now);
        self.buf[5..9].copy_from_slice(&seq.to_be_bytes());
        line(&self.buf);
        self.last_push = Some(now);
        if self.out.unrepaired() >= PART {
            self.repair(line);
        }
    }

    fn repair(&mut self, line: &mut dyn FnMut(&[u8])) {
        self.last_push = None;
        let (tag, buf) = (self.tag, &mut self.buf);
        self.out.repair(|r| {
            buf.clear();
            buf.push(wire::REPAIR);
            buf.extend_from_slice(&tag.to_be_bytes());
            buf.extend_from_slice(&r.first.to_be_bytes());
            buf.push(r.count);
            buf.extend_from_slice(&r.key.to_be_bytes());
            buf.extend_from_slice(r.data);
            line(buf);
        });
    }

    /// Takes a packet or a repair packet without its kind and tag.
    pub fn receive(&mut self, kind: u8, rest: &[u8], now: Instant, deliver: &mut dyn FnMut(u64, &[u8])) {
        let deliver = &mut unpack(deliver);
        match (kind, rest) {
            (wire::PACKET, [a, b, c, d, packet @ ..]) if packet.len() <= MAX_PAYLOAD + 8 => {
                self.inn.packet(u32::from_be_bytes([*a, *b, *c, *d]), packet, now, deliver);
            }
            (wire::REPAIR, [a, b, c, d, count, k, l, data @ ..]) => {
                let first = u32::from_be_bytes([*a, *b, *c, *d]);
                self.inn.repair(Repair { first, count: *count, key: u16::from_be_bytes([*k, *l]), data }, now, deliver);
            }
            _ => {}
        }
    }

    /// Does what is due.
    pub fn work(&mut self, now: Instant, line: &mut dyn FnMut(&[u8]), deliver: &mut dyn FnMut(u64, &[u8])) {
        if self.last_push.is_some_and(|at| now >= at + BURST_GAP) {
            self.repair(line);
        }
        if self.inn.deadline().is_some_and(|at| now >= at) {
            self.inn.release(now, &mut unpack(deliver));
        }
    }

    /// When there is work.
    pub fn deadline(&self) -> Option<Instant> {
        let burst = self.last_push.map(|at| at + BURST_GAP);
        burst.into_iter().chain(self.inn.deadline()).min()
    }

    /// What the other side needs to know about losses.
    pub fn report(&mut self) -> [u8; 2] {
        let (got, sent) = self.inn.take_count();
        self.counted.0 += got;
        self.counted.1 += sent;
        let (got, sent) = self.counted;
        if sent < ENOUGH {
            return NO_NEWS.to_be_bytes();
        }
        self.counted = (0, 0);
        self.lost_in = 1.0 - f64::from(got.min(sent)) / f64::from(sent);
        ((self.lost_in * 1000.0) as u16).to_be_bytes()
    }

    pub fn reported(&mut self, report: [u8; 2]) {
        let report = u16::from_be_bytes(report);
        if report != NO_NEWS {
            self.lost_out = f64::from(report.min(1000)) / 1000.0;
            // Repair packets on a line that is full push out even more.
            self.out.set_loss(if self.crowded { self.lost_out.min(WHEN_CROWDED) } else { self.lost_out });
        }
    }

    /// Packets queue up on the way, so what gets lost does because there is too much of it.
    pub fn set_crowded(&mut self, crowded: bool) {
        self.crowded = crowded;
    }
}

fn unpack<'a>(deliver: &'a mut dyn FnMut(u64, &[u8])) -> impl FnMut(&[u8]) + 'a {
    move |packet| {
        if let Some((peer, payload)) = packet.split_first_chunk::<8>().filter(|(_, p)| !p.is_empty()) {
            deliver(u64::from_be_bytes(*peer), payload);
        }
    }
}
