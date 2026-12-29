//! The mouse keys, the strip and swipes with three fingers.

use super::{
    MoonlightInputEvent::{self, *}, Place, TouchInputTranslator, TouchMode::{self, *}, TouchPhase::{self, *}, TouchPoint,
};

const LEFT_DOWN: MoonlightInputEvent = MouseButton { action: 7, button: 1 };
const LEFT_UP: MoonlightInputEvent = MouseButton { action: 8, button: 1 };
const RIGHT_DOWN: MoonlightInputEvent = MouseButton { action: 7, button: 3 };
const RIGHT_UP: MoonlightInputEvent = MouseButton { action: 8, button: 3 };

/// A phone held upright: the picture, the pad below it and the keys at its lower end.
struct Hand(TouchInputTranslator);

impl Hand {
    fn new(mode: TouchMode) -> Self {
        let mut pad = TouchInputTranslator::new(mode, 400., 500., 1920, 1080);
        (pad.input_width, pad.input_height) = (400., 700.);
        Self(pad)
    }

    fn all(&mut self, phase: TouchPhase, ms: u64, points: &[(u32, f32, f32)]) -> Vec<MoonlightInputEvent> {
        let points: Vec<_> = points.iter().map(|&(id, x, y)| TouchPoint { id, x, y, phase }).collect();
        self.0.process_touches(&points, ms)
    }

    fn one(&mut self, phase: TouchPhase, ms: u64, id: u32, x: f32, y: f32) -> Vec<MoonlightInputEvent> {
        self.all(phase, ms, &[(id, x, y)])
    }

    fn key(&mut self, ms: u64, id: u32, place: Place) {
        self.0.land(id, place);
        let x = if place == Place::LeftKey { 80. } else { 300. };
        assert!(self.one(Began, ms, id, x, 730.).is_empty());
    }

    /// Three fingers go this way in steps of 8 points every 8 ms and stay down.
    fn stroke(&mut self, fingers: u32, ms: u64, from: (f32, f32), by: (f32, f32)) -> Vec<MoonlightInputEvent> {
        let steps = (by.0.abs().max(by.1.abs()) / 8.).ceil();
        let mut out = Vec::new();
        for i in 0..=steps as u32 {
            let part = i as f32 / steps;
            let at: Vec<_> = (1..=fingers)
                .map(|id| (id, from.0 + 50. * id as f32 + by.0 * part, from.1 + by.1 * part)).collect();
            out.extend(self.all(if i == 0 { Began } else { Moved }, ms + u64::from(i) * 8, &at));
        }
        out
    }

    fn lift(&mut self, fingers: u32, ms: u64) -> Vec<MoonlightInputEvent> {
        (1..=fingers).flat_map(|id| self.one(Ended, ms, id, 0., 0.)).collect()
    }
}

/// Only the keys that go down, with the modifiers the computer sees then.
fn pressed(events: &[MoonlightInputEvent]) -> Vec<(i16, u8)> {
    events.iter().filter_map(|event| match *event {
        Keyboard { vk, down: true, modifiers } => Some((vk, modifiers & 0x0F)),
        Keyboard { .. } | HighResScroll { .. } | MouseMoveAbs { .. } | MouseMoveRel { .. } => None,
        other => panic!("unexpected {other:?}"),
    }).collect()
}

fn held_keys(events: &[MoonlightInputEvent]) -> i32 {
    events.iter().map(|event| match event {
        Keyboard { down, .. } => if *down { 1 } else { -1 },
        _ => 0,
    }).sum()
}

