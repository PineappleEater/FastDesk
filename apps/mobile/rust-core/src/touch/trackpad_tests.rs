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
fn fast_swipes_scale_with_the_display_and_dragging_matches_apple_curve() {
    let swipe = |ms, width, drag| stroke(120, ms, width, 1., drag);
    assert!(swipe(6000, 1920, false) < swipe(1000, 1920, false));
    assert!(swipe(6000, 3840, true) < swipe(1000, 3840, true));
    let fast = swipe(200, 2560, false);
    let drag = swipe(200, 2560, true);
    assert!(swipe(1000, 2560, false) < fast);
    assert_eq!(drag, fast);
    assert!(swipe(200, 1920, false) < fast && fast < swipe(200, 3840, false));
    assert!((1500..1800).contains(&fast), "fast={fast}");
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
        let first = touch(30., Moved, 20);
        assert!(matches!(first.as_slice(), [MouseMoveRel { dx: 200.., dy: 0 }]), "{mode:?}: {first:?}");
        let rev = touch(28., Moved, 28);
        assert!(matches!(rev.as_slice(), [MouseMoveRel { dx: -5..=-1, dy: 0 }]), "{mode:?}: {rev:?}");
        touch(5., Moved, 44);
        let paused = touch(3., Moved, 240);
        assert!(matches!(paused.as_slice(), [MouseMoveRel { dx: -3..=-1, dy: 0 }]), "{mode:?}: {paused:?}");
        assert!(touch(3., Ended, 260).is_empty());
        touch(40., Began, 280);
        let next = touch(42., Moved, 320);
        assert!(matches!(next.as_slice(), [MouseMoveRel { dx: 1..=3, dy: 0 }]), "{mode:?}: {next:?}");
        assert!(touch(42., Ended, 350).is_empty());
    }
}

#[test]
fn intermittent_subpixel_steps_accumulate_without_cross_axis_drift() {
    let mut motion = super::PointerMotion::new(0);
    let mut distance = 0;
    for i in 1..=20 {
        let (dx, dy) = motion.translate((0.25, 0.), i * 100, 2560, 1.);
        distance += dx;
        assert_eq!(dy, 0);
    }
    assert_eq!(distance, 5);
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
        [MouseButton { action: 7, button: 1 }]
    ));
    assert_eq!(touch(20., Began, 500), [MouseButton { action: 8, button: 1 }]);
    assert!(matches!(touch(23., Moved, 560)[0], MouseMoveRel { .. }));
    assert!(touch(23., Ended, 600).is_empty());
}
fn contact(id: u32, x: f32, y: f32, phase: super::TouchPhase) -> TouchPoint {
    TouchPoint { id, x, y, phase }
}

fn drag_to_edge() -> TouchInputTranslator {
    let mut pad = TouchInputTranslator::new(FullTrackpad, 390., 844., 2560, 1600);
    pad.set_gesture_metrics(180, 10., 20., 300, 48., 2.4);
    for (ms, phase) in [(0, Began), (40, Ended), (130, Began)] {
        let events = pad.process_touches(&[contact(1, 180., 400., phase)], ms);
        assert_eq!(events.as_slice(), if phase == Ended {
            &[MouseButton { action: 7, button: 1 }][..]
        } else {
            &[]
        });
    }
    assert!(pad.tick_long_press(320).is_empty());
    let movement = pad.process_touches(&[contact(1, 384., 400., Moved)], 500);
    assert!(matches!(
        movement.as_slice(),
        [MouseMoveRel { dx: 1.., .. }]
    ));
    pad
}

#[test]
fn direct_swipe_never_becomes_drag_even_after_a_pause() {
    for scale in [1., 3.] {
        let mut pad = TouchInputTranslator::new(DirectTouch, 400. * scale, 300. * scale, 800, 600);
        pad.trackpad_units_per_point = scale;
        for (x, ms, phase) in [
            (20., 0, Began),
            (36., 32, Moved),
            (100., 450, Moved),
            (100., 470, Ended),
            (42., 500, Began),
            (90., 525, Ended),
        ] {
            let evs = pad.process_touches(&[contact(1, x * scale, 100., phase)], ms);
            assert!(evs.iter().all(|ev| matches!(ev, MouseMoveAbs { .. } | HighResScroll { .. })));
            if phase == Moved {
                assert_eq!(evs.len(), 1);
            }
        }
    }
}

