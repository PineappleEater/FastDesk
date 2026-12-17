//! Windows virtual gamepad backend (direct signed `ViGEmBus` kernel IOCTL integration
//! supporting Xbox 360 XUSB & DualShock 4 targets + force-feedback rumble) and synthetic
//! in-memory test backend.

use fastdesk_core_proto::gamepad::{
    mapping::buttons, GamepadArrival, GamepadKind, GamepadRumble, GamepadState,
    VirtualGamepadBackend, MOTORS, SLOTS,
};
use std::ffi::c_void;
use std::io;
use std::mem;
use std::ptr;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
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

// ============================================================================
// Direct Signed ViGEmBus Kernel Driver Backend (zero ViGEmClient.dll needed)
// ============================================================================

const VIGEM_COMMON_VERSION: u32 = 0x0001;
const FILE_DEVICE_BUSENUM: u32 = 0x0000_002A;
const METHOD_BUFFERED: u32 = 0;
const FILE_READ_DATA: u32 = 1;
const FILE_WRITE_DATA: u32 = 2;

const fn ctl_code(device_type: u32, function: u32, method: u32, access: u32) -> u32 {
    (device_type << 16) | (access << 14) | (function << 2) | method
}

const IOCTL_VIGEM_BASE: u32 = 0x801;
const IOCTL_VIGEM_PLUGIN_TARGET: u32 = ctl_code(
    FILE_DEVICE_BUSENUM,
    IOCTL_VIGEM_BASE,
    METHOD_BUFFERED,
    FILE_WRITE_DATA,
);
const IOCTL_VIGEM_UNPLUG_TARGET: u32 = ctl_code(
    FILE_DEVICE_BUSENUM,
    IOCTL_VIGEM_BASE + 1,
    METHOD_BUFFERED,
    FILE_WRITE_DATA,
);
const IOCTL_VIGEM_CHECK_VERSION: u32 = ctl_code(
    FILE_DEVICE_BUSENUM,
    IOCTL_VIGEM_BASE + 2,
    METHOD_BUFFERED,
    FILE_WRITE_DATA,
);
const IOCTL_VIGEM_WAIT_DEVICE_READY: u32 = ctl_code(
    FILE_DEVICE_BUSENUM,
    IOCTL_VIGEM_BASE + 3,
    METHOD_BUFFERED,
    FILE_WRITE_DATA,
);
const IOCTL_XUSB_REQUEST_NOTIFICATION: u32 = ctl_code(
    FILE_DEVICE_BUSENUM,
    IOCTL_VIGEM_BASE + 0x200,
    METHOD_BUFFERED,
    FILE_WRITE_DATA | FILE_READ_DATA,
);
const IOCTL_XUSB_SUBMIT_REPORT: u32 = ctl_code(
    FILE_DEVICE_BUSENUM,
    IOCTL_VIGEM_BASE + 0x201,
    METHOD_BUFFERED,
    FILE_WRITE_DATA,
);
const IOCTL_DS4_SUBMIT_REPORT: u32 = ctl_code(
    FILE_DEVICE_BUSENUM,
    IOCTL_VIGEM_BASE + 0x202,
    METHOD_BUFFERED,
    FILE_WRITE_DATA,
);

const VIGEM_TARGET_XBOX360_WIRED: i32 = 0;
const VIGEM_TARGET_DS4_WIRED: i32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct XusbReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ds4Report {
    pub lx: u8,
    pub ly: u8,
    pub rx: u8,
    pub ry: u8,
    pub buttons: u16,
    pub special: u8,
    pub trigger_l: u8,
    pub trigger_r: u8,
}

impl Default for Ds4Report {
    fn default() -> Self {
        Self {
            lx: 0x80,
            ly: 0x80,
            rx: 0x80,
            ry: 0x80,
            buttons: 0x0008, // DS4_BUTTON_DPAD_NONE
            special: 0,
            trigger_l: 0,
            trigger_r: 0,
        }
    }
}

