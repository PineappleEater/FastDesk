//! Windows user-mode gamepad transport test backend and ViGEmBus status probe.
//! Production Windows gamepad support requires a signed WinUHid integration.

use fastdesk_core_proto::gamepad::{
    GamepadArrival, GamepadRumble, GamepadState, VirtualGamepadBackend, SLOTS,
};
use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GamepadEvent {
    Arrived(GamepadArrival),
    State(GamepadState),
    Unplugged(u8),
}

#[derive(Clone, Copy, Debug)]
pub struct ObservedGamepadEvent {
    pub at: Instant,
    pub event: GamepadEvent,
}

#[derive(Clone, Copy)]
struct Slot {
    arrival: GamepadArrival,
    state: GamepadState,
    pending_rumble: Option<GamepadRumble>,
}

type Slots = Arc<Mutex<[Option<Slot>; SLOTS]>>;

/// A gamepad backend for synthetic testing. Devices and reports live in memory.
pub struct MemoryGamepadBackend {
    slots: Slots,
    observe: Box<dyn Fn(ObservedGamepadEvent) + Send>,
    next_feedback_slot: usize,
}

#[derive(Clone)]
pub struct MemoryGamepadProbe {
    slots: Slots,
}

impl MemoryGamepadBackend {
    /// The observer runs inline after each successful state change, outside the
    /// backend lock. It should return promptly.
    pub fn new(
        observe: impl Fn(ObservedGamepadEvent) + Send + 'static,
    ) -> (Self, MemoryGamepadProbe) {
        let slots = Arc::new(Mutex::new([None; SLOTS]));
        (
            Self {
                slots: slots.clone(),
                observe: Box::new(observe),
                next_feedback_slot: 0,
            },
            MemoryGamepadProbe { slots },
        )
    }

    fn emit(&self, event: GamepadEvent) {
        (self.observe)(ObservedGamepadEvent {
            at: Instant::now(),
            event,
        });
    }
}

impl VirtualGamepadBackend for MemoryGamepadBackend {
    fn arrive(&mut self, arrival: GamepadArrival) -> Result<(), String> {
        arrival.encode().ok_or("invalid gamepad arrival")?;
        {
            let mut slots = self.slots.lock().map_err(|_| "gamepad slots unavailable")?;
            let slot = &mut slots[usize::from(arrival.slot)];
            if slot.is_some() {
                return Err("gamepad slot is already occupied".into());
            }
            *slot = Some(Slot {
                arrival,
                state: GamepadState {
                    slot: arrival.slot,
                    flags: arrival.tag,
                    ..Default::default()
                },
                pending_rumble: None,
            });
        }
        self.emit(GamepadEvent::Arrived(arrival));
        Ok(())
    }

    fn inject(&mut self, state: GamepadState) -> Result<(), String> {
        state.encode().ok_or("invalid gamepad state")?;
        {
            let mut slots = self.slots.lock().map_err(|_| "gamepad slots unavailable")?;
            let slot = slots[usize::from(state.slot)]
                .as_mut()
                .ok_or("gamepad slot is disconnected")?;
            if slot.arrival.tag != state.flags {
                return Err("gamepad state belongs to a previous slot incarnation".into());
            }
            slot.state = state;
        }
        self.emit(GamepadEvent::State(state));
        Ok(())
    }

    fn unplug(&mut self, slot: u8) {
        let unplugged = self.slots.lock().ok().is_some_and(|mut slots| {
            slots
                .get_mut(usize::from(slot))
                .and_then(Option::take)
                .is_some()
        });
        if unplugged {
            self.emit(GamepadEvent::Unplugged(slot));
        }
    }

    fn poll_rumble(&mut self) -> Option<GamepadRumble> {
        let mut slots = self.slots.lock().ok()?;
        for offset in 0..SLOTS {
            let index = (self.next_feedback_slot + offset) % SLOTS;
            if let Some(rumble) = slots[index]
                .as_mut()
                .and_then(|slot| slot.pending_rumble.take())
            {
                self.next_feedback_slot = (index + 1) % SLOTS;
                return Some(rumble);
            }
        }
        None
    }
}

impl MemoryGamepadProbe {
    pub fn state(&self, slot: u8) -> Option<GamepadState> {
        self.slots
            .lock()
            .ok()?
            .get(usize::from(slot))?
            .as_ref()
            .map(|slot| slot.state)
    }

