use fastdesk_core_proto::control::CoreInputEvent as Input;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Move,
    Click,
    RightClick,
    DoubleClick,
    Drag,
    Scroll,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mouse {
    pub frame_id: String,
    action: Action,
    x: u16,
    y: u16,
    to_x: Option<u16>,
    to_y: Option<u16>,
    dx: Option<i16>,
    dy: Option<i16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    pub frame_id: String,
    key: String,
    #[serde(default)]
    modifiers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Text {
    pub frame_id: String,
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Connect {
    pub device: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    pub device: Option<String>,
    pub command: String,
    pub cwd: Option<String>,
    pub wait_seconds: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    pub device: Option<String>,
    pub command_id: String,
    pub wait_seconds: Option<u64>,
    #[serde(default)]
    pub stop: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SendFile {
    pub device: Option<String>,
    pub path: String,
    pub folder: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GetFile {
    pub device: Option<String>,
    pub path: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Request {
    Devices {},
    Connect(Connect),
    Screenshot {},
    Mouse(Mouse),
    TypeText(Text),
    Key(Key),
    RunCommand(Run),
    CheckCommand(Check),
    SendFile(SendFile),
    GetFile(GetFile),
    Release {},
}

impl Mouse {
    pub fn is_drag(&self) -> bool {
        matches!(self.action, Action::Drag)
    }

    pub fn events(&self, w: u16, h: u16) -> Option<Vec<Input>> {
        let abs = |x, y| {
            (x < w && y < h).then_some(Input::MouseMoveAbs {
                x: x as i16,
                y: y as i16,
                ref_w: w,
                ref_h: h,
            })
        };
        if (!matches!(self.action, Action::Drag) && (self.to_x.is_some() || self.to_y.is_some()))
            || (!matches!(self.action, Action::Scroll) && (self.dx.is_some() || self.dy.is_some()))
        {
            return None;
        }
        let mut events = vec![abs(self.x, self.y)?];
        match self.action {
            Action::Move => {}
            Action::Drag => {
                let (tx, ty) = (self.to_x?, self.to_y?);
                if (tx, ty) == (self.x, self.y) {
                    return None;
                }
                abs(tx, ty)?;
                events.push(Input::MouseButton {
                    button: 1,
                    down: true,
                });
                // The client sends these points on separate ticks. A single
                // batch would coalesce consecutive absolute moves at both ends.
                let distance = self.x.abs_diff(tx).max(self.y.abs_diff(ty));
                let steps = i32::from(distance.div_ceil(24).clamp(4, 18));
                for i in 1..=steps {
                    let at = |a: u16, b: u16| {
                        (i32::from(a) + (i32::from(b) - i32::from(a)) * i / steps) as u16
                    };
                    events.push(abs(at(self.x, tx), at(self.y, ty))?);
                }
                events.push(Input::MouseButton {
                    button: 1,
                    down: false,
                });
            }
            Action::Scroll => {
                let (dx, dy) = (self.dx.unwrap_or(0), self.dy.unwrap_or(0));
                if dx == 0 && dy == 0 || !(-20..=20).contains(&dx) || !(-20..=20).contains(&dy) {
                    return None;
                }
                events.push(Input::MouseScroll {
                    vertical: -120 * dy,
                    horizontal: 120 * dx,
                });
            }
            _ => {
                let button = if matches!(self.action, Action::RightClick) {
                    3
                } else {
                    1
                };
                let count = if matches!(self.action, Action::DoubleClick) {
                    2
                } else {
                    1
                };
                for _ in 0..count {
                    events.extend([true, false].map(|down| Input::MouseButton { button, down }));
                }
            }
        }
        Some(events)
    }
}

fn vk(name: &str) -> Option<u16> {
    let upper = name.to_ascii_uppercase();
    Some(match upper.as_str() {
        "BACKSPACE" => 8,
        "TAB" => 9,
        "ENTER" | "RETURN" => 13,
        "ESCAPE" | "ESC" => 27,
        "SPACE" => 32,
        "PAGEUP" => 33,
        "PAGEDOWN" => 34,
        "END" => 35,
        "HOME" => 36,
        "LEFT" | "ARROWLEFT" => 37,
        "UP" | "ARROWUP" => 38,
        "RIGHT" | "ARROWRIGHT" => 39,
        "DOWN" | "ARROWDOWN" => 40,
        "DELETE" => 46,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0] as u16,
        s if s.starts_with('F') => {
            0x6f + s[1..]
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=12).contains(n))?
        }
        _ => return None,
    })
}

impl Key {
    pub fn events(&self) -> Option<Vec<Input>> {
        let key = vk(&self.key)?;
        let mut modifiers = Vec::new();
        let mut mask = 0;
        let event = |vk, down, mods| Input::Key {
            vk,
            scancode: 0,
            down,
            mods,
        };
        let mut events = Vec::new();
        for name in &self.modifiers {
            let (code, flag) = match name.as_str() {
                "shift" => (0xa0, 1),
                "ctrl" => (0xa2, 2),
                "alt" => (0xa4, 4),
                "meta" => (0x5b, 8),
                _ => return None,
            };
            if mask & flag != 0 {
                return None;
            }
            mask |= flag;
            modifiers.push((code, flag));
            events.push(event(code, true, mask));
        }
        events.extend([true, false].map(|down| event(key, down, mask)));
        for (code, flag) in modifiers.into_iter().rev() {
            mask &= !flag;
            events.push(event(code, false, mask));
        }
        Some(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn bounded_coordinates_and_balanced_buttons() {
        let mut m: Mouse = serde_json::from_value(
            json!({"frame_id":"1","action":"drag","x":62,"y":7,"to_x":1,"to_y":46}),
        )
        .unwrap();
        let e = m.events(63, 47).unwrap();
        assert!(matches!(
            e[..],
            [
                Input::MouseMoveAbs {
                    ref_w: 63,
                    ref_h: 47,
                    ..
                },
                Input::MouseButton { down: true, .. },
                ..,
                Input::MouseMoveAbs { x: 1, y: 46, .. },
                Input::MouseButton { down: false, .. }
            ]
        ));
        assert!(m.is_drag());
        assert!(e.len() >= 7);
        let mut last = (62, 7);
        for event in &e[2..e.len() - 1] {
            let Input::MouseMoveAbs { x, y, .. } = *event else {
                panic!("unexpected drag event")
            };
            assert!(x < last.0 && y > last.1);
            last = (x, y);
        }
        assert_eq!(last, (1, 46));
        m.to_y = Some(47);
        assert!(m.events(63, 47).is_none());
        m.action = Action::Click;
        assert!(m.events(63, 47).is_none());
        for dx in [-32768, -21, 21, 32767] {
            let scroll: Mouse = serde_json::from_value(
                json!({"frame_id":"1","action":"scroll","x":2,"y":1,"dx":dx}),
            )
            .unwrap();
            assert!(scroll.events(63, 47).is_none());
        }
    }
    #[test]
    fn shortcuts_are_atomic_and_cannot_hold_keys() {
        let mut k: Key =
            serde_json::from_value(json!({"frame_id":"1","key":"z","modifiers":["ctrl","shift"]}))
                .unwrap();
        let e = k.events().unwrap();
        assert!(matches!(
            e[..],
            [
                _,
                _,
                Input::Key {
                    vk: 90,
                    down: true,
                    mods: 3,
                    ..
                },
                Input::Key {
                    vk: 90,
                    down: false,
                    ..
                },
                _,
                Input::Key {
                    vk: 0xa2,
                    down: false,
                    mods: 0,
                    ..
                }
            ]
        ));
        k.modifiers.push("ctrl".into());
        assert!(k.events().is_none());
        assert!(serde_json::from_value::<Request>(
            json!({"name":"screenshot","arguments":{"host":"unexpected"}})
        )
        .is_err());
    }
}