#[test]
fn a_quick_tap_on_a_key_clicks_on_lift_and_cancelled_does_not() {
    for (place, down, up, code) in [(Place::LeftKey, LEFT_DOWN, LEFT_UP, 1), (Place::RightKey, RIGHT_DOWN, RIGHT_UP, 2)] {
        let mut hand = Hand::new(TrackpadRelative);
        hand.key(0, 1, place);
        assert!(hand.0.tick_long_press(120).is_empty());
        assert_eq!(hand.one(Ended, 140, 1, 80., 730.), [down]);
        assert_eq!(hand.0.state_code(), code);
        assert!(hand.0.needs_release_tick());
        assert!(hand.0.tick_long_press(204).is_empty());
        assert_eq!(hand.0.tick_long_press(205), [up]);
        assert_eq!(hand.0.state_code(), 0);

        // A second quick tap flushes the first click cleanly.
        hand.key(300, 1, place);
        assert_eq!(hand.one(Ended, 350, 1, 80., 730.), [down]);
        hand.0.land(2, place);
        assert_eq!(hand.one(Began, 370, 2, 80., 730.), [up]);
        assert_eq!(hand.one(Ended, 420, 2, 80., 730.), [down]);
        assert_eq!(hand.0.tick_long_press(500), [up]);

        // Cancelled touches never click.
        hand.key(600, 3, place);
        assert!(hand.one(Cancelled, 640, 3, 80., 730.).is_empty());
        assert!(hand.0.tick_long_press(900).is_empty());
        assert_eq!(hand.0.state_code(), 0);
    }
}

#[test]
fn side_left_key_presses_at_once_and_never_slides_pointer() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.0.land(1, Place::SideLeftKey);
    assert_eq!(hand.one(Began, 0, 1, 20., 300.), [LEFT_DOWN]);
    assert_eq!(hand.0.state_code(), 1);
    assert!(hand.one(Moved, 16, 1, 60., 340.).is_empty());
    assert!(hand.one(Moved, 32, 1, 90., 360.).is_empty());
    // Right hand drags on the pad while the thumb holds the left key.
    assert!(hand.one(Began, 40, 2, 200., 600.).is_empty());
    assert!(matches!(hand.one(Moved, 56, 2, 220., 600.)[..], [MouseMoveRel { dx: 1.., dy: 0 }]));
    assert!(hand.one(Ended, 80, 2, 220., 600.).is_empty());
    assert_eq!(hand.one(Ended, 120, 1, 90., 360.), [LEFT_UP]);
    assert_eq!(hand.0.state_code(), 0);

    // An ultra-fast tap stays pressed for the minimum flash window.
    hand.0.land(3, Place::SideLeftKey);
    assert_eq!(hand.one(Began, 200, 3, 20., 300.), [LEFT_DOWN]);
    assert!(hand.one(Ended, 220, 3, 20., 300.).is_empty());
    assert_eq!(hand.0.state_code(), 1);
    assert_eq!(hand.0.tick_long_press(265), [LEFT_UP]);
    assert_eq!(hand.0.state_code(), 0);
}

#[test]
fn side_right_key_presses_at_once_and_never_slides_pointer() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.0.land(1, Place::SideRightKey);
    assert_eq!(hand.one(Began, 0, 1, 20., 700.), [RIGHT_DOWN]);
    assert_eq!(hand.0.state_code(), 2);
    assert!(hand.one(Moved, 16, 1, 50., 730.).is_empty());
    assert!(hand.one(Moved, 32, 1, 80., 760.).is_empty());
    assert_eq!(hand.one(Ended, 120, 1, 80., 760.), [RIGHT_UP]);
    assert_eq!(hand.0.state_code(), 0);

    // An ultra-fast tap stays pressed for the minimum flash window.
    hand.0.land(2, Place::SideRightKey);
    assert_eq!(hand.one(Began, 200, 2, 20., 700.), [RIGHT_DOWN]);
    assert!(hand.one(Ended, 220, 2, 20., 700.).is_empty());
    assert_eq!(hand.0.state_code(), 2);
    assert_eq!(hand.0.tick_long_press(265), [RIGHT_UP]);
    assert_eq!(hand.0.state_code(), 0);
}

#[test]
fn a_finger_that_rests_on_a_key_presses_it_until_it_lifts() {
    for (place, down, up, code) in [(Place::LeftKey, LEFT_DOWN, LEFT_UP, 1), (Place::RightKey, RIGHT_DOWN, RIGHT_UP, 2)] {
        for phase in [Ended, Cancelled] {
            let mut hand = Hand::new(TrackpadRelative);
            hand.key(0, 1, place);
            // A thumb rolls a little as it settles.
            assert!(hand.one(Moved, 60, 1, if code == 1 { 84. } else { 304. }, 732.).is_empty());
            assert!(hand.0.tick_long_press(189).is_empty());
            assert_eq!(hand.0.tick_long_press(190), [down]);
            assert_eq!(hand.0.state_code(), code);
            assert!(hand.0.tick_long_press(280).is_empty());
            assert_eq!(hand.one(phase, 900, 1, 84., 732.), [up]);
            assert_eq!(hand.0.state_code(), 0);
        }
    }
}