#[test]
fn deliberate_drag_anchors_on_original_target_and_long_press_waits_for_lift() {
    let mut pad = TouchInputTranslator::new(DirectTouch, 400., 300., 800, 600);
    pad.process_touches(&[contact(1, 80., 100., Began)], 0);
    assert!(pad.tick_long_press(550).is_empty());
    let movement = pad.process_touches(&[contact(1, 140., 100., Moved)], 620);
    assert!(matches!(
        movement.as_slice(),
        [
            MouseMoveAbs { x: 160, .. },
            MouseButton {
                action: 7,
                button: 1
            },
            MouseMoveAbs { x: 280, .. }
        ]
    ));
    assert_eq!(
        pad.process_touches(&[contact(1, 140., 100., Ended)], 680),
        [
            MouseMoveAbs {
                x: 280,
                y: 200,
                ref_w: 800,
                ref_h: 600
            },
            MouseButton {
                action: 8,
                button: 1
            }
        ]
    );
    pad.process_touches(&[contact(2, 80., 100., Began)], 1000);
    assert!(pad.tick_long_press(1500).is_empty());
    assert!(matches!(
        pad.process_touches(&[contact(2, 80., 100., Ended)], 1600)
            .as_slice(),
        [
            MouseMoveAbs { .. },
            MouseButton {
                action: 7,
                button: 3
            },
            MouseButton {
                action: 8,
                button: 3
            }
        ]
    ));
}

#[test]
fn tap_then_hold_drags_with_a_single_press_on_every_surface() {
    for mode in [TrackpadRelative, FullTrackpad, DirectTouch] {
        let mut pad = TouchInputTranslator::new(mode, 390., 844., 390, 844);
        pad.process_touches(&[contact(1, 180., 400., Began)], 0);
        let first = pad.process_touches(&[contact(1, 180., 400., Ended)], 50);
        assert_eq!(first.last(), Some(&MouseButton { action: 7, button: 1 }));
        assert!(pad.needs_release_tick());
        assert!(pad.process_touches(&[contact(2, 190., 404., Began)], 110).is_empty());
        assert!(pad.process_touches(&[contact(2, 194., 404., Moved)], 120).is_empty());
        let movement = pad.process_touches(&[contact(2, 214., 404., Moved)], 145);
        if mode == DirectTouch {
            // It continues from the spot of the tap instead of jumping to the finger.
            assert!(matches!(movement.as_slice(), [MouseMoveAbs { x: 204, y: 400, .. }]), "{movement:?}");
        } else {
            assert!(matches!(movement.as_slice(), [MouseMoveRel { dx: 1.., .. }]));
        }
        assert!(pad.tick_long_press(900).is_empty());
        let end = pad.process_touches(&[contact(2, 214., 404., Ended)], 950);
        assert_eq!(end.last(), Some(&MouseButton { action: 8, button: 1 }));
        assert!(!pad.needs_release_tick());
    }
}

#[test]
fn zoomed_desktop_edges_reach_the_centre_but_never_cross_it() {
    let mut pad = TouchInputTranslator::new(TrackpadRelative, 400., 800., 1600, 900);
    pad.apply_pinch_pan(2., -1000., -1000.);
    assert_eq!((pad.pan_x, pad.pan_y), (-400., -225.));
    assert_eq!(pad.view_to_stream_coords(200., 400.), (1600, 900));
    pad.set_viewport(800., 400., 1600, 900);
    pad.apply_pinch_pan(1., 2000., 2000.);
    assert_eq!(pad.view_to_stream_coords(400., 200.), (0, 0));
    pad.apply_pinch_pan(0.5, 2000., 2000.);
    assert_eq!((pad.pan_x, pad.pan_y), (0., 0.));
}

