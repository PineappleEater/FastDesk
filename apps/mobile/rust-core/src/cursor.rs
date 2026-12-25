//! The mouse of the computer, drawn by this device. A mouse inside the picture trails the finger by
//! a whole round trip, while the enlarged picture that follows it would move at once. Here both use
//! the same position: this device decides where the mouse goes and tells the computer.
//!
//! The computer still has the last word. When the finger rests, its report counts, as soon as it
//! includes everything sent before: a slow network can deliver one seconds late. When the computer
//! moves the mouse itself meanwhile, or hides it as games do, it gets plain relative motion again.

use crate::touch::MoonlightInputEvent;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorPlace {
    Shown,
    Hidden,
    Elsewhere,
    InPicture,
}

/// The finger rests.
const SETTLE: Duration = Duration::from_millis(150);
/// A motion that got lost on the way would never be reported.
const GIVE_UP: Duration = Duration::from_secs(8);
/// How far from the way of the finger a report may be, as a part of the desktop.
const STRAY: f64 = 0.03;
const STRAYS: u8 = 4;
/// How long the finger has to rest before this device leads the mouse again.
const YIELD: Duration = Duration::from_secs(3);

pub struct CursorShape {
    pub width: u16,
    pub height: u16,
    pub hot: (i16, i16),
    /// The width as a fraction of the desktop, 0 to 65535.
    pub span: u16,
    /// Premultiplied BGRA.
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Report {
    place: CursorPlace,
    at: (f64, f64),
    /// How many motions from here it includes.
    moves: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Drawn {
    /// It is in the picture. The position comes from the computer, or is a guess with an old version.
    InPicture = 0,
    Here = 1,
    /// Hidden by an app or on another display.
    Nowhere = 2,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorView {
    pub at: (f64, f64),
    pub drawn: Drawn,
    pub shape: u32,
}

pub struct Cursor {
    /// Fractions of the desktop.
    at: (f64, f64),
    /// None when the computer has a version that does not report it.
    place: Option<CursorPlace>,
    /// Such a computer says where the mouse is while asked to.
    watched: bool,
    shape: u32,
    shapes: HashMap<u32, CursorShape>,
    report: Option<Report>,
    /// Where this device put the mouse lately.
    trail: VecDeque<(Instant, (f64, f64))>,
    moved: Option<Instant>,
    /// Motions sent on this connection, and before this stroke.
    sent: u32,
    sent_before: u32,
    strays: u8,
    yielded: bool,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            at: (0.5, 0.5),
            place: None,
            watched: false,
            shape: 0,
            shapes: HashMap::new(),
            report: None,
            trail: VecDeque::new(),
            moved: None,
            sent: 0,
            sent_before: 0,
            strays: 0,
            yielded: false,
        }
    }
}

impl Cursor {
    fn moving(&self, now: Instant) -> bool {
        self.moved.is_some_and(|at| now.saturating_duration_since(at) < SETTLE)
    }

    /// When the report that waits counts. None while the computer still has motions to catch up with
    /// and may yet do so.
    fn due(&self) -> Option<Instant> {
        let (report, moved) = (self.report.as_ref()?, self.moved?);
        Some(moved + if after(report.moves, self.sent) { SETTLE } else { GIVE_UP })
    }

    /// This device says where the mouse goes, instead of by how much.
    pub fn leads(&self) -> bool {
        matches!(self.place, Some(CursorPlace::Shown | CursorPlace::Elsewhere)) && !self.yielded
    }