#[test]
fn a_finger_slides_over_a_key_like_over_the_pad() {
    let path = [(16, 5.), (32, 14.), (48, 40.), (64, 41.)];
    let mut on_key = Hand::new(TrackpadRelative);
    on_key.key(0, 1, Place::LeftKey);
    let mut on_pad = Hand::new(TrackpadRelative);
    on_pad.one(Began, 0, 1, 80., 600.);
    let mut far = [0, 0];
    for (ms, x) in path {
        for (hand, y, sum) in [(&mut on_key, 730., 0), (&mut on_pad, 600., 1)] {
            for event in hand.one(Moved, ms, 1, 80. + x, y) {
                let MouseMoveRel { dx, dy: 0 } = event else { panic!("{event:?}") };
                far[sum] += dx;
            }
        }
    }
    assert!(far[0] > 0 && far[1] > 0);
    // The key holds the first 6 pt for rolling before joining the pad, so accelerated distance matches closely.
    assert!((far[0] - far[1]).abs() * 5 <= far[1], "on_key={} on_pad={}", far[0], far[1]);
    // Pausing after a slide does not press.
    assert!(on_key.0.tick_long_press(900).is_empty());
    assert!(on_key.one(Ended, 950, 1, 121., 730.).is_empty());
}

#[test]
fn a_held_key_drags_with_the_same_finger_or_with_another() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.key(0, 1, Place::LeftKey);
    assert_eq!(hand.0.tick_long_press(260), [LEFT_DOWN]);
    // Rolling does not move the pointer, and the drag starts without a jump.
    assert!(hand.one(Moved, 300, 1, 85., 730.).is_empty());
    assert!(hand.one(Moved, 316, 1, 88., 730.).is_empty());
    let own = hand.one(Moved, 332, 1, 98., 730.);
    assert!(matches!(own[..], [MouseMoveRel { dx: 1.., dy: 0 }]));
    // Now another finger on the pad.
    assert!(hand.one(Began, 400, 2, 200., 600.).is_empty());
    assert!(matches!(hand.one(Moved, 416, 2, 210., 600.)[..], [MouseMoveRel { dx: 1.., dy: 0 }]));
    assert!(hand.one(Moved, 432, 1, 100., 731.).is_empty());
    assert!(hand.one(Ended, 480, 2, 210., 600.).is_empty());
    assert!(hand.one(Moved, 500, 1, 102., 731.).is_empty());
    assert_eq!(hand.one(Ended, 600, 1, 102., 731.), [LEFT_UP]);
}

#[test]
fn the_pointer_keeps_moving_while_a_thumb_settles_on_the_key() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.key(0, 1, Place::LeftKey);
    hand.one(Began, 30, 2, 200., 600.);
    assert!(matches!(hand.one(Moved, 60, 2, 210., 600.)[..], [MouseMoveRel { .. }]));
    assert_eq!(hand.one(Moved, 200, 2, 212., 600.)[0], LEFT_DOWN);
    assert!(matches!(hand.one(Moved, 270, 2, 222., 600.)[..], [MouseMoveRel { .. }]));
    assert!(hand.one(Ended, 300, 2, 222., 600.).is_empty());
    assert_eq!(hand.one(Ended, 320, 1, 80., 730.), [LEFT_UP]);
}