#[test]
fn full_trackpad_never_shows_an_empty_strip() {
    // A picture lower than the view stays centred until it is tall enough to fill it.
    let mut pad = TouchInputTranslator::new(FullTrackpad, 400., 800., 1600, 900);
    pad.apply_pinch_pan(2., -1000., -1000.);
    assert_eq!((pad.pan_x, pad.pan_y), (-200., 0.));
    pad.apply_pinch_pan(2., -1000., -1000.);
    assert_eq!((pad.pan_x, pad.pan_y), (-600., -50.));
    pad.apply_pinch_pan(0.5, 0., 0.);
    assert_eq!((pad.pan_x, pad.pan_y), (-200., 0.));
}

#[test]
fn edge_lift_rejoins_on_new_finger_without_jump_or_another_press() {
    let mut pad = drag_to_edge();
    assert!(pad
        .process_touches(&[contact(1, 384., 400., Ended)], 520)
        .is_empty());
    assert!(pad.needs_release_tick());
    assert!(pad.tick_long_press(720).is_empty());
    assert!(pad
        .process_touches(&[contact(8, 40., 410., Began)], 780)
        .is_empty());
    assert!(!pad.needs_release_tick());
    assert!(matches!(
        pad.process_touches(&[contact(8, 48., 410., Moved)], 840)
            .as_slice(),
        [MouseMoveRel { dx: 1..=20, dy: 0 }]
    ));
    assert_eq!(
        pad.process_touches(&[contact(8, 50., 410., Ended)], 880),
        [MouseButton {
            action: 8,
            button: 1
        }]
    );
    assert!(pad.tick_long_press(1200).is_empty());
}

#[test]
fn overlapping_fingers_change_hands_without_wheel_or_button_events() {
    let mut pad = drag_to_edge();
    for points in [
        vec![contact(1, 384., 400., Moved), contact(3, 42., 400., Began)],
        vec![contact(3, 50., 400., Moved)],
        vec![contact(3, 52., 400., Moved), contact(1, 384., 400., Ended)],
    ] {
        assert!(pad.process_touches(&points, 540).is_empty());
    }
    assert!(matches!(
        pad.process_touches(&[contact(3, 56., 400., Moved)], 600)
            .as_slice(),
        [MouseMoveRel { dx: 1..=8, dy: 0 }]
    ));
    assert_eq!(
        pad.process_touches(&[contact(3, 56., 400., Cancelled)], 630),
        [MouseButton {
            action: 8,
            button: 1
        }]
    );
}

#[test]
fn pending_edge_hold_releases_exactly_once_on_timeout_switch_or_cancel() {
    for test in 0..4 {
        let mut pad = drag_to_edge();
        pad.process_touches(&[contact(1, 384., 400., Ended)], 520);
        let released = match test {
            0 => pad.tick_long_press(900),
            1 => pad.set_mode_releasing(DirectTouch),
            2 => pad.process_touches(&[contact(1, 384., 400., Cancelled)], 600),
            _ => pad.process_touches(&[contact(2, 80., 380., Began)], 1000),
        };
        assert_eq!(
            released,
            [MouseButton {
                action: 8,
                button: 1
            }]
        );
        assert!(pad.tick_long_press(1100).is_empty());
        assert!(!pad.needs_release_tick());
    }
}

