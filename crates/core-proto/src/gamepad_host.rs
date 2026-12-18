//! One task per negotiated primary connection. No driver calls in the NACK reader.
use crate::gamepad::*;
use iroh::endpoint::{Connection, RecvStream};
use std::{
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use tokio::{
    sync::{mpsc, Notify},
    time::{timeout, Instant, MissedTickBehavior},
};

// The primary window owns the device lifetime independently of its transport.
#[derive(Default)]
pub(crate) struct WindowGamepads {
    state: Mutex<WindowGamepadState>,
    stopped: Notify,
}

#[derive(Default)]
struct WindowGamepadState {
    stopped: bool,
    hub: Option<Hub>,
}

impl WindowGamepads {
    fn install(self: &Arc<Self>, backend: Box<dyn VirtualGamepadBackend>) -> Option<WindowGuard> {
        let mut state = self.state.lock().ok()?;
        if state.stopped || state.hub.is_some() {
            return None;
        }
        state.hub = Some(Hub::new(backend));
        Some(WindowGuard(Arc::clone(self)))
    }

    pub(crate) fn stop(&self) {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        state.stopped = true;
        // Serialize cleanup with reports and other shutdown paths. When stop
        // returns the backend has released and unplugged all its active slots.
        drop(state.hub.take());
        self.stopped.notify_one();
    }
}

struct WindowGuard(Arc<WindowGamepads>);

impl Drop for WindowGuard {
    fn drop(&mut self) {
        self.0.stop();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandStatus {
    Applied,
    Retired,
}

struct Slot {
    arrival: GamepadArrival,
    last: Option<u16>,
    expires: Instant,
}
struct Hub {
    backend: Box<dyn VirtualGamepadBackend>,
    slots: [Option<Slot>; SLOTS],
    tags: [u8; SLOTS],
}
impl Hub {
    fn new(backend: Box<dyn VirtualGamepadBackend>) -> Self {
        Self {
            backend,
            slots: Default::default(),
            tags: [0; SLOTS],
        }
    }
    fn release(&mut self, index: usize) {
        if let Some(s) = self.slots[index].take() {
            let _ = self.backend.inject(GamepadState {
                slot: index as u8,
                flags: s.arrival.tag,
                seq: s.last.unwrap_or(0).wrapping_add(1),
                ..Default::default()
            });
            self.backend.unplug(index as u8);
        }
    }
    fn expire(&mut self, now: Instant) {
        for i in 0..SLOTS {
            if self.slots[i].as_ref().is_some_and(|s| now >= s.expires) {
                self.release(i);
            }
        }
    }
    fn inject(&mut self, state: GamepadState, now: Instant) -> Result<(), ()> {
        let Some(Some(slot)) = self.slots.get_mut(state.slot as usize) else {
            return Ok(());
        };
        if slot.arrival.tag != state.flags || slot.last.is_some_and(|seq| !state.after(seq)) {
            return Ok(());
        }
        self.backend.inject(state).map_err(|_| ())?;
        slot.last = Some(state.seq);
        slot.expires = now + Duration::from_millis(WATCHDOG_MS);
        Ok(())
    }
    fn command(&mut self, bytes: &[u8], now: Instant) -> Result<CommandStatus, ()> {
        let until = now + Duration::from_millis(WATCHDOG_MS);
        if let Some(a) = GamepadArrival::decode(bytes) {
            let i = a.slot as usize;
            if self.slots[i].is_some() || a.tag <= self.tags[i] {
                return Err(());
            }
            self.backend.arrive(a).map_err(|_| ())?;
            self.tags[i] = a.tag;
            self.slots[i] = Some(Slot {
                arrival: a,
                last: None,
                expires: until,
            });
        } else if let Some(d) = GamepadDisconnect::decode(bytes) {
            let i = d.slot as usize;
            if d.tag > self.tags[i] {
                return Err(());
            }
            if self.slots[i].as_ref().map(|slot| slot.arrival.tag) != Some(d.tag) {
                return Ok(CommandStatus::Retired);
            }
            self.release(i);
        } else if let [REFRESH, index, tag, has_state, rest @ ..] = bytes {
            let state = match has_state {
                0 if rest.is_empty() => None,
                1 => {
                    let state = GamepadState::decode(rest).ok_or(())?;
                    if state.slot != *index || state.flags != *tag {
                        return Err(());
                    }
                    Some(state)
                }
                _ => return Err(()),
            };
            let index = usize::from(*index);
            let last_tag = *self.tags.get(index).ok_or(())?;
            if *tag == 0 || *tag > last_tag {
                return Err(());
            }
            let Some(slot) = self.slots[index]
                .as_mut()
                .filter(|slot| slot.arrival.tag == *tag)
            else {
                return Ok(CommandStatus::Retired);
            };
            slot.expires = until;
            if let Some(state) = state {
                self.inject(state, now)?;
            }
        } else {
            return Err(());
        }
        Ok(CommandStatus::Applied)
    }

    fn feedback(&mut self, conn: &Connection) {
        for _ in 0..SLOTS {
            let Some(r) = self.backend.poll_rumble() else {
                break;
            };
            if let Some(Some(slot)) = self.slots.get(r.slot as usize) {
                if r.tag == slot.arrival.tag && r.supported(slot.arrival.capabilities) {
                    if let Some(raw) = r.datagram() {
                        let _ = conn.send_datagram(raw);
                    }
                }
            }
        }
    }
}
impl Drop for Hub {
    fn drop(&mut self) {
        for i in 0..SLOTS {
            self.release(i);
        }
    }
}

pub(crate) struct Guard(tokio::task::JoinHandle<()>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn command(rx: &mut RecvStream) -> Result<Vec<u8>, ()> {
    let mut buf = [0; 26];
    rx.read_exact(&mut buf[..1]).await.map_err(|_| ())?;
    let len = match buf[0] {
        ARRIVAL => 6,
        DISCONNECT => 3,
        REFRESH => 4,
        _ => return Err(()),
    };
    rx.read_exact(&mut buf[1..len]).await.map_err(|_| ())?;
    if buf[0] == REFRESH && buf[3] == 1 {
        rx.read_exact(&mut buf[4..]).await.map_err(|_| ())?;
        Ok(buf.to_vec())
    } else {
        Ok(buf[..len].to_vec())
    }
}

pub(crate) fn spawn(
    backend: Box<dyn VirtualGamepadBackend>,
    conn: Connection,
    active: Arc<RwLock<Connection>>,
    scope: Arc<WindowGamepads>,
) -> (mpsc::Sender<GamepadState>, Guard) {
    let (tx, mut states) = mpsc::channel(8);
    let task = tokio::spawn(async move {
        let Some(_scope_guard) = scope.install(backend) else {
            return;
        };
        let streams = tokio::select! {
            biased;
            _ = scope.stopped.notified() => return,
            streams = conn.accept_bi() => streams,
        };
        let Ok((mut ack, mut rx)) = streams else {
            return;
        };
        let mut magic = [0];
        let header = tokio::select! {
            biased;
            _ = scope.stopped.notified() => return,
            header = timeout(Duration::from_secs(2), rx.read_exact(&mut magic)) => header,
        };
        if !matches!(header, Ok(Ok(_))) || magic[0] != STREAM_MAGIC {
            return;
        }
        let mut tick = tokio::time::interval(Duration::from_millis(4));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            // Keep partial lifecycle reads across timer and datagram events.
            let pending = command(&mut rx);
            tokio::pin!(pending);
            let frame = loop {
                let state = tokio::select! {
                    biased;
                    _ = scope.stopped.notified() => return,
                    _ = conn.closed() => return,
                    result = &mut pending => match result { Ok(frame) => break frame, Err(()) => return },
                    _ = tick.tick() => None,
                    state = states.recv() => match state { Some(s) => Some(s), None => return },
                };
                let Ok(route) = active.read() else {
                    return;
                };
                if route.stable_id() != conn.stable_id() {
                    return;
                }
                let Ok(mut scope_state) = scope.state.lock() else {
                    return;
                };
                let Some(hub) = scope_state.hub.as_mut() else {
                    return;
                };
                let now = Instant::now();
                hub.expire(now);
                if let Some(s) = state {
                    if hub.inject(s, now).is_err() {
                        return;
                    }
                } else {
                    hub.feedback(&conn);
                }
            };
            let status = {
                let Ok(route) = active.read() else {
                    return;
                };
                if route.stable_id() != conn.stable_id() {
                    return;
                }
                let Ok(mut scope_state) = scope.state.lock() else {
                    return;
                };
                let Some(hub) = scope_state.hub.as_mut() else {
                    return;
                };
                let now = Instant::now();
                hub.expire(now);
                match hub.command(&frame, now) {
                    Ok(status) => status,
                    Err(()) => return,
                }
            };
            let mut response = [frame[0], frame[1], frame[2]];
            if status == CommandStatus::Retired {
                response[0] |= GamepadClient::RETIRED_ACK_FLAG;
            }
            let result = tokio::select! {
                biased;
                _ = scope.stopped.notified() => return,
                result = timeout(Duration::from_millis(100), ack.write_all(&response)) => result,
            };
            if !matches!(result, Ok(Ok(_))) {
                return;
            }
        }
    });
    (tx, Guard(task))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Recorder(Arc<Mutex<Vec<(u8, u32)>>>);
    impl VirtualGamepadBackend for Recorder {
        fn arrive(&mut self, _: GamepadArrival) -> Result<(), String> {
            Ok(())
        }
        fn unplug(&mut self, i: u8) {
            self.0.lock().unwrap().push((i, u32::MAX));
        }
        fn inject(&mut self, s: GamepadState) -> Result<(), String> {
            self.0.lock().unwrap().push((s.slot, s.buttons));
            Ok(())
        }
        fn poll_rumble(&mut self) -> Option<GamepadRumble> {
            None
        }
    }
    #[test]
    fn reuse_loss_refresh_reorder_wrap_and_drop() {
        let events = Arc::new(Mutex::new(vec![]));
        let mut h = Hub::new(Box::new(Recorder(events.clone())));
        let now = Instant::now();
        let arrival = [ARRIVAL, 0, 1, 1, 0, 1];
        let state = GamepadState {
            slot: 0,
            flags: 1,
            buttons: 1,
            seq: u16::MAX,
            ..Default::default()
        };
        h.inject(state, now).unwrap();
        h.command(&arrival, now).unwrap();
        h.inject(state, now).unwrap();
        h.inject(state, now).unwrap();
        h.inject(
            GamepadState {
                seq: 0,
                buttons: 2,
                ..state
            },
            now,
        )
        .unwrap();
        h.inject(state, now).unwrap();
        let mut refresh = vec![REFRESH, 0, 1, 1];
        refresh.extend_from_slice(
            &GamepadState {
                seq: 1,
                buttons: 0,
                ..state
            }
            .encode()
            .unwrap(),
        );
        h.command(&refresh, now).unwrap();
        h.expire(now + Duration::from_millis(1499));
        assert_eq!(&*events.lock().unwrap(), &[(0, 1), (0, 2), (0, 0)]);
        h.expire(now + Duration::from_millis(1500));
        assert!(h.command(&arrival, now).is_err());
        h.command(&[ARRIVAL, 0, 2, 1, 0, 1], now).unwrap();
        let new_deadline = h.slots[0].as_ref().unwrap().expires;
        let late = now + Duration::from_millis(500);
        assert_eq!(h.command(&refresh, late), Ok(CommandStatus::Retired));
        assert_eq!(
            h.command(&[DISCONNECT, 0, 1], late),
            Ok(CommandStatus::Retired)
        );
        assert_eq!(h.slots[0].as_ref().unwrap().expires, new_deadline);
        h.inject(state, now).unwrap();
        h.inject(
            GamepadState {
                flags: 2,
                buttons: 4,
                ..state
            },
            now,
        )
        .unwrap();
        drop(h);
        assert_eq!(
            &*events.lock().unwrap(),
            &[
                (0, 1),
                (0, 2),
                (0, 0),
                (0, 0),
                (0, u32::MAX),
                (0, 4),
                (0, 0),
                (0, u32::MAX)
            ]
        );
    }
}