/// Convert SDL-normalized FastDesk `GamepadState` (up/left negative) to XInput `XUSB_REPORT`
/// (up/right positive).
pub fn state_to_xusb_report(s: &GamepadState) -> XusbReport {
    // Core button bits 0..=10 and 12..=15 match XUSB_BUTTON bit-for-bit; bit 11 is DS4 touchpad.
    let xusb_mask: u32 = 0xF7FF;
    XusbReport {
        buttons: (s.buttons & xusb_mask) as u16,
        left_trigger: s.left_trigger,
        right_trigger: s.right_trigger,
        lx: s.lx,
        ly: s.ly.saturating_neg(),
        rx: s.rx,
        ry: s.ry.saturating_neg(),
    }
}

/// Convert SDL-normalized FastDesk `GamepadState` to DualShock 4 HID report.
pub fn state_to_ds4_report(s: &GamepadState) -> Ds4Report {
    let scale_u8 = |v: i16| (((i32::from(v) + 32_768) >> 8).clamp(0, 255)) as u8;
    let up = s.buttons & buttons::DPAD_UP != 0;
    let down = s.buttons & buttons::DPAD_DOWN != 0;
    let left = s.buttons & buttons::DPAD_LEFT != 0;
    let right = s.buttons & buttons::DPAD_RIGHT != 0;
    let dpad: u16 = match (up, down, left, right) {
        (true, false, false, true) => 1,  // NE
        (false, false, false, true) => 2, // E
        (false, true, false, true) => 3,  // SE
        (false, true, false, false) => 4, // S
        (false, true, true, false) => 5,  // SW
        (false, false, true, false) => 6, // W
        (true, false, true, false) => 7,  // NW
        (true, false, false, false) => 0, // N
        _ => 8,                           // None
    };
    let mut b: u16 = dpad;
    if s.buttons & buttons::X != 0 {
        b |= 1 << 4; // Square
    }
    if s.buttons & buttons::A != 0 {
        b |= 1 << 5; // Cross
    }
    if s.buttons & buttons::B != 0 {
        b |= 1 << 6; // Circle
    }
    if s.buttons & buttons::Y != 0 {
        b |= 1 << 7; // Triangle
    }
    if s.buttons & buttons::LEFT_SHOULDER != 0 {
        b |= 1 << 8;
    }
    if s.buttons & buttons::RIGHT_SHOULDER != 0 {
        b |= 1 << 9;
    }
    if s.left_trigger > 12 {
        b |= 1 << 10;
    }
    if s.right_trigger > 12 {
        b |= 1 << 11;
    }
    if s.buttons & buttons::BACK != 0 || s.buttons & buttons::SHARE != 0 {
        b |= 1 << 12; // Share
    }
    if s.buttons & buttons::START != 0 {
        b |= 1 << 13; // Options
    }
    if s.buttons & buttons::LEFT_STICK != 0 {
        b |= 1 << 14;
    }
    if s.buttons & buttons::RIGHT_STICK != 0 {
        b |= 1 << 15;
    }
    let mut special: u8 = 0;
    if s.buttons & buttons::GUIDE != 0 {
        special |= 1 << 0; // PS
    }
    if s.buttons & buttons::TOUCHPAD != 0 {
        special |= 1 << 1;
    }

    Ds4Report {
        lx: scale_u8(s.lx),
        ly: scale_u8(s.ly),
        rx: scale_u8(s.rx),
        ry: scale_u8(s.ry),
        buttons: b,
        special,
        trigger_l: s.left_trigger,
        trigger_r: s.right_trigger,
    }
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const GUID_DEVINTERFACE_BUSENUM_VIGEM: Guid = Guid {
    data1: 0x96E4_2B22,
    data2: 0xF5E9,
    data3: 0x42F8,
    data4: [0xB0, 0x43, 0xED, 0x0F, 0x93, 0x2F, 0x01, 0x4F],
};

#[repr(C)]
struct SpDeviceInterfaceData {
    cb_size: u32,
    interface_class_guid: Guid,
    flags: u32,
    reserved: usize,
}

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    h_event: *mut c_void,
}

#[repr(C)]
struct VigemCheckVersion {
    size: u32,
    version: u32,
}

#[repr(C)]
struct VigemPluginTarget {
    size: u32,
    serial_no: u32,
    target_type: i32,
    vendor_id: u16,
    product_id: u16,
}

#[repr(C)]
struct VigemSerialReq {
    size: u32,
    serial_no: u32,
}