#[test]
fn wheel_displacement_is_density_and_refresh_rate_independent() {
    fn scroll(scale: f32, count: u64, duration: u64) -> i32 {
        let mut pad =
            TouchInputTranslator::new(FullTrackpad, 390. * scale, 844. * scale, 2560, 1600);
        pad.trackpad_units_per_point = scale;
        let mut wheel = 0;
        for i in 0..=count {
            let phase = if i == 0 { Began } else { Moved };
            let pt = |id, x: f32| {
                contact(
                    id,
                    (x) * scale,
                    (125. + 120. * i as f32 / count as f32) * scale,
                    phase,
                )
            };
            for e in pad.process_touches(&[pt(1, 370.)], duration * i / count) {
                let HighResScroll {
                    delta_v,
                    delta_h: 0,
                } = e
                else {
                    panic!("{e:?}")
                };
                wheel += i32::from(delta_v);
            }
        }
        wheel
    }
    let slow = scroll(1., 60, 1200);
    let fast = scroll(1., 12, 200);
    assert_eq!(slow, 288);
    assert_eq!(fast, slow);
    assert!((fast - scroll(3., 24, 200)).abs() < 12);
    println!("120 pt wheel units: 1.2s={slow}, 0.2s={fast}");
}

#[test]
fn bottom_pad_accelerates_like_a_mac_trackpad_and_scales_with_zoom() {
    let swipe = |units: f32, duration: u64, zoom: f32| {
        let mut pad = TouchInputTranslator::new(
            TrackpadRelative,
            400. * units,
            300. * units,
            1920,
            1080,
        );
        pad.trackpad_units_per_point = units;
        pad.set_display_scale(3.);
        pad.apply_pinch_pan(zoom, 0., 0.);
        let point = |x, phase| contact(1, x * units, 380. * units, phase);
        pad.process_touches(&[point(80., Began)], 0);
        let steps = (duration / 8).max(4);
        let mut total = 0i32;
        for i in 1..=steps {
            let x = 80. + 60. * i as f32 / steps as f32;
            for event in pad.process_touches(&[point(x, Moved)], duration * i / steps) {
                let MouseMoveRel { dx, dy: 0 } = event else {
                    panic!("{event:?}")
                };
                total += i32::from(dx);
            }
        }
        assert!(pad.process_touches(&[point(140., Ended)], duration).is_empty());
        total
    };
    let slow_1 = swipe(1., 1000, 1.);
    let fast_1 = swipe(1., 60, 1.);
    let fast_3 = swipe(3., 60, 1.);
    let fast_z2 = swipe(1., 60, 2.);
    assert!(fast_1 > slow_1 * 3, "fast={fast_1} slow={slow_1}");
    assert!((fast_1 - fast_3).abs() * 20 <= fast_1, "fast_1={fast_1} fast_3={fast_3}");
    assert!((fast_1 - fast_z2 * 2).abs() * 20 <= fast_1, "fast_1={fast_1} fast_z2={fast_z2}");
}

#[test]
fn slow_pinch_anchors_the_video_and_panning_does_not_send_scroll_or_click() {
    for mode in [TrackpadRelative, DirectTouch, FullTrackpad] {
        let mut pad = TouchInputTranslator::new(mode, 400., 300., 800, 600);
        let pair = |x, y, r, phase| [contact(1, x - r, y, phase), contact(2, x + r, y, phase)];
        let target = pad.view_to_stream_coords(150., 150.);
        pad.process_touches(&pair(150., 150., 50., Began), 0);
        for i in 1..=50 {
            let events = pad.process_touches(&pair(150., 150., 50. + i as f32, Moved), i * 10);
            assert!(events.iter().all(|ev| matches!(ev, ViewportChanged { .. })));
        }
        assert!((pad.zoom - 2.).abs() < 0.001);
        assert_eq!(target, pad.view_to_stream_coords(150., 150.));
        assert!(pad
            .process_touches(&pair(150., 150., 100., Ended), 520)
            .is_empty());
        pad.process_touches(&pair(150., 150., 50., Began), 600);
        let moved = pad.process_touches(&pair(170., 160., 50., Moved), 650);
        assert!(matches!(moved.as_slice(), [ViewportChanged { .. }]));
        assert_eq!(target, pad.view_to_stream_coords(170., 160.));
        // Pinching after a pan must not reapply the displacement.
        pad.process_touches(&pair(170., 160., 70., Moved), 670);
        assert_eq!(target, pad.view_to_stream_coords(170., 160.));
        assert!(pad
            .process_touches(&pair(170., 160., 70., Ended), 700)
            .is_empty());
        if mode == TrackpadRelative {
            let before = (pad.zoom, pad.pan_x, pad.pan_y);
            pad.process_touches(&pair(150., 350., 50., Began), 810);
            let moved = pad.process_touches(&pair(150., 370., 80., Moved), 850);
            assert!(matches!(
                moved.as_slice(),
                [HighResScroll { delta_v: 1.., .. }]
            ));
            assert!(pad
                .process_touches(&pair(150., 370., 80., Ended), 880)
                .is_empty());
            assert_eq!(before, (pad.zoom, pad.pan_x, pad.pan_y));
        }
    }
}