    /// Turns relative motion into places. `desktop` is its size in pixels.
    pub fn steer(&mut self, events: &[MoonlightInputEvent], desktop: (u32, u32), now: Instant) -> Vec<MoonlightInputEvent> {
        let (w, h) = (f64::from(desktop.0.max(1)), f64::from(desktop.1.max(1)));
        // The computer fits these sizes to its display, so they keep its shape.
        let fine = (32767.0 / w.max(h)).floor().max(1.0);
        events
            .iter()
            .map(|event| match *event {
                MoonlightInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
                    self.begin_stroke(now);
                    self.sent = self.sent.wrapping_add(1);
                    self.go((f64::from(x) / f64::from(ref_w.max(1)), f64::from(y) / f64::from(ref_h.max(1))), now);
                    *event
                }
                MoonlightInputEvent::MouseMoveRel { dx, dy } => {
                    self.begin_stroke(now);
                    self.sent = self.sent.wrapping_add(1);
                    let to = (self.at.0 + f64::from(dx) / w, self.at.1 + f64::from(dy) / h);
                    if !self.leads() {
                        self.moved = Some(now);
                        // Without reports, and while an app hides it, this is the best guess.
                        if self.place == Some(CursorPlace::Hidden) || (self.place.is_none() && !self.watched) {
                            self.go(to, now);
                        }
                        return *event;
                    }
                    self.place = Some(CursorPlace::Shown);
                    self.go(to, now);
                    MoonlightInputEvent::MouseMoveAbs {
                        x: (self.at.0 * w * fine).round() as i16,
                        y: (self.at.1 * h * fine).round() as i16,
                        ref_w: (w * fine) as i16,
                        ref_h: (h * fine) as i16,
                    }
                }
                _ => *event,
            })
            .collect()
    }

    fn begin_stroke(&mut self, now: Instant) {
        self.settle_down(now);
        if self.moving(now) {
            return;
        }
        if self.moved.is_none_or(|at| now.saturating_duration_since(at) > YIELD) {
            self.yielded = false;
        }
        self.sent_before = self.sent;
        self.strays = 0;
        self.trail.clear();
        self.trail.push_back((now, self.at));
    }

    fn go(&mut self, to: (f64, f64), now: Instant) {
        self.at = (to.0.clamp(0.0, 1.0), to.1.clamp(0.0, 1.0));
        self.moved = Some(now);
        self.trail.push_back((now, self.at));
        while self.trail.len() > 2 && now.saturating_duration_since(self.trail[1].0) > YIELD {
            self.trail.pop_front();
        }
    }

    /// What an older computer says while watched. Only it knows where its mouse is.
    pub fn watched_at(&mut self, at: (f64, f64)) {
        if self.place.is_none() {
            self.at = at;
        }
    }

    pub fn report(&mut self, place: CursorPlace, at: (f64, f64), shape: u32, moves: u32, now: Instant) {
        self.shape = shape;
        self.report = Some(Report { place, at, moves });
        let led = self.leads() && self.due().is_some_and(|due| now < due);
        match place {
            CursorPlace::Shown if led => {
                let started = after(moves, self.sent_before.wrapping_add(1));
                self.strays = if started && self.strayed(at) { self.strays + 1 } else { 0 };
                if self.strays >= STRAYS {
                    self.yielded = true;
                    self.strays = 0;
                    self.at = at;
                }
            }
            // On its way here because of this finger.
            CursorPlace::Elsewhere if led => {}
            CursorPlace::Shown if self.place == Some(CursorPlace::Hidden) && self.moving(now) => {
                // It comes back while the finger moves, as after typing. Continue from the guess, unless
                // the app put it somewhere else.
                if away(at, self.at) > 0.1 {
                    self.at = at;
                }
                self.place = Some(place);
                self.sent_before = self.sent;
                self.trail.clear();
                self.trail.push_back((now, self.at));
            }
            _ => self.adopt(),
        }
    }

    fn adopt(&mut self) {
        let Some(report) = self.report.take() else { return };
        // A guess goes on while the mouse is hidden.
        if report.place != CursorPlace::Hidden || self.place != Some(CursorPlace::Hidden) {
            self.at = report.at;
        }
        self.place = Some(report.place);
    }

    fn settle_down(&mut self, now: Instant) {
        if self.due().is_some_and(|due| now >= due) {
            self.adopt();
        }
    }

    fn strayed(&self, at: (f64, f64)) -> bool {
        let points = || self.trail.iter().map(|p| p.1);
        !points().any(|p| away(p, at) < STRAY)
            && !points().zip(points().skip(1)).any(|(a, b)| {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let long = dx * dx + dy * dy;
                let part = if long > 0.0 { ((at.0 - a.0) * dx + (at.1 - a.1) * dy) / long } else { 0.0 };
                let part = part.clamp(0.0, 1.0);
                away((a.0 + dx * part, a.1 + dy * part), at) < STRAY
            })
    }

    fn view(&mut self, now: Instant) -> CursorView {
        self.settle_down(now);
        let drawn = match self.place {
            None | Some(CursorPlace::InPicture) => Drawn::InPicture,
            Some(CursorPlace::Shown) => Drawn::Here,
            Some(CursorPlace::Hidden | CursorPlace::Elsewhere) => Drawn::Nowhere,
        };
        CursorView { at: self.at, drawn, shape: self.shape }
    }
}