#[repr(C)]
struct XusbSubmitReport {
    size: u32,
    serial_no: u32,
    report: XusbReport,
}

#[repr(C)]
struct Ds4SubmitReport {
    size: u32,
    serial_no: u32,
    report: Ds4Report,
}

#[repr(C)]
struct XusbRequestNotification {
    size: u32,
    serial_no: u32,
    large_motor: u8,
    small_motor: u8,
    led_number: u8,
}

struct WinHandle(*mut c_void);
unsafe impl Send for WinHandle {}
unsafe impl Sync for WinHandle {}

impl Drop for WinHandle {
    fn drop(&mut self) {
        const INVALID: isize = -1;
        if !self.0.is_null() && (self.0 as isize) != INVALID {
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn vigem_ioctl_sync<T>(bus: *mut c_void, code: u32, payload: &mut T) -> Result<(), String> {
    let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if event.is_null() {
        return Err(format!(
            "CreateEventW failed: {}",
            io::Error::last_os_error()
        ));
    }
    let _ev_guard = WinHandle(event);
    let mut ov = Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        h_event: event,
    };
    let mut transferred = 0u32;
    let size = mem::size_of::<T>() as u32;
    let ptr_any = (payload as *mut T).cast::<c_void>();
    let ok = unsafe {
        DeviceIoControl(
            bus,
            code,
            ptr_any,
            size,
            ptr_any,
            size,
            &mut transferred,
            &mut ov,
        )
    };
    if ok == 0 {
        let err = io::Error::last_os_error();
        const ERROR_IO_PENDING: i32 = 997;
        if err.raw_os_error() != Some(ERROR_IO_PENDING) {
            return Err(format!("ViGEmBus IOCTL 0x{code:08x} failed: {err}"));
        }
        if unsafe { GetOverlappedResult(bus, &ov, &mut transferred, 1) } == 0 {
            return Err(format!(
                "ViGEmBus overlapped IOCTL 0x{code:08x} failed: {}",
                io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

fn open_vigembus_device() -> Result<Arc<WinHandle>, String> {
    const DIGCF_PRESENT: u32 = 0x0002;
    const DIGCF_DEVICEINTERFACE: u32 = 0x0010;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x0080;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    const INVALID_HANDLE: isize = -1;

    let dev_info = unsafe {
        SetupDiGetClassDevsW(
            &GUID_DEVINTERFACE_BUSENUM_VIGEM,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if dev_info.is_null() || (dev_info as isize) == INVALID_HANDLE {
        return Err("ViGEmBus device class not present".into());
    }
    struct DevInfoGuard(*mut c_void);
    impl Drop for DevInfoGuard {
        fn drop(&mut self) {
            unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }
    let _guard = DevInfoGuard(dev_info);

    let mut index = 0u32;
    loop {
        let mut if_data = SpDeviceInterfaceData {
            cb_size: mem::size_of::<SpDeviceInterfaceData>() as u32,
            interface_class_guid: GUID_DEVINTERFACE_BUSENUM_VIGEM,
            flags: 0,
            reserved: 0,
        };
        if unsafe {
            SetupDiEnumDeviceInterfaces(
                dev_info,
                ptr::null(),
                &GUID_DEVINTERFACE_BUSENUM_VIGEM,
                index,
                &mut if_data,
            )
        } == 0
        {
            break;
        }
        index += 1;

        let mut required = 0u32;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &if_data,
                ptr::null_mut(),
                0,
                &mut required,
                ptr::null_mut(),
            )
        };
        if required < 8 || required > 4096 {
            continue;
        }
        let mut detail_buf = vec![0u8; required as usize];
        // On 64-bit Windows SP_DEVICE_INTERFACE_DETAIL_DATA_W::cbSize == 8.
        let cb_size: u32 = if mem::size_of::<usize>() == 8 { 8 } else { 6 };
        detail_buf[..4].copy_from_slice(&cb_size.to_ne_bytes());
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &if_data,
                detail_buf.as_mut_ptr().cast::<c_void>(),
                required,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        } == 0
        {
            continue;
        }
        let path_ptr = unsafe { detail_buf.as_ptr().add(4).cast::<u16>() };
        let handle = unsafe {
            CreateFileW(
                path_ptr,
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
                ptr::null_mut(),
            )
        };
        if handle.is_null() || (handle as isize) == INVALID_HANDLE {
            continue;
        }
        let owned = Arc::new(WinHandle(handle));
        let mut ver = VigemCheckVersion {
            size: mem::size_of::<VigemCheckVersion>() as u32,
            version: VIGEM_COMMON_VERSION,
        };
        if vigem_ioctl_sync(owned.0, IOCTL_VIGEM_CHECK_VERSION, &mut ver).is_ok() {
            return Ok(owned);
        }
    }
    Err("No compatible ViGEmBus v1.17+ device interface found".into())
}

struct VigemSlot {
    arrival: GamepadArrival,
    serial_no: u32,
    is_ds4: bool,
    stop_notify: Arc<AtomicBool>,
    notify_thread: Option<JoinHandle<()>>,
}

/// Production Windows virtual gamepad backend backed by the signed `ViGEmBus` kernel driver.
pub struct WinVirtualGamepadBackend {
    bus: Arc<WinHandle>,
    slots: [Option<VigemSlot>; SLOTS],
    rumbles: Arc<Mutex<[Option<GamepadRumble>; SLOTS]>>,
    next_feedback_slot: usize,
}

impl WinVirtualGamepadBackend {
    pub fn open() -> Result<Self, String> {
        if !matches!(vigembus_status(), Ok(VigembusStatus::Running)) {
            return Err("ViGEmBus service is not running".into());
        }
        let bus = open_vigembus_device()?;
        Ok(Self {
            bus,
            slots: std::array::from_fn(|_| None),
            rumbles: Arc::new(Mutex::new([None; SLOTS])),
            next_feedback_slot: 0,
        })
    }

    fn submit_state(&self, entry: &VigemSlot, state: &GamepadState) -> Result<(), String> {
        if entry.is_ds4 {
            let mut req = Ds4SubmitReport {
                size: mem::size_of::<Ds4SubmitReport>() as u32,
                serial_no: entry.serial_no,
                report: state_to_ds4_report(state),
            };
            vigem_ioctl_sync(self.bus.0, IOCTL_DS4_SUBMIT_REPORT, &mut req)
        } else {
            let mut req = XusbSubmitReport {
                size: mem::size_of::<XusbSubmitReport>() as u32,
                serial_no: entry.serial_no,
                report: state_to_xusb_report(state),
            };
            vigem_ioctl_sync(self.bus.0, IOCTL_XUSB_SUBMIT_REPORT, &mut req)
        }
    }

    fn unplug_entry(&mut self, slot_idx: usize) {
        let Some(mut entry) = self.slots[slot_idx].take() else {
            return;
        };
        entry.stop_notify.store(true, Ordering::Release);
        if let Ok(mut r) = self.rumbles.lock() {
            r[slot_idx] = None;
        }
        let neutral = GamepadState {
            slot: entry.arrival.slot,
            flags: entry.arrival.tag,
            ..Default::default()
        };
        let _ = self.submit_state(&entry, &neutral);
        let mut unplug = VigemSerialReq {
            size: mem::size_of::<VigemSerialReq>() as u32,
            serial_no: entry.serial_no,
        };
        let _ = vigem_ioctl_sync(self.bus.0, IOCTL_VIGEM_UNPLUG_TARGET, &mut unplug);
        if let Some(t) = entry.notify_thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for WinVirtualGamepadBackend {
    fn drop(&mut self) {
        for idx in 0..SLOTS {
            self.unplug_entry(idx);
        }
    }
}

impl VirtualGamepadBackend for WinVirtualGamepadBackend {
    fn arrive(&mut self, arrival: GamepadArrival) -> Result<(), String> {
        arrival.encode().ok_or("invalid gamepad arrival")?;
        let idx = usize::from(arrival.slot);
        if self.slots[idx].is_some() {
            return Err("gamepad slot is already occupied".into());
        }
        let serial_no = u32::from(arrival.slot) + 1;
        let is_ds4 = matches!(
            arrival.kind,
            GamepadKind::DualShock4 | GamepadKind::DualSense
        );
        let mut plug = VigemPluginTarget {
            size: mem::size_of::<VigemPluginTarget>() as u32,
            serial_no,
            target_type: if is_ds4 {
                VIGEM_TARGET_DS4_WIRED
            } else {
                VIGEM_TARGET_XBOX360_WIRED
            },
            vendor_id: 0,
            product_id: 0,
        };
        vigem_ioctl_sync(self.bus.0, IOCTL_VIGEM_PLUGIN_TARGET, &mut plug)?;

        if !is_ds4 {
            let mut wait = VigemSerialReq {
                size: mem::size_of::<VigemSerialReq>() as u32,
                serial_no,
            };
            let _ = vigem_ioctl_sync(self.bus.0, IOCTL_VIGEM_WAIT_DEVICE_READY, &mut wait);
        }

        let stop_notify = Arc::new(AtomicBool::new(false));
        let notify_thread = if !is_ds4 && (arrival.capabilities & MOTORS != 0) {
            let bus_c = Arc::clone(&self.bus);
            let rumbles_c = Arc::clone(&self.rumbles);
            let stop_c = Arc::clone(&stop_notify);
            let slot = arrival.slot;
            let tag = arrival.tag;
            thread::Builder::new()
                .name(format!("fastdesk-vigem-rumble-{slot}"))
                .spawn(move || {
                    const WAIT_OBJECT_0: u32 = 0;
                    const WAIT_TIMEOUT: u32 = 258;
                    const ERROR_IO_PENDING: i32 = 997;
                    let ev = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
                    if ev.is_null() {
                        return;
                    }
                    let _ev_guard = WinHandle(ev);
                    while !stop_c.load(Ordering::Acquire) {
                        let _ = unsafe { ResetEvent(ev) };
                        let mut req = XusbRequestNotification {
                            size: mem::size_of::<XusbRequestNotification>() as u32,
                            serial_no,
                            large_motor: 0,
                            small_motor: 0,
                            led_number: 0,
                        };
                        let mut ov = Overlapped {
                            internal: 0,
                            internal_high: 0,
                            offset: 0,
                            offset_high: 0,
                            h_event: ev,
                        };
                        let mut transferred = 0u32;
                        let sz = mem::size_of::<XusbRequestNotification>() as u32;
                        let p = (&mut req as *mut XusbRequestNotification).cast::<c_void>();
                        let ok = unsafe {
                            DeviceIoControl(
                                bus_c.0,
                                IOCTL_XUSB_REQUEST_NOTIFICATION,
                                p,
                                sz,
                                p,
                                sz,
                                &mut transferred,
                                &mut ov,
                            )
                        };
                        let completed = if ok != 0 {
                            true
                        } else if io::Error::last_os_error().raw_os_error()
                            == Some(ERROR_IO_PENDING)
                        {
                            loop {
                                if stop_c.load(Ordering::Acquire) {
                                    unsafe { CancelIoEx(bus_c.0, &ov) };
                                    let _ = unsafe {
                                        GetOverlappedResult(bus_c.0, &ov, &mut transferred, 1)
                                    };
                                    return;
                                }
                                let w = unsafe { WaitForSingleObject(ev, 100) };
                                if w == WAIT_OBJECT_0 {
                                    break unsafe {
                                        GetOverlappedResult(bus_c.0, &ov, &mut transferred, 0) != 0
                                    };
                                } else if w != WAIT_TIMEOUT {
                                    return;
                                }
                            }
                        } else {
                            false
                        };
                        if !completed {
                            break;
                        }
                        if let Ok(mut guard) = rumbles_c.lock() {
                            guard[usize::from(slot)] = Some(GamepadRumble {
                                slot,
                                tag,
                                low: u16::from(req.large_motor) * 257,
                                high: u16::from(req.small_motor) * 257,
                                left_trigger: 0,
                                right_trigger: 0,
                            });
                        }
                    }
                })
                .ok()
        } else {
            None
        };

        let entry = VigemSlot {
            arrival,
            serial_no,
            is_ds4,
            stop_notify,
            notify_thread,
        };
        let neutral = GamepadState {
            slot: arrival.slot,
            flags: arrival.tag,
            ..Default::default()
        };
        let _ = self.submit_state(&entry, &neutral);
        self.slots[idx] = Some(entry);
        Ok(())
    }

    fn inject(&mut self, state: GamepadState) -> Result<(), String> {
        state.encode().ok_or("invalid gamepad state")?;
        let entry = self.slots[usize::from(state.slot)]
            .as_ref()
            .ok_or("gamepad slot is disconnected")?;
        if entry.arrival.tag != state.flags {
            return Err("gamepad state belongs to a previous slot incarnation".into());
        }
        self.submit_state(entry, &state)
    }

    fn unplug(&mut self, slot: u8) {
        if usize::from(slot) < SLOTS {
            self.unplug_entry(usize::from(slot));
        }
    }

    fn poll_rumble(&mut self) -> Option<GamepadRumble> {
        let mut rumbles = self.rumbles.lock().ok()?;
        for offset in 0..SLOTS {
            let index = (self.next_feedback_slot + offset) % SLOTS;
            if let Some(rumble) = rumbles[index].take() {
                if self.slots[index]
                    .as_ref()
                    .is_some_and(|s| s.arrival.tag == rumble.tag)
                {
                    self.next_feedback_slot = (index + 1) % SLOTS;
                    return Some(rumble);
                }
            }
        }
        None
    }
}

/// Open the production Windows virtual gamepad backend when `ViGEmBus` is running.
pub fn open_win_gamepad_backend() -> Option<Box<dyn VirtualGamepadBackend>> {
    if std::env::var_os("FASTDESK_DISABLE_GAMEPAD").is_some() {
        return None;
    }
    WinVirtualGamepadBackend::open()
        .ok()
        .map(|b| Box::new(b) as Box<dyn VirtualGamepadBackend>)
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

#[link(name = "setupapi")]
extern "system" {
    fn SetupDiGetClassDevsW(
        class_guid: *const Guid,
        enumerator: *const u16,
        hwnd_parent: *mut c_void,
        flags: u32,
    ) -> *mut c_void;
    fn SetupDiEnumDeviceInterfaces(
        device_info_set: *mut c_void,
        device_info_data: *const c_void,
        interface_class_guid: *const Guid,
        member_index: u32,
        device_interface_data: *mut SpDeviceInterfaceData,
    ) -> i32;
    fn SetupDiGetDeviceInterfaceDetailW(
        device_info_set: *mut c_void,
        device_interface_data: *const SpDeviceInterfaceData,
        device_interface_detail_data: *mut c_void,
        device_interface_detail_data_size: u32,
        required_size: *mut u32,
        device_info_data: *mut c_void,
    ) -> i32;
    fn SetupDiDestroyDeviceInfoList(device_info_set: *mut c_void) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateFileW(
        file_name: *const u16,
        desired_access: u32,
        share_mode: u32,
        security_attributes: *const c_void,
        creation_disposition: u32,
        flags_and_attributes: u32,
        template_file: *mut c_void,
    ) -> *mut c_void;
    fn DeviceIoControl(
        device: *mut c_void,
        io_control_code: u32,
        in_buffer: *const c_void,
        in_buffer_size: u32,
        out_buffer: *mut c_void,
        out_buffer_size: u32,
        bytes_returned: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn GetOverlappedResult(
        file: *mut c_void,
        overlapped: *const Overlapped,
        bytes_transferred: *mut u32,
        wait: i32,
    ) -> i32;
    fn CancelIoEx(file: *mut c_void, overlapped: *const Overlapped) -> i32;
    fn CreateEventW(
        attributes: *const c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn ResetEvent(event: *mut c_void) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn CloseHandle(object: *mut c_void) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xusb_and_ds4_reports_map_axes_buttons_and_extremes_accurately() {
        let state = GamepadState {
            slot: 0,
            flags: 1,
            seq: 1,
            buttons: buttons::DPAD_UP
                | buttons::DPAD_RIGHT
                | buttons::A
                | buttons::Y
                | buttons::GUIDE
                | buttons::TOUCHPAD,
            left_trigger: 64,
            right_trigger: 250,
            lx: -32_768,
            ly: -32_768, // SDL full up -> XInput +32767, DS4 0
            rx: 32_767,
            ry: 32_767, // SDL full down -> XInput -32767, DS4 255
            client_ts_ms: 42,
        };
        let xusb = state_to_xusb_report(&state);
        assert_eq!(xusb.ly, 32_767);
        assert_eq!(xusb.ry, -32_767);
        assert_eq!(xusb.lx, -32_768);
        assert_eq!(xusb.rx, 32_767);
        assert_eq!(xusb.left_trigger, 64);
        assert_eq!(xusb.right_trigger, 250);
        // TOUCHPAD (bit 11 = 0x0800) must be masked out for XUSB, while DPAD_UP/RIGHT/GUIDE/A/Y remain.
        assert_eq!(xusb.buttons, 0x9409);

        let ds4 = state_to_ds4_report(&state);
        assert_eq!(ds4.lx, 0);
        assert_eq!(ds4.ly, 0);
        assert_eq!(ds4.rx, 255);
        assert_eq!(ds4.ry, 255);
        assert_eq!(ds4.buttons & 0x0F, 1); // NE hat
        assert_ne!(ds4.buttons & (1 << 5), 0); // Cross (A)
        assert_ne!(ds4.buttons & (1 << 7), 0); // Triangle (Y)
        assert_eq!(ds4.special, 0b11); // PS + Touchpad
        assert_eq!(mem::size_of::<VigemPluginTarget>(), 16);
        assert_eq!(mem::size_of::<XusbSubmitReport>(), 20);
        assert_eq!(mem::size_of::<XusbRequestNotification>(), 12);
    }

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

    #[test]
    #[ignore = "requires live signed ViGEmBus kernel driver and Windows xinput1_4.dll"]
    fn verify_live_vigembus_xinput_closed_loop() {
        use std::time::Duration;

        #[repr(C)]
        #[derive(Clone, Copy, Default, Debug)]
        struct XinputGamepad {
            buttons: u16,
            left_trigger: u8,
            right_trigger: u8,
            thumb_lx: i16,
            thumb_ly: i16,
            thumb_rx: i16,
            thumb_ry: i16,
        }

        #[repr(C)]
        #[derive(Clone, Copy, Default, Debug)]
        struct XinputState {
            packet_number: u32,
            gamepad: XinputGamepad,
        }

        #[repr(C)]
        #[derive(Clone, Copy, Default, Debug)]
        struct XinputVibration {
            left_motor_speed: u16,
            right_motor_speed: u16,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn LoadLibraryA(name: *const u8) -> *mut c_void;
            fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *const c_void;
        }

        type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XinputState) -> u32;
        type XInputSetStateFn = unsafe extern "system" fn(u32, *const XinputVibration) -> u32;
        const ERROR_SUCCESS: u32 = 0;
        const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;

        let xinput = unsafe { LoadLibraryA(b"xinput1_4.dll\0".as_ptr()) };
        assert!(!xinput.is_null(), "Failed to load xinput1_4.dll");
        let get_ptr = unsafe { GetProcAddress(xinput, b"XInputGetState\0".as_ptr()) };
        let set_ptr = unsafe { GetProcAddress(xinput, b"XInputSetState\0".as_ptr()) };
        assert!(
            !get_ptr.is_null() && !set_ptr.is_null(),
            "Missing XInput exports"
        );
        let xinput_get: XInputGetStateFn = unsafe { mem::transmute(get_ptr) };
        let xinput_set: XInputSetStateFn = unsafe { mem::transmute(set_ptr) };

        let mut pre_connected = [false; 4];
        for (u, slot_flag) in pre_connected.iter_mut().enumerate() {
            let mut st = XinputState::default();
            *slot_flag = unsafe { xinput_get(u as u32, &mut st) } == ERROR_SUCCESS;
        }

        let mut backend =
            WinVirtualGamepadBackend::open().expect("open live ViGEmBus kernel backend");
        let t_arrive = Instant::now();
        backend
            .arrive(GamepadArrival {
                slot: 0,
                tag: 1,
                kind: GamepadKind::Xbox360,
                capabilities: MOTORS,
            })
            .expect("plug virtual Xbox 360 target");

        let mut user_idx = None;
        let deadline = Instant::now() + Duration::from_millis(800);
        while Instant::now() < deadline {
            for (u, was_conn) in pre_connected.iter().copied().enumerate() {
                if !was_conn {
                    let mut st = XinputState::default();
                    if unsafe { xinput_get(u as u32, &mut st) } == ERROR_SUCCESS {
                        user_idx = Some(u as u32);
                        break;
                    }
                }
            }
            if user_idx.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let u = user_idx.expect("XInput did not observe newly arrived ViGEmBus Xbox 360 slot");
        let arrive_ms = t_arrive.elapsed().as_secs_f64() * 1000.0;

        let vectors = [
            (
                1u16,
                buttons::A | buttons::DPAD_UP,
                64u8,
                200u8,
                -24_000i16,
                -30_000i16,
                18_500i16,
                29_000i16,
            ),
            (
                2u16,
                buttons::B | buttons::X | buttons::LEFT_SHOULDER,
                180u8,
                32u8,
                15_000i16,
                12_000i16,
                -22_000i16,
                -16_000i16,
            ),
            (
                3u16,
                buttons::Y | buttons::RIGHT_SHOULDER | buttons::START,
                0u8,
                255u8,
                -32_768i16,
                -32_768i16,
                32_767i16,
                32_767i16,
            ),
            (4u16, 0u32, 0u8, 0u8, 0i16, 0i16, 0i16, 0i16),
        ];

        for (seq, btns, lt, rt, lx, ly, rx, ry) in vectors {
            let injected = GamepadState {
                slot: 0,
                flags: 1,
                seq,
                buttons: btns,
                left_trigger: lt,
                right_trigger: rt,
                lx,
                ly,
                rx,
                ry,
                client_ts_ms: u32::from(seq) * 10,
            };
            let expected_xusb = state_to_xusb_report(&injected);
            backend.inject(injected).expect("inject XUSB report");

            let mut matched = false;
            for _ in 0..20 {
                let mut st = XinputState::default();
                if unsafe { xinput_get(u, &mut st) } == ERROR_SUCCESS
                    && st.gamepad.buttons == expected_xusb.buttons
                    && st.gamepad.left_trigger == expected_xusb.left_trigger
                    && st.gamepad.right_trigger == expected_xusb.right_trigger
                    && st.gamepad.thumb_lx == expected_xusb.lx
                    && st.gamepad.thumb_ly == expected_xusb.ly
                    && st.gamepad.thumb_rx == expected_xusb.rx
                    && st.gamepad.thumb_ry == expected_xusb.ry
                {
                    matched = true;
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
            assert!(matched, "XInputGetState mismatch on vector seq={seq}");
        }

        // Verify bidirectional rumble notification from XInputSetState -> ViGEmBus -> poll_rumble()
        let vib = XinputVibration {
            left_motor_speed: 0xA0A0,
            right_motor_speed: 0x5050,
        };
        assert_eq!(unsafe { xinput_set(u, &vib) }, ERROR_SUCCESS);
        let mut observed_rumble = None;
        for _ in 0..40 {
            if let Some(r) = backend.poll_rumble() {
                if r.low > 0 || r.high > 0 {
                    observed_rumble = Some(r);
                    break;
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        let rumble = observed_rumble.expect("Did not receive rumble notification from ViGEmBus");
        assert_eq!(rumble.slot, 0);
        assert_eq!(rumble.tag, 1);
        assert_eq!(rumble.low, 0xA0A0);
        assert_eq!(rumble.high, 0x5050);

        let t_unplug = Instant::now();
        backend.unplug(0);
        let mut disconnected = false;
        while t_unplug.elapsed() < Duration::from_millis(500) {
            let mut st = XinputState::default();
            if unsafe { xinput_get(u, &mut st) } == ERROR_DEVICE_NOT_CONNECTED {
                disconnected = true;
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        let unplug_ms = t_unplug.elapsed().as_secs_f64() * 1000.0;
        assert!(disconnected, "XInput slot {u} did not disconnect on unplug");
        assert!(
            unplug_ms < 100.0,
            "Unplug exceeded 100 ms target: {unplug_ms:.2} ms"
        );
        println!(
            "[VIGEM_LIVE_RESULT] xinput_slot={u} arrive_ms={arrive_ms:.2} state_vectors=4/4 rumble_low=0x{:04X} rumble_high=0x{:04X} unplug_ms={unplug_ms:.2}",
            rumble.low, rumble.high
        );
    }
}