#[test]
fn bottom_pad_uses_the_phone_edge_for_drag_handoff() {
    for (end_y, edge) in [(470., false), (599., true)] {
        let mut pad = TouchInputTranslator::new(TrackpadRelative, 400., 300., 800, 600);
        pad.input_height = 600.;
        for (ms, phase) in [(0, Began), (40, Ended), (130, Began)] {
            pad.process_touches(&[contact(1, 180., 400., phase)], ms);
        }
        assert!(pad.tick_long_press(700).is_empty());
        pad.process_touches(&[contact(1, 180., end_y, Moved)], 810);
        pad.process_touches(&[contact(1, 180., end_y, Ended)], 850);
        assert_eq!(pad.needs_release_tick(), edge);
    }
}

#[test]
fn side_pad_scroll_and_handoff_use_the_right_strip_not_the_video_edge() {
    for (end_x, edge) in [(620., true), (746., false), (859., true)] {
        let mut pad = TouchInputTranslator::new(TrackpadRelative, 620., 400., 1920, 1080);
        pad.input_width = 860.;
        pad.input_height = 400.;
        pad.apply_pinch_pan(2., 0., 0.);
        let pair = |y, phase| [contact(1, 690., y, phase), contact(2, 780., y, phase)];
        pad.process_touches(&pair(130., Began), 0);
        assert!(matches!(
            pad.process_touches(&pair(150., Moved), 40).as_slice(),
            [HighResScroll { delta_v: 1.., .. }]
        ));
        assert!(pad.process_touches(&pair(150., Ended), 80).is_empty());
        assert_eq!((pad.zoom, pad.pan_x, pad.pan_y), (2., 0., 0.));
        for (ms, phase) in [(200, Began), (240, Ended), (310, Began)] {
            pad.process_touches(&[contact(3, 700., 210., phase)], ms);
        }
        assert!(pad.tick_long_press(850).is_empty());
        pad.process_touches(&[contact(3, end_x, 210., Moved)], 900);
        pad.process_touches(&[contact(3, end_x, 210., Ended)], 920);
        assert_eq!(pad.needs_release_tick(), edge);
    }
}

#[test]
fn two_helpers_pan_and_zoom_during_selection_then_original_finger_resumes() {
    for mode in [DirectTouch, TrackpadRelative, FullTrackpad] {
        let mut pad = TouchInputTranslator::new(mode, 600., 400., 1200, 800);
        let mut started = Vec::new();
        if mode != DirectTouch {
            pad.process_touches(&[contact(7, 200., 220., Began)], 0);
            started = pad.process_touches(&[contact(7, 200., 220., Ended)], 30);
        }
        pad.process_touches(&[contact(9, 200., 220., Began)], 100);
        started.extend(pad.process_touches(&[contact(9, 240., 220., Moved)], 650));
        assert!(started.contains(&MouseButton { action: 7, button: 1 }));
        for (id, x) in [(2, 200.), (5, 400.)] {
            assert!(pad.process_touches(&[contact(id, x, 200., Began)], 700).is_empty());
        }
        let change = pad.process_touches(&[
            contact(9, 230., 210., Moved), contact(2, 100., 200., Moved),
            contact(5, 500., 200., Moved)
        ], 730);
        assert!(matches!(change.as_slice(), [ViewportChanged { zoom, .. }] if *zoom == 2.));
        let change = pad.process_touches(&[contact(2, 110., 230., Moved), contact(5, 510., 230., Moved)], 760);
        assert!(matches!(change.as_slice(), [ViewportChanged { pan_x, pan_y, .. }] if *pan_x == 10. && *pan_y == 30.));
        assert!(pad.process_touches(&[contact(5, 510., 230., Ended), contact(2, 110., 230., Ended)], 800).is_empty());
        let resume = pad.process_touches(&[contact(9, 260., 210., Moved)], 820);
        if mode == DirectTouch {
            assert!(matches!(resume.as_slice(), [MouseMoveAbs { x: 510, y: 440, .. }]));
        } else {
            assert!(matches!(resume.as_slice(), [MouseMoveRel { dx: 1.., .. }]));
        }
        let end = pad.process_touches(&[contact(9, 260., 210., Ended)], 840);
        assert_eq!(end.last(), Some(&MouseButton { action: 8, button: 1 }));
        assert!(pad.tick_long_press(2000).is_empty());
    }
}