#[test]
fn two_fingers_scroll_and_right_click_across_a_key() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.key(0, 1, Place::LeftKey);
    hand.one(Began, 5, 2, 200., 690.);
    let scrolled: Vec<_> = (1..=5)
        .flat_map(|i| hand.all(Moved, 5 + i * 8, &[(1, 80., 730. - 8. * i as f32), (2, 200., 690. - 8. * i as f32)]))
        .filter(|event| !matches!(event, MouseMoveRel { .. })).collect();
    assert!(!scrolled.is_empty() && scrolled.iter().all(|event| matches!(event, HighResScroll { delta_v: ..=-1, .. })));

    for key_first in [true, false] {
        let mut hand = Hand::new(TrackpadRelative);
        hand.key(0, 1, Place::RightKey);
        hand.one(Began, 5, 2, 200., 600.);
        let order = if key_first { [(1, 300., 730.), (2, 200., 600.)] } else { [(2, 200., 600.), (1, 300., 730.)] };
        let first = hand.one(Ended, 80, order[0].0, order[0].1, order[0].2);
        let second = hand.one(Ended, 90, order[1].0, order[1].1, order[1].2);
        assert!(first.is_empty(), "{first:?}");
        assert_eq!(second, [RIGHT_DOWN, RIGHT_UP]);
    }
}

#[test]
fn a_thumb_that_brushes_a_key_does_not_disturb_the_pointer() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.one(Began, 0, 1, 200., 600.);
    assert!(!hand.one(Moved, 16, 1, 220., 600.).is_empty());
    hand.key(30, 2, Place::LeftKey);
    assert!(hand.one(Ended, 90, 2, 80., 730.).is_empty());
    assert!(matches!(hand.one(Moved, 100, 1, 240., 600.)[..], [MouseMoveRel { .. }]));
    assert!(hand.one(Ended, 120, 1, 240., 600.).is_empty());
}

#[test]
fn the_strip_scrolls_at_once_and_cannot_be_tapped() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.0.land(1, Place::Strip);
    assert!(hand.one(Began, 0, 1, 380., 600.).is_empty());
    assert_eq!(hand.0.state_code() & 4, 4);
    // Twice as far as with two fingers, at 2.4 wheel units a point.
    assert_eq!(hand.one(Moved, 16, 1, 380., 610.), [HighResScroll { delta_v: 48, delta_h: 0 }]);
    assert!(hand.one(Ended, 40, 1, 380., 610.).is_empty());
    hand.0.land(1, Place::Strip);
    hand.one(Began, 100, 1, 380., 600.);
    assert!(hand.one(Ended, 130, 1, 380., 600.).is_empty());
    assert_eq!(hand.0.state_code(), 0);
}

#[test]
fn losing_the_input_releases_the_keys() {
    let mut hand = Hand::new(TrackpadRelative);
    hand.key(0, 1, Place::LeftKey);
    hand.key(0, 2, Place::RightKey);
    assert_eq!(hand.0.tick_long_press(300).len(), 2);
    assert!(hand.0.needs_release_tick());
    let released = hand.0.set_mode_releasing(TrackpadRelative);
    assert_eq!(released, [LEFT_UP, RIGHT_UP]);
    assert!(hand.0.set_drag_lock(false).is_empty());
    assert!(!hand.0.needs_release_tick());
    assert!(hand.one(Ended, 400, 1, 80., 730.).is_empty());
}

#[test]
fn three_fingers_up_and_down_open_and_close_the_same_view() {
    const WIN_TAB: [(i16, u8); 2] = [(0x5B, 8), (0x09, 8)];
    const WIN_D: [(i16, u8); 2] = [(0x5B, 8), (0x44, 8)];
    const CTRL_UP: [(i16, u8); 2] = [(0xA2, 2), (0x26, 2)];
    const CTRL_DOWN: [(i16, u8); 2] = [(0xA2, 2), (0x28, 2)];
    // On the picture, on the pad and in every way of touching.
    for (mode, y) in [(DirectTouch, 300.), (TrackpadRelative, 200.), (TrackpadRelative, 600.), (FullTrackpad, 300.)] {
        for (mac, all, desktop) in [(false, WIN_TAB, WIN_D), (true, CTRL_UP, CTRL_DOWN)] {
            let mut hand = Hand::new(mode);
            hand.0.remote_mac = mac;
            for (i, (by, keys)) in [(-80., all), (80., all), (80., desktop), (-80., desktop), (-80., all)].into_iter().enumerate() {
                let ms = i as u64 * 1000;
                let events = hand.stroke(3, ms, (50., y), (3., by));
                assert_eq!(pressed(&events), keys, "{mode:?} mac {mac} swipe {i}");
                assert_eq!(held_keys(&events), 0);
                assert!(hand.lift(3, ms + 400).is_empty());
            }
        }
    }
}