/// Whether the count `a` has reached `b`. Both start again at 0 after a very long session.
fn after(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) < u32::MAX / 2
}

fn away(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

static CURSOR: Mutex<Option<(Cursor, u64)>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();

fn shared() -> MutexGuard<'static, Option<(Cursor, u64)>> {
    CURSOR.lock().unwrap_or_else(|e| e.into_inner())
}

fn change<T>(action: impl FnOnce(&mut Cursor) -> T) -> T {
    let mut guard = shared();
    let (cursor, count) = guard.get_or_insert_with(Default::default);
    let result = action(cursor);
    *count += 1;
    CHANGED.notify_all();
    result
}

/// A new connection. The place stays for a computer that cannot report it.
pub fn begin() {
    change(|cursor| *cursor = Cursor { at: cursor.at, ..Default::default() });
}

pub fn watch(enabled: bool) {
    change(|cursor| cursor.watched = enabled);
}

pub fn add_shape(id: u32, shape: CursorShape) {
    change(|cursor| {
        // An animation comes as one shape per step.
        if cursor.shapes.len() >= 256 {
            cursor.shapes.clear();
        }
        cursor.shapes.insert(id, shape);
    });
}

pub fn report(place: CursorPlace, at: (f64, f64), shape: u32, moves: u32) {
    change(|cursor| cursor.report(place, at, shape, moves, Instant::now()));
}

pub fn watched_at(at: (f64, f64)) {
    change(|cursor| cursor.watched_at(at));
}

pub fn steer(events: &[MoonlightInputEvent], desktop: (u32, u32)) -> Vec<MoonlightInputEvent> {
    change(|cursor| cursor.steer(events, desktop, Instant::now()))
}

/// These events from `steer` did not leave.
pub fn unsent(events: &[MoonlightInputEvent]) {
    let moves = events.iter().filter(|e| matches!(e, MoonlightInputEvent::MouseMoveAbs { .. } | MoonlightInputEvent::MouseMoveRel { .. })).count();
    change(|cursor| cursor.sent = cursor.sent.wrapping_sub(moves as u32));
}

pub fn leads() -> bool {
    shared().as_ref().is_some_and(|(cursor, _)| cursor.leads())
}

/// The mouse, and a number that rises with every change.
pub fn view() -> (CursorView, u64) {
    let mut guard = shared();
    let (cursor, count) = guard.get_or_insert_with(Default::default);
    (cursor.view(Instant::now()), *count)
}

