use super::{
    MoonlightInputEvent::*, TouchInputTranslator, TouchMode::*, TouchPhase::*, TouchPoint,
};

fn stroke(hz: u64, duration_ms: u64, width: u16, density: f32, drag: bool) -> i32 {
    let mut pad = TouchInputTranslator::new(FullTrackpad, 390., 844., width, 1080);
    pad.trackpad_units_per_point = density;
    pad.set_drag_lock(drag);
    let count = hz * duration_ms / 1000;
    let point = |i, phase| TouchPoint {
        id: 1,
        x: (20. + 240. * i as f32 / count as f32) * density,
        y: 80. * density,
        phase,
    };
    pad.process_touches(&[point(0, Began)], 0);
    let mut distance = 0;
    for i in 1..=count {
        let ms = (i * duration_ms + count / 2) / count;
        for event in pad.process_touches(&[point(i, Moved)], ms) {
            let MouseMoveRel { dx, dy: 0 } = event else {
                panic!("unexpected pointer event {event:?}");
            };
            assert!(dx > 0);
            distance += i32::from(dx);
        }
    }
    assert!(pad
        .process_touches(&[point(count, Ended)], duration_ms)
        .is_empty());
    distance
}

#[test]
fn fast_swipes_scale_with_the_display_and_dragging_limits_acceleration() {
    let swipe = |ms, width, drag| stroke(120, ms, width, 1., drag);
    assert_eq!(swipe(6000, 1920, false), 192);
    assert_eq!(swipe(6000, 3840, true), 192);
    let fast = swipe(200, 2560, false);
    let drag = swipe(200, 2560, true);
    assert!(swipe(1000, 2560, false) < drag && drag < fast);
    assert!(swipe(200, 1920, false) < fast && fast < swipe(200, 3840, false));
    assert!((1600..2100).contains(&fast));
}

#[test]
fn travel_is_consistent_across_refresh_rates_and_screen_densities() {
    for ms in [250, 500, 1000, 6000] {
        let reference = stroke(60, ms, 2560, 1., false);
        for hz in [60, 90, 120] {
            for density in [1., 2.625, 3.] {
                let actual = stroke(hz, ms, 2560, density, false);
                assert!(
                    (reference - actual).abs() * 100 <= reference * 3,
                    "{ms} ms at {hz} Hz, density {density}: {actual} vs {reference}"
                );
            }
        }
    }
}

#[test]
fn finger_lift_reversal_and_pauses_stop_the_previous_flick() {
    for mode in [TrackpadRelative, FullTrackpad] {
        let mut pad = TouchInputTranslator::new(mode, 390., 844., 2560, 1600);
        let mut touch = |x, phase, ms| {
            pad.process_touches(
                &[TouchPoint {
                    id: 1,
                    x,
                    y: 0.,
                    phase,
                }],
                ms,
            )
        };
        touch(0., Began, 0);
        assert!(matches!(
            touch(30., Moved, 20)[0],
            MouseMoveRel { dx: 200.., .. }
        ));
        assert_eq!(touch(28., Moved, 28), [MouseMoveRel { dx: -2, dy: 0 }]);
        touch(5., Moved, 44);
        assert_eq!(touch(3., Moved, 240), [MouseMoveRel { dx: -2, dy: 0 }]);
        assert!(touch(3., Ended, 260).is_empty());
        touch(40., Began, 280);
        assert_eq!(touch(42., Moved, 320), [MouseMoveRel { dx: 2, dy: 0 }]);
        assert!(touch(42., Ended, 350).is_empty());
    }
}

#[test]
fn intermittent_subpixel_steps_accumulate_without_cross_axis_drift() {
    let mut motion = super::PointerMotion::new(0);
    let mut distance = 0;
    for i in 1..=20 {
        let (dx, dy) = motion.translate((0.25, 0.), i * 100, 2560, false, 1.);
        distance += dx;
        assert_eq!(dy, 0);
    }
    assert_eq!(distance, 4);
}

#[test]
fn tap_jitter_and_fine_pointer_corrections_do_not_mix() {
    let mut pad = TouchInputTranslator::new(TrackpadRelative, 390., 844., 1920, 1080);
    let mut touch = |x, phase, ms| {
        pad.process_touches(
            &[TouchPoint {
                id: 1,
                x,
                y: 0.,
                phase,
            }],
            ms,
        )
    };
    touch(20., Began, 0);
    assert!(touch(21., Moved, 20).is_empty());
    assert!(matches!(
        touch(21., Ended, 50).as_slice(),
        [MouseButton { .. }, MouseButton { .. }]
    ));
    touch(20., Began, 500);
    assert!(matches!(touch(23., Moved, 560)[0], MouseMoveRel { .. }));
    assert!(touch(23., Ended, 600).is_empty());
}