#[test]
fn a_click_forgets_the_open_view() {
    let mut hand = Hand::new(FullTrackpad);
    assert_eq!(pressed(&hand.stroke(3, 0, (50., 300.), (0., -80.)))[1].0, 0x09);
    hand.lift(3, 200);
    hand.one(Began, 1000, 1, 100., 100.);
    assert_eq!(hand.one(Ended, 1050, 1, 100., 100.), [LEFT_DOWN]);
    hand.0.tick_long_press(1400);
    assert_eq!(pressed(&hand.stroke(3, 2000, (50., 300.), (0., 80.)))[1].0, 0x44);
}

#[test]
fn turning_back_in_the_same_stroke_undoes_it() {
    let mut hand = Hand::new(FullTrackpad);
    hand.0.remote_mac = true;
    let mut keys = Vec::new();
    for (i, y) in [400., 360., 300., 250., 270., 296., 300.].into_iter().enumerate() {
        let at = [(1, 100., y), (2, 150., y), (3, 200., y)];
        keys.extend(pressed(&hand.all(if i == 0 { Began } else { Moved }, i as u64 * 16, &at)));
    }
    // 50 points back from the turn at 250, not from where the swipe counted.
    assert_eq!(keys, [(0xA2, 2), (0x26, 2), (0xA2, 2), (0x26, 2)]);
}

#[test]
fn a_quick_swipe_sideways_goes_to_the_previous_window() {
    for by in [-160., 160.] {
        let mut hand = Hand::new(FullTrackpad);
        let events = hand.stroke(3, 0, (150., 300.), (by, 10.));
        assert_eq!(pressed(&events), [(0xA4, 4), (0x09, 4)]);
        // Alt stays down until the fingers lift.
        assert_eq!(held_keys(&events), 1);
        assert_eq!(hand.lift(3, 170), [Keyboard { vk: 0xA4, down: false, modifiers: 0 }]);
    }
}

#[test]
fn fingers_that_stay_down_choose_in_the_switcher() {
    let mut hand = Hand::new(TrackpadRelative);
    let at = |x: f32| [(1, x, 600.), (2, x + 50., 600.), (3, x + 100., 600.)];
    hand.all(Began, 0, &at(100.));
    assert_eq!(pressed(&hand.all(Moved, 40, &at(140.))), [(0xA4, 4), (0x09, 4)]);
    assert!(hand.all(Moved, 200, &at(150.)).is_empty());
    assert_eq!(pressed(&hand.all(Moved, 300, &at(190.))), [(0x09, 4)]);
    assert_eq!(pressed(&hand.all(Moved, 400, &at(150.))), [(0xA0, 5), (0x09, 5)]);
    // A thumb on a key meanwhile presses nothing.
    hand.key(500, 9, Place::LeftKey);
    assert!(hand.0.tick_long_press(900).is_empty());
    assert_eq!(hand.one(Ended, 950, 2, 200., 600.), [Keyboard { vk: 0xA4, down: false, modifiers: 0 }]);
    assert!(hand.all(Ended, 960, &[(1, 150., 600.), (3, 250., 600.)]).is_empty());
    // Nor afterwards, until it lifts and rests again.
    assert!(hand.0.tick_long_press(1500).is_empty());
    assert!(hand.one(Ended, 1600, 9, 80., 730.).is_empty());
    hand.key(1700, 9, Place::LeftKey);
    assert_eq!(hand.0.tick_long_press(1950), [LEFT_DOWN]);
}

#[test]
fn desktops_and_spaces_move_with_the_fingers() {
    for (mac, fingers, modifiers) in [(true, 3, 2), (true, 4, 2), (false, 4, 10)] {
        for (by, arrow) in [(-90., 0x27), (90., 0x25)] {
            let mut hand = Hand::new(DirectTouch);
            hand.0.remote_mac = mac;
            let events = hand.stroke(fingers, 0, (100., 300.), (by, 4.));
            assert_eq!(pressed(&events).last(), Some(&(arrow, modifiers)));
            assert_eq!(events.iter().filter(|event| matches!(event, Keyboard { vk, down: true, .. } if *vk == arrow)).count(), 1);
            assert_eq!(held_keys(&events), 0);
            assert!(hand.lift(fingers, 300).is_empty());
        }
    }
}