/// Returns after the next change since `seen`, or after `patience`. A report that waits for the
/// finger to rest counts as a change then.
pub fn wait(seen: u64, patience: Duration) -> u64 {
    let end = Instant::now() + patience;
    let mut guard = shared();
    loop {
        let (cursor, count) = guard.get_or_insert_with(Default::default);
        let now = Instant::now();
        let before = (cursor.at, cursor.place);
        cursor.settle_down(now);
        if before != (cursor.at, cursor.place) {
            *count += 1;
        }
        if *count != seen || now >= end {
            return *count;
        }
        let rest = cursor.due().map_or(patience, |due| due.saturating_duration_since(now));
        let nap = rest.min(end - now).max(Duration::from_millis(1));
        guard = CHANGED.wait_timeout(guard, nap).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// Width, height, hot spot and span as six little-endian 16-bit numbers (the last one is empty),
/// then the pixels.
pub fn shape(id: u32) -> Option<Vec<u8>> {
    let guard = shared();
    let shape = guard.as_ref()?.0.shapes.get(&id)?;
    let head = [shape.width, shape.height, shape.hot.0 as u16, shape.hot.1 as u16, shape.span, 0];
    Some(head.iter().flat_map(|n| n.to_le_bytes()).chain(shape.pixels.iter().copied()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use CursorPlace::*;
    use MoonlightInputEvent::{MouseMoveAbs, MouseMoveRel};

    const DESKTOP: (u32, u32) = (2000, 1000);

    struct Stage {
        cursor: Cursor,
        start: Instant,
        ms: u64,
    }

    impl Stage {
        fn new(place: Option<CursorPlace>) -> Self {
            let mut stage = Self { cursor: Cursor::default(), start: Instant::now(), ms: 10_000 };
            if let Some(place) = place {
                stage.report(place, (0.5, 0.5));
            }
            stage
        }
        fn now(&self) -> Instant {
            self.start + Duration::from_millis(self.ms)
        }
        /// From a computer that is up to date.
        fn report(&mut self, place: CursorPlace, at: (f64, f64)) {
            self.report_after(place, at, self.cursor.sent);
        }
        fn report_after(&mut self, place: CursorPlace, at: (f64, f64), moves: u32) {
            self.cursor.report(place, at, 7, moves, self.now());
        }
        /// One motion event per 10 ms.
        fn stroke(&mut self, steps: usize, dx: i16) -> Vec<MoonlightInputEvent> {
            (0..steps)
                .flat_map(|_| {
                    self.ms += 10;
                    let now = self.now();
                    self.cursor.steer(&[MouseMoveRel { dx, dy: 0 }], DESKTOP, now)
                })
                .collect()
        }
        fn rest(&mut self, ms: u64) -> CursorView {
            self.ms += ms;
            let now = self.now();
            self.cursor.view(now)
        }
    }

    #[test]
    fn the_finger_leads_and_late_reports_do_not_pull_back() {
        let mut stage = Stage::new(Some(Shown));
        let sent = stage.stroke(20, 10);
        assert!(matches!(sent[0], MouseMoveAbs { ref_w: 32000, ref_h: 16000, x: 16160, y: 8000 }), "{:?}", sent[0]);
        // What the computer saw 120 ms ago.
        for (at, moves) in [(0.5, 0), (0.505, 1), (0.54, 8)] {
            stage.report_after(Shown, (at, 0.5), moves);
            assert!(away(stage.rest(0).at, (0.6, 0.5)) < 1e-9);
        }
        assert_eq!(stage.rest(0).drawn, Drawn::Here);
        // After a rest the computer is right, even by a pixel.
        stage.report(Shown, (0.5995, 0.5));
        assert!(away(stage.rest(100).at, (0.6, 0.5)) < 1e-9);
        assert_eq!(stage.rest(100).at, (0.5995, 0.5));
    }

    #[test]
    fn a_report_that_comes_seconds_late_waits_for_the_rest() {
        let mut stage = Stage::new(Some(Shown));
        stage.stroke(20, 10);
        for (ms, moves) in [(400, 3), (900, 9), (900, 19)] {
            stage.ms += ms;
            stage.report_after(Shown, (0.5 + 0.005 * f64::from(moves), 0.5), moves);
            assert!(away(stage.rest(0).at, (0.6, 0.5)) < 1e-9);
        }
        // The next stroke starts there too, and the old way is no sign of someone else at the mouse.
        stage.stroke(20, -10);
        for moves in 16..=20 {
            stage.report_after(Shown, (0.7, 0.9), moves);
        }
        assert!(stage.cursor.leads() && away(stage.rest(0).at, (0.5, 0.5)) < 1e-9);
        stage.report(Shown, (0.501, 0.5));
        assert_eq!(stage.rest(200).at, (0.501, 0.5));
        // One motion never arrived.
        stage.stroke(2, 10);
        stage.report_after(Shown, (0.4, 0.4), stage.cursor.sent - 1);
        assert!(away(stage.rest(5000).at, (0.511, 0.5)) < 1e-9);
        assert_eq!(stage.rest(5000).at, (0.4, 0.4));
    }

    #[test]
    fn the_count_goes_on_past_its_end() {
        assert!(after(3, 3) && after(4, 3) && !after(3, 4));
        assert!(after(1, u32::MAX) && !after(u32::MAX, 1));
    }

    #[test]
    fn the_mouse_stays_on_this_display() {
        let mut stage = Stage::new(Some(Shown));
        let sent = stage.stroke(300, 10);
        assert!(matches!(sent.last(), Some(MouseMoveAbs { x: 32000, .. })));
        // It was on another one: the first motion brings it here.
        let mut stage = Stage::new(Some(Elsewhere));
        assert_eq!(stage.rest(0).drawn, Drawn::Nowhere);
        assert!(matches!(stage.stroke(1, 10)[0], MouseMoveAbs { .. }));
        stage.report_after(Elsewhere, (0.5, 0.5), 0);
        assert_eq!(stage.rest(10).drawn, Drawn::Here);
    }

    #[test]
    fn games_get_relative_motion() {
        let mut stage = Stage::new(Some(Hidden));
        assert_eq!(stage.rest(0).drawn, Drawn::Nowhere);
        assert_eq!(stage.stroke(1, 10), [MouseMoveRel { dx: 10, dy: 0 }]);
        // Its menu shows the mouse in the middle again.
        stage.stroke(90, 10);
        stage.report(Shown, (0.5, 0.5));
        assert_eq!(stage.rest(0), CursorView { at: (0.5, 0.5), drawn: Drawn::Here, shape: 7 });
        assert!(matches!(stage.stroke(1, 10)[0], MouseMoveAbs { .. }));
    }

    #[test]
    fn a_mouse_that_returns_after_typing_does_not_jump() {
        let mut stage = Stage::new(Some(Shown));
        stage.report(Hidden, (0.5, 0.5));
        stage.stroke(5, 10);
        stage.report(Shown, (0.51, 0.5));
        assert_eq!(stage.rest(0).at, (0.525, 0.5));
        // Reports from before this device took over again are no reason to give up.
        for at in [0.62, 0.63, 0.64, 0.65, 0.66] {
            stage.stroke(1, 1);
            stage.report_after(Shown, (at, 0.7), 5);
        }
        assert!(stage.cursor.leads());
    }

    #[test]
    fn an_app_that_moves_the_mouse_itself_wins() {
        // It pulls the mouse back to the middle with every motion.
        let mut stage = Stage::new(Some(Shown));
        stage.stroke(60, 10);
        for _ in 0..5 {
            stage.stroke(2, 10);
            stage.report(Shown, (0.5, 0.5));
        }
        // The start of the stroke was there too, so this proves nothing yet.
        assert!(stage.cursor.leads());
        for _ in 0..5 {
            stage.stroke(2, 10);
            stage.report(Shown, (0.5, 0.2));
        }
        assert!(!stage.cursor.leads());
        assert_eq!(stage.stroke(1, 10), [MouseMoveRel { dx: 10, dy: 0 }]);
        stage.report(Shown, (0.45, 0.2));
        assert_eq!(stage.rest(0), CursorView { at: (0.45, 0.2), drawn: Drawn::Here, shape: 7 });
        // The next stroke still belongs to it, one after a pause does not.
        stage.rest(1000);
        assert!(matches!(stage.stroke(1, 10)[0], MouseMoveRel { .. }));
        stage.rest(3500);
        assert!(matches!(stage.stroke(1, 10)[0], MouseMoveAbs { .. }));
    }

    #[test]
    fn someone_at_the_computer_moves_it_too() {
        let mut stage = Stage::new(Some(Shown));
        stage.report(Shown, (0.2, 0.8));
        assert_eq!(stage.rest(0).at, (0.2, 0.8));
    }

    #[test]
    fn an_older_computer_gets_what_it_understands() {
        let mut stage = Stage::new(None);
        assert_eq!(stage.stroke(10, 10), [MouseMoveRel { dx: 10, dy: 0 }; 10]);
        assert_eq!(stage.rest(0), CursorView { at: (0.55, 0.5), drawn: Drawn::InPicture, shape: 0 });
        // Once it reports, a guess would only fight with it.
        stage.cursor.watched = true;
        stage.cursor.watched_at((0.3, 0.3));
        stage.stroke(10, 10);
        assert_eq!(stage.rest(0).at, (0.3, 0.3));
        // The same goes for a display that has the mouse in its picture.
        let mut stage = Stage::new(Some(InPicture));
        assert_eq!(stage.stroke(1, 10), [MouseMoveRel { dx: 10, dy: 0 }]);
        assert_eq!(stage.rest(0).at, (0.5, 0.5));
    }

    #[test]
    fn a_tap_on_the_picture_puts_it_there() {
        let mut stage = Stage::new(Some(Shown));
        let tap = [MouseMoveAbs { x: 200, y: 900, ref_w: 2000, ref_h: 1000 }];
        let now = stage.now();
        assert_eq!(stage.cursor.steer(&tap, DESKTOP, now), tap);
        assert_eq!(stage.rest(0).at, (0.1, 0.9));
        assert!(matches!(stage.stroke(1, 20)[0], MouseMoveAbs { x: 3520, y: 14400, .. }));
    }
}