#[test]
fn losing_drag_owner_releases_once_and_suppresses_the_remaining_pair() {
    for phase in [Ended, Cancelled] {
        let mut pad = drag_to_edge();
        pad.process_touches(&[contact(2, 100., 280., Began), contact(3, 160., 280., Began)], 510);
        let stop = pad.process_touches(&[contact(1, 384., 400., phase)], 550);
        assert_eq!(stop, [MouseButton { action: 8, button: 1 }]);
        assert!(pad.process_touches(&[contact(2, 100., 280., Ended), contact(3, 160., 280., Ended)], 570).is_empty());
    }
}

#[test]
fn a_picture_that_two_fingers_let_go_coasts_to_its_border() {
    for mode in [TrackpadRelative, FullTrackpad, DirectTouch] {
        let mut pad = TouchInputTranslator::new(mode, 400., 300., 1600, 1200);
        assert!(pad.coast_picture(10., 10.).is_none());
        pad.apply_pinch_pan(2., 0., 0.);
        let moved = |event| match event {
            Some(super::MoonlightInputEvent::ViewportChanged { pan_x, pan_y, .. }) => Some((pan_x, pan_y)),
            _ => None,
        };
        assert_eq!(moved(pad.coast_picture(150., -20.)), Some((150., -20.)));
        assert_eq!(moved(pad.coast_picture(150., -20.)), Some((200., -40.)));
        assert_eq!(moved(pad.coast_picture(150., 0.)), None);
        assert_eq!(moved(pad.coast_picture(f32::NAN, 0.)), None);
    }
}

#[test]
fn only_the_mouse_takes_the_picture_past_its_border() {
    let mut pad = TouchInputTranslator::new(FullTrackpad, 400., 300., 1600, 1200);
    // The whole desktop is in view, so there is nothing to follow.
    pad.follow(70., 70.);
    assert_eq!((pad.pan_x, pad.pan_y), (0., 0.));
    pad.apply_pinch_pan(2., 500., 0.);
    assert_eq!((pad.pan_x, pad.pan_y), (200., 0.));
    pad.follow(272., -222.);
    assert_eq!((pad.pan_x, pad.pan_y), (272., -222.));
    // Fingers do not make it jump back, and take it no further.
    pad.apply_pinch_pan(1., 30., 10.);
    assert_eq!((pad.pan_x, pad.pan_y), (272., -212.));
    pad.apply_pinch_pan(1., -40., -50.);
    assert_eq!((pad.pan_x, pad.pan_y), (232., -212.));
    pad.apply_pinch_pan(1., -100., 100.);
    pad.apply_pinch_pan(1., 500., -500.);
    assert_eq!((pad.pan_x, pad.pan_y), (200., -150.));
    // The whole picture again, without a strip.
    pad.follow(272., 0.);
    pad.apply_pinch_pan(0.1, 0., 0.);
    assert_eq!((pad.zoom, pad.pan_x, pad.pan_y), (1., 0., 0.));
}