#[test]
fn a_tap_with_three_fingers_and_a_held_key_are_no_swipe() {
    let mut hand = Hand::new(TrackpadRelative);
    assert!(hand.stroke(3, 0, (50., 600.), (6., 12.)).iter().all(|event| !matches!(event, Keyboard { .. })));
    assert!(hand.lift(3, 60).is_empty());

    // The key is down: the first finger drags and the other two move the picture.
    let mut hand = Hand::new(TrackpadRelative);
    hand.0.land(9, Place::LeftKey);
    hand.one(Began, 0, 9, 80., 730.);
    hand.0.tick_long_press(300);
    let events = hand.stroke(3, 400, (50., 600.), (0., -80.));
    assert!(events.iter().all(|event| !matches!(event, Keyboard { .. })));
}

#[test]
fn losing_the_input_lets_go_of_alt() {
    let mut hand = Hand::new(FullTrackpad);
    hand.stroke(3, 0, (100., 300.), (80., 0.));
    assert!(hand.0.needs_release_tick());
    assert_eq!(hand.0.set_mode_releasing(FullTrackpad), [Keyboard { vk: 0xA4, down: false, modifiers: 0 }]);
    assert!(hand.lift(3, 300).is_empty());
}

#[test]
fn full_trackpad_external_right_bezel_scrolls_strip_and_frees_canvas_edge() {
    let mut pad = TouchInputTranslator::new(FullTrackpad, 756., 393., 1920, 1080);
    pad.input_width = 756. + 60.;
    pad.input_height = 393.;
    // Touch landing on the external right scroll bezel scrolls immediately.
    pad.land(1, Place::Strip);
    assert!(pad.process_touches(&[TouchPoint { id: 1, x: 780., y: 200., phase: Began }], 0).is_empty());
    assert_eq!(pad.state_code() & 4, 4);
    let scrolled = pad.process_touches(&[TouchPoint { id: 1, x: 780., y: 210., phase: Moved }], 16);
    assert!(scrolled.iter().any(|e| matches!(e, HighResScroll { delta_v: 1.., .. })));
    pad.process_touches(&[TouchPoint { id: 1, x: 780., y: 210., phase: Ended }], 32);

    // Touch near the right edge of the desktop canvas (without Place::Strip) moves the cursor instead of scrolling.
    assert!(pad.process_touches(&[TouchPoint { id: 2, x: 746., y: 200., phase: Began }], 100).is_empty());
    assert_eq!(pad.state_code() & 4, 0);
    let moved = pad.process_touches(&[TouchPoint { id: 2, x: 726., y: 200., phase: Moved }], 116);
    assert!(moved.iter().any(|e| matches!(e, MouseMoveRel { dx: ..-1, .. })));
    pad.process_touches(&[TouchPoint { id: 2, x: 726., y: 200., phase: Ended }], 132);

    // Portrait / no external bezel keeps the right 48pt inner strip active.
    let mut portrait = TouchInputTranslator::new(FullTrackpad, 393., 800., 1920, 1080);
    portrait.input_width = 393.;
    portrait.input_height = 800.;
    assert!(portrait.process_touches(&[TouchPoint { id: 3, x: 380., y: 400., phase: Began }], 200).is_empty());
    assert_eq!(portrait.state_code() & 4, 4);
}

