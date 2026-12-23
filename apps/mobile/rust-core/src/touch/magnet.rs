//! A finger is wider than most desktop buttons. When a tap lands on an empty spot right beside
//! something small, such as an icon or a label, the click goes to that instead.
//!
//! This looks only at the brightness of the picture around the tap, so it works for every
//! program and needs nothing from the computer.

/// Contrast that separates something drawn from the background.
const CONTRAST: i16 = 22;
/// Largest variation within the spot under the finger that still counts as empty.
const FLAT: i16 = 10;

/// Part of a picture, one brightness value per pixel, row by row.
pub struct Patch<'a> {
    pub luma: &'a [u8],
    pub width: usize,
    pub height: usize,
}

/// Half the side of the patch to look at, for a reach in the same unit.
pub fn patch_radius(reach: f32) -> usize {
    (reach * 4.0).ceil() as usize
}

/// Where to click instead of `(x, y)`, or `None` to leave the tap alone. `reach` is the longest
/// distance in pixels, about a millimetre and a half on the glass.
pub fn attract(patch: &Patch, x: usize, y: usize, reach: f32) -> Option<(usize, usize)> {
    let (w, h) = (patch.width, patch.height);
    if x >= w || y >= h || patch.luma.len() < w * h || !(2.0..=200.0).contains(&reach) {
        return None;
    }
    let at = |x: usize, y: usize| i16::from(patch.luma[y * w + x]);
    let spot = (reach / 8.0).ceil() as usize;
    let (mut low, mut high) = (255, 0);
    for py in y.saturating_sub(spot)..=(y + spot).min(h - 1) {
        for px in x.saturating_sub(spot)..=(x + spot).min(w - 1) {
            low = low.min(at(px, py));
            high = high.max(at(px, py));
        }
    }
    if high - low > FLAT {
        return None; // The finger is already on something.
    }
    let background = (low + high) / 2;

    // Every drawn shape with a pixel within reach, nearest first.
    let distance = |px: usize, py: usize| (px as f32 - x as f32).hypot(py as f32 - y as f32);
    let r = reach.ceil() as usize;
    let mut near: Vec<(f32, usize, usize)> = Vec::new();
    for py in y.saturating_sub(r)..=(y + r).min(h - 1) {
        for px in x.saturating_sub(r)..=(x + r).min(w - 1) {
            let d = distance(px, py);
            if d <= reach && (at(px, py) - background).abs() > CONTRAST {
                near.push((d, px, py));
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut seen = vec![false; w * h];
    let mut stack = Vec::new();
    for (d, px, py) in near {
        if seen[py * w + px] {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (px, py, px, py);
        seen[py * w + px] = true;
        stack.push((px, py));
        while let Some((cx, cy)) = stack.pop() {
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx);
            y1 = y1.max(cy);
            for ny in cy.saturating_sub(1)..=(cy + 1).min(h - 1) {
                for nx in cx.saturating_sub(1)..=(cx + 1).min(w - 1) {
                    let i = ny * w + nx;
                    if !seen[i] && (at(nx, ny) - background).abs() > CONTRAST {
                        seen[i] = true;
                        stack.push((nx, ny));
                    }
                }
            }
        }
        // Along the way from the finger, a button ends within the patch. A panel, a photo or
        // the next pane does not. A thin line only separates things.
        let sideways = (px as f32 - x as f32).abs() >= (py as f32 - y as f32).abs();
        let (depth, across, open) = if sideways {
            (x1 - x0 + 1, y1 - y0 + 1, if px > x { x1 == w - 1 } else { x0 == 0 })
        } else {
            (y1 - y0 + 1, x1 - x0 + 1, if py > y { y1 == h - 1 } else { y0 == 0 })
        };
        let line = (reach / 6.0).max(2.0);
        if open || (depth as f32 <= line && across as f32 > reach) {
            continue;
        }
        // Step inside: past the outline of a button or into the middle of a letter.
        let inside = (reach * 0.4).min(depth as f32 * 0.5);
        let scale = (d + inside) / d.max(1.0);
        let to = |from: usize, p: usize, lo: usize, hi: usize| {
            ((from as f32 + (p as f32 - from as f32) * scale).round() as usize).clamp(lo, hi)
        };
        return Some((to(x, px, x0, x1), to(y, py, y0, y1)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 160;

    fn canvas(shapes: &[(usize, usize, usize, usize, u8)]) -> Vec<u8> {
        let mut luma = vec![30u8; W * W];
        for &(x, y, w, h, v) in shapes {
            for py in y..(y + h).min(W) {
                luma[py * W + x..py * W + (x + w).min(W)].fill(v);
            }
        }
        luma
    }

    fn tap(luma: &[u8], x: usize, y: usize) -> Option<(usize, usize)> {
        attract(&Patch { luma, width: W, height: W }, x, y, 20.0)
    }

    #[test]
    fn a_tap_beside_an_icon_reaches_it() {
        let icon = canvas(&[(80, 70, 20, 20, 220)]);
        let (x, y) = tap(&icon, 66, 80).unwrap();
        assert!((82..100).contains(&x) && y == 80, "{x} {y}");
        assert_eq!(tap(&icon, 90, 80), None, "already on it");
        assert_eq!(tap(&icon, 50, 80), None, "too far away");
        // The outline of a button counts as the whole button.
        let mut outline = canvas(&[(80, 60, 50, 30, 120)]);
        for py in 62..88 {
            outline[py * W + 82..py * W + 128].fill(30);
        }
        assert!(tap(&outline, 70, 75).is_some_and(|(x, _)| x > 82));
    }

    #[test]
    fn lines_panels_and_empty_pages_leave_the_tap_alone() {
        assert_eq!(tap(&canvas(&[]), 80, 80), None);
        assert_eq!(tap(&canvas(&[(0, 90, W, 1, 90)]), 80, 80), None, "divider between rows");
        assert_eq!(tap(&canvas(&[(0, 90, W, W, 90)]), 80, 80), None, "the next pane");
        let noise: Vec<u8> = (0..W * W).map(|i| (i * 37 % 251) as u8).collect();
        assert_eq!(tap(&noise, 80, 80), None, "a photo");
        assert_eq!(attract(&Patch { luma: &[0; 10], width: W, height: W }, 80, 80, 20.0), None);
    }
}