    /// Set the latest synthetic motor values for the active slot incarnation.
    pub fn request_rumble(&self, rumble: GamepadRumble) -> Result<(), String> {
        rumble.encode().ok_or("invalid gamepad rumble")?;
        let mut slots = self.slots.lock().map_err(|_| "gamepad slots unavailable")?;
        let slot = slots[usize::from(rumble.slot)]
            .as_mut()
            .ok_or("gamepad slot is disconnected")?;
        if rumble.tag != slot.arrival.tag {
            return Err("gamepad rumble belongs to a previous slot incarnation".into());
        }
        if !rumble.supported(slot.arrival.capabilities) {
            return Err("gamepad does not advertise the requested motors".into());
        }
        slot.pending_rumble = Some(rumble);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VigembusStatus {
    Missing,
    Stopped,
    StartPending,
    StopPending,
    Running,
    ContinuePending,
    PausePending,
    Paused,
    Other(u32),
}

/// Query the existing ViGEmBus driver service using read-only SCM access.
pub fn vigembus_status() -> io::Result<VigembusStatus> {
    const SC_MANAGER_CONNECT: u32 = 1;
    const SERVICE_QUERY_STATUS: u32 = 4;
    const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
    let name: Vec<u16> = "ViGEmBus\0".encode_utf16().collect();
    // Null machine and database names select the local services database.
    let manager = ServiceHandle::checked(unsafe {
        OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT)
    })?;
    // name points to a live NUL-terminated UTF-16 service name.
    let service = match ServiceHandle::checked(unsafe {
        OpenServiceW(manager.0, name.as_ptr(), SERVICE_QUERY_STATUS)
    }) {
        Ok(service) => service,
        Err(error) if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST) => {
            return Ok(VigembusStatus::Missing);
        }
        Err(error) => return Err(error),
    };
    let mut status = ServiceStatus::default();
    // service is an open SCM handle and status has the Win32 SERVICE_STATUS layout.
    if unsafe { QueryServiceStatus(service.0, &mut status) } == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(match status.current_state {
        1 => VigembusStatus::Stopped,
        2 => VigembusStatus::StartPending,
        3 => VigembusStatus::StopPending,
        4 => VigembusStatus::Running,
        5 => VigembusStatus::ContinuePending,
        6 => VigembusStatus::PausePending,
        7 => VigembusStatus::Paused,
        other => VigembusStatus::Other(other),
    })
}

struct ServiceHandle(*mut c_void);

impl ServiceHandle {
    fn checked(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(raw))
    }
}

impl Drop for ServiceHandle {
    fn drop(&mut self) {
        // checked constructs this owner only from a successful SCM call.
        unsafe { CloseServiceHandle(self.0) };
    }
}

#[repr(C)]
#[derive(Default)]
struct ServiceStatus {
    service_type: u32,
    current_state: u32,
    controls_accepted: u32,
    win32_exit_code: u32,
    service_specific_exit_code: u32,
    checkpoint: u32,
    wait_hint: u32,
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> *mut c_void;
    fn OpenServiceW(manager: *mut c_void, name: *const u16, access: u32) -> *mut c_void;
    fn QueryServiceStatus(service: *mut c_void, status: *mut ServiceStatus) -> i32;
    fn CloseServiceHandle(service: *mut c_void) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastdesk_core_proto::gamepad::{GamepadKind, MOTORS};

    #[test]
    fn memory_backend_owns_slot_incarnations_and_coalesces_rumble() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (mut backend, probe) = MemoryGamepadBackend::new(move |event| {
            tx.send(event.event).unwrap();
        });
        let first = GamepadArrival {
            slot: 0,
            tag: 1,
            kind: GamepadKind::DualSense,
            capabilities: MOTORS,
        };
        assert!(backend.arrive(first).is_ok());
        assert!(backend.arrive(first).is_err());
        assert_eq!(probe.state(0).unwrap().flags, 1);

        let active = GamepadState {
            slot: 0,
            flags: 1,
            seq: 7,
            lx: 12_345,
            ..Default::default()
        };
        let stale = GamepadState { flags: 2, ..active };
        assert!(backend.inject(stale).is_err());
        assert!(backend.inject(active).is_ok());
        assert_eq!(probe.state(0), Some(active));

        let rumble = GamepadRumble {
            slot: 0,
            tag: 1,
            low: 10,
            ..Default::default()
        };
        assert!(probe
            .request_rumble(GamepadRumble {
                left_trigger: 1,
                ..rumble
            })
            .is_err());
        assert!(probe.request_rumble(rumble).is_ok());
        let latest = GamepadRumble { low: 20, ..rumble };
        assert!(probe.request_rumble(latest).is_ok());
        assert_eq!(backend.poll_rumble(), Some(latest));
        assert_eq!(backend.poll_rumble(), None);

        assert!(probe.request_rumble(latest).is_ok());
        backend.unplug(0);
        backend.unplug(0);
        assert_eq!(backend.poll_rumble(), None);
        assert_eq!(probe.state(0), None);
        assert!(backend.inject(active).is_err());

        let second = GamepadArrival { tag: 2, ..first };
        assert!(backend.arrive(second).is_ok());
        assert!(backend.inject(active).is_err());
        assert!(probe.request_rumble(latest).is_err());
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [
                GamepadEvent::Arrived(first),
                GamepadEvent::State(active),
                GamepadEvent::Unplugged(0),
                GamepadEvent::Arrived(second),
            ]
        );
    }
}