#[test]
fn double_tap_hold_sets_drag_state_bit_for_haptic_in_full_trackpad() {
    // 1. Stationary double-tap-and-hold engages bit 3 once double_tap_ms elapses.
    let mut pad = TouchInputTranslator::new(FullTrackpad, 756., 393., 1920, 1080);
    pad.process_touches(&[TouchPoint { id: 1, x: 200., y: 200., phase: Began }], 0);
    assert!(pad.process_touches(&[TouchPoint { id: 1, x: 200., y: 200., phase: Ended }], 40).contains(&LEFT_DOWN));
    assert_eq!(pad.state_code() & 8, 0);
    pad.process_touches(&[TouchPoint { id: 2, x: 204., y: 202., phase: Began }], 110);
    assert!(pad.needs_release_tick());
    assert_eq!(pad.state_code() & 8, 0);
    pad.tick_long_press(409);
    assert_eq!(pad.state_code() & 8, 0);
    pad.tick_long_press(410);
    assert_eq!(pad.state_code() & 8, 8);
    assert_eq!(pad.process_touches(&[TouchPoint { id: 2, x: 204., y: 202., phase: Ended }], 500), [LEFT_UP]);
    assert_eq!(pad.state_code() & 8, 0);

    // 2. Slide immediately after double-tap engages bit 3 on movement past slop and clears on lift.
    pad.process_touches(&[TouchPoint { id: 3, x: 200., y: 200., phase: Began }], 1000);
    assert!(pad.process_touches(&[TouchPoint { id: 3, x: 200., y: 200., phase: Ended }], 1040).contains(&LEFT_DOWN));
    pad.process_touches(&[TouchPoint { id: 4, x: 202., y: 200., phase: Began }], 1100);
    assert_eq!(pad.state_code() & 8, 0);
    let moved = pad.process_touches(&[TouchPoint { id: 4, x: 230., y: 200., phase: Moved }], 1120);
    assert!(moved.iter().any(|e| matches!(e, MouseMoveRel { dx: 1.., .. })));
    assert_eq!(pad.state_code() & 8, 8);
    assert!(pad.process_touches(&[TouchPoint { id: 4, x: 230., y: 200., phase: Ended }], 1200).contains(&LEFT_UP));
    assert_eq!(pad.state_code() & 8, 0);
}

#[test]
fn double_tap_with_finger_drift_and_post_180ms_gap_emits_two_clicks() {
    let mut pad = TouchInputTranslator::new(FullTrackpad, 756., 393., 1920, 1080);
    pad.set_gesture_metrics(500, 10.0, 20.0, 350, 48.0, 2.4);

    // Case 1: Tap 1 (0..50ms, 0.8pt jitter), gap past 180ms TAP_HOLD_MS, Tap 2 lands 35pt away at 240ms and rolls 5pt.
    assert!(pad.process_touches(&[TouchPoint { id: 1, x: 200., y: 200., phase: Began }], 0).is_empty());
    assert!(pad.process_touches(&[TouchPoint { id: 1, x: 200.8, y: 200., phase: Moved }], 25).is_empty());
    let tap1 = pad.process_touches(&[TouchPoint { id: 1, x: 200.8, y: 200., phase: Ended }], 50);
    assert_eq!(tap1, [LEFT_DOWN]);
    let rel1 = pad.tick_long_press(235);
    assert_eq!(rel1, [LEFT_UP]);
    assert!(pad.process_touches(&[TouchPoint { id: 2, x: 235., y: 200., phase: Began }], 240).is_empty());
    let move2 = pad.process_touches(&[TouchPoint { id: 2, x: 240., y: 200., phase: Moved }], 265);
    assert!(move2.is_empty(), "expected no cursor drift on second tap: {move2:?}");
    let tap2 = pad.process_touches(&[TouchPoint { id: 2, x: 240., y: 200., phase: Ended }], 290);
    assert_eq!(tap2, [LEFT_DOWN]);
    assert_eq!(pad.tick_long_press(480), [LEFT_UP]);

    // Case 2: Fast double-tap (80ms gap, 25pt drift, 4pt roll on Tap 2).
    assert!(pad.process_touches(&[TouchPoint { id: 3, x: 300., y: 200., phase: Began }], 500).is_empty());
    assert_eq!(pad.process_touches(&[TouchPoint { id: 3, x: 300., y: 200., phase: Ended }], 540), [LEFT_DOWN]);
    assert!(pad.process_touches(&[TouchPoint { id: 4, x: 325., y: 200., phase: Began }], 620).is_empty());
    assert!(pad.process_touches(&[TouchPoint { id: 4, x: 329., y: 200., phase: Moved }], 640).is_empty());
    let fast2 = pad.process_touches(&[TouchPoint { id: 4, x: 329., y: 200., phase: Ended }], 660);
    assert_eq!(fast2, [LEFT_UP, LEFT_DOWN]);
}
