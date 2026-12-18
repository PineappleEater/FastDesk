use super::*;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::{
    sync::mpsc,
    time::{timeout, Duration},
};

/// Only constructed after an authenticated mutual offer. The shared media
/// reader remains the sole datagram consumer on this connection.
#[derive(Clone)]
pub(crate) struct Feedback {
    live: Arc<AtomicBool>,
    tx: mpsc::Sender<GamepadRumble>,
}
impl Feedback {
    pub(crate) fn route(&self, raw: &[u8]) {
        if self.live.load(Ordering::Acquire) {
            if let Some(r) = GamepadRumble::from_datagram(raw) {
                let _ = self.tx.try_send(r);
            }
        }
    }
    pub(crate) fn revoke(&self) {
        self.live.store(false, Ordering::Release);
    }
    pub(crate) fn guard(&self) -> Revoke {
        Revoke(self.clone())
    }
}
pub(crate) struct Revoke(Feedback);
impl Drop for Revoke {
    fn drop(&mut self) {
        self.0.revoke();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandStatus {
    Applied,
    Retired,
}

pub struct GamepadClient {
    conn: Connection,
    live: Arc<AtomicBool>,
    lifecycle: Option<(SendStream, RecvStream)>,
    feedback: mpsc::Receiver<GamepadRumble>,
    slots: [Option<(GamepadArrival, Option<GamepadState>)>; SLOTS],
    tags: [u8; SLOTS],
}
impl GamepadClient {
    // A structurally valid command can reference an incarnation the watchdog
    // has retired. Its response keeps the opcode, slot and tag correlated.
    pub(crate) const RETIRED_ACK_FLAG: u8 = 0x80;

    pub(crate) fn negotiated(conn: Connection, enabled: bool) -> (Option<Self>, Option<Feedback>) {
        if !enabled {
            return (None, None);
        }
        let (tx, feedback) = mpsc::channel(16);
        let live = Arc::new(AtomicBool::new(true));
        (
            Some(Self {
                conn,
                live: live.clone(),
                lifecycle: None,
                feedback,
                slots: [None; SLOTS],
                tags: [0; SLOTS],
            }),
            Some(Feedback { live, tx }),
        )
    }
    fn check(&self) -> Result<(), String> {
        if self.live.load(Ordering::Acquire) && self.conn.close_reason().is_none() {
            Ok(())
        } else {
            Err("gamepad session is inactive".into())
        }
    }
    async fn command(&mut self, bytes: &[u8]) -> Result<CommandStatus, String> {
        self.check()?;
        // A cancelled or partial command poisons this reliable stream. Never
        // append another record to a stream with an unknown framing boundary.
        let mut stream = self.lifecycle.take();
        let initial = stream.is_none();
        let result = timeout(Duration::from_millis(1000), async {
            if initial {
                if self.tags != [0; SLOTS] {
                    return Err("gamepad stream was interrupted".to_string());
                }
                let (mut tx, rx) = self.conn.open_bi().await.map_err(|e| e.to_string())?;
                tx.write_all(&[STREAM_MAGIC])
                    .await
                    .map_err(|e| e.to_string())?;
                stream = Some((tx, rx));
            }
            self.check()?;
            let (tx, rx) = stream.as_mut().unwrap();
            tx.write_all(bytes).await.map_err(|e| e.to_string())?;
            let mut ack = [0; 3];
            rx.read_exact(&mut ack).await.map_err(|e| e.to_string())?;
            let mut retired = [bytes[0], bytes[1], bytes[2]];
            retired[0] |= Self::RETIRED_ACK_FLAG;
            let status = if ack == bytes[..3] {
                CommandStatus::Applied
            } else if ack == retired {
                CommandStatus::Retired
            } else {
                return Err("gamepad command rejected".into());
            };
            self.check()?;
            Ok(status)
        })
        .await;
        match result {
            Ok(Ok(status)) => {
                self.lifecycle = stream;
                Ok(status)
            }
            err => {
                self.live.store(false, Ordering::Release);
                err.unwrap_or_else(|_| Err("gamepad command timeout".into()))
            }
        }
    }
    pub async fn arrive(
        &mut self,
        slot: u8,
        kind: GamepadKind,
        capabilities: u16,
    ) -> Result<(), String> {
        let i = slot as usize;
        if i >= SLOTS || self.slots[i].is_some() {
            return Err("invalid or occupied slot".into());
        }
        let tag = self.tags[i]
            .checked_add(1)
            .ok_or("reconnect to reuse exhausted slot")?;
        let arrival = GamepadArrival {
            slot,
            kind,
            capabilities,
            tag,
        };
        if self
            .command(&arrival.encode().ok_or("invalid arrival")?)
            .await?
            != CommandStatus::Applied
        {
            return Err("gamepad arrival was rejected".into());
        }
        self.tags[i] = tag;
        self.slots[i] = Some((arrival, None));
        Ok(())
    }
    pub fn send(&mut self, mut state: GamepadState) -> Result<(), String> {
        self.check()?;
        if self.lifecycle.is_none() {
            return Err("no active gamepad stream".into());
        }
        let (arrival, prev) = self
            .slots
            .get_mut(state.slot as usize)
            .and_then(Option::as_mut)
            .ok_or("unknown gamepad")?;
        if prev.is_some_and(|p| !state.after(p.seq)) {
            return Err("stale gamepad state".into());
        }
        state.flags = arrival.tag;
        let data = state.datagram().ok_or("invalid gamepad state")?;
        self.conn.send_datagram(data).map_err(|e| e.to_string())?;
        *prev = Some(state);
        Ok(())
    }
    /// The foreground input owner refreshes each attached slot every 500 ms.
    /// Reliable snapshots repair a lost final release even at rest. If polling
    /// stops, the host watchdog removes the device.
    pub async fn refresh(&mut self, slot: u8) -> Result<(), String> {
        let &(arrival, last) = self
            .slots
            .get(slot as usize)
            .and_then(Option::as_ref)
            .ok_or("unknown gamepad")?;
        let mut b = vec![REFRESH, slot, arrival.tag, u8::from(last.is_some())];
        if let Some(s) = last {
            b.extend_from_slice(&s.encode().ok_or("invalid state")?);
        }
        if self.command(&b).await? == CommandStatus::Retired {
            self.slots[usize::from(slot)] = None;
            return Err("gamepad slot expired; attach it again".into());
        }
        Ok(())
    }
    pub async fn disconnect(&mut self, slot: u8) -> Result<(), String> {
        let &(a, _) = self
            .slots
            .get(slot as usize)
            .and_then(Option::as_ref)
            .ok_or("unknown gamepad")?;
        let b = GamepadDisconnect { slot, tag: a.tag }
            .encode()
            .ok_or("invalid slot")?;
        self.command(&b).await?;
        self.slots[slot as usize] = None;
        Ok(())
    }
    /// Bounded wait. Consumers must stop the motors on timeout or withdrawal.
    pub async fn rumble(&mut self) -> Option<GamepadRumble> {
        timeout(Duration::from_millis(500), async {
            while let Some(r) = self.feedback.recv().await {
                self.check().ok()?;
                if self.slots[r.slot as usize]
                    .is_some_and(|(a, _)| a.tag == r.tag && r.supported(a.capabilities))
                {
                    return Some(r);
                }
            }
            None
        })
        .await
        .ok()
        .flatten()
    }
}
impl Drop for GamepadClient {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
        if let Some((mut tx, _)) = self.lifecycle.take() {
            let _ = tx.finish();
        }
    }
}
