//! The mouse of the host, for a viewer that draws it itself. A mouse inside the picture trails
//! the hand by a whole round trip. Drawn on the viewer's side it moves at once.

use crate::control::{ControlMessage, CursorPlace};
use base64::Engine as _;

/// Shapes larger than this are scaled down. A phone draws them at about a third of it.
const MAX_SIDE: usize = 96;

/// Premultiplied BGRA without the transparent border.
#[derive(Clone, PartialEq, Eq)]
pub struct CursorShape {
    pub id: u32,
    pub width: u16,
    pub height: u16,
    /// The point that clicks, in pixels of the shape. It can lie outside.
    pub hot: (i16, i16),
    /// The width of the shape as a fraction of the streamed display, 0 to 65535.
    pub span: u16,
    pub pixels: Vec<u8>,
}

impl CursorShape {
    /// `across` is the width of the display in pixels of the shape.
    pub fn new(bgra: &[u8], width: usize, height: usize, hot: (i32, i32), across: f64) -> Option<Self> {
        if width == 0 || height == 0 || across <= 0.0 || bgra.len() < width * height * 4 {
            return None;
        }
        let inked = |x: usize, y: usize| bgra[(y * width + x) * 4 + 3] > 0;
        let top = (0..height).find(|&y| (0..width).any(|x| inked(x, y)))?;
        let bottom = (0..height).rfind(|&y| (0..width).any(|x| inked(x, y)))?;
        let left = (0..width).find(|&x| (top..=bottom).any(|y| inked(x, y)))?;
        let right = (0..width).rfind(|&x| (top..=bottom).any(|y| inked(x, y)))?;
        let (w, h) = (right - left + 1, bottom - top + 1);
        let step = w.max(h).div_ceil(MAX_SIDE);
        let (out_w, out_h) = (w.div_ceil(step), h.div_ceil(step));
        let mut pixels = Vec::with_capacity(out_w * out_h * 4);
        for y in 0..out_h {
            for x in 0..out_w {
                let mut sum = [0usize; 4];
                for sy in (y * step..(y + 1) * step).filter(|sy| *sy < h) {
                    for sx in (x * step..(x + 1) * step).filter(|sx| *sx < w) {
                        let at = ((top + sy) * width + left + sx) * 4;
                        for (sum, part) in sum.iter_mut().zip(&bgra[at..at + 4]) {
                            *sum += usize::from(*part);
                        }
                    }
                }
                pixels.extend(sum.map(|sum| (sum / (step * step)) as u8));
            }
        }
        let hot = (
            ((hot.0 - left as i32) / step as i32) as i16,
            ((hot.1 - top as i32) / step as i32) as i16,
        );
        let span = ((out_w * step) as f64 / across * 65535.0).round().clamp(1.0, 65535.0) as u16;
        let mut id = 0x811c_9dc5u32;
        let head = [out_w as u8, out_h as u8, hot.0 as u8, hot.1 as u8, span as u8, (span >> 8) as u8];
        for byte in head.iter().chain(&pixels) {
            id = (id ^ u32::from(*byte)).wrapping_mul(0x0100_0193);
        }
        Some(Self { id: id.max(1), width: out_w as u16, height: out_h as u16, hot, span, pixels })
    }

    pub(crate) fn message(&self) -> ControlMessage {
        ControlMessage::CursorShape {
            id: self.id,
            width: self.width,
            height: self.height,
            hot: self.hot,
            span: self.span,
            pixels: base64::engine::general_purpose::STANDARD.encode(&self.pixels),
        }
    }
}

/// Where the mouse is right now, as a fraction of the streamed display from 0 to 65535.
#[derive(Clone)]
pub struct CursorNow {
    pub place: CursorPlace,
    pub at: (u16, u16),
    pub shape: Option<std::sync::Arc<CursorShape>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: usize, height: usize, inked: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        (0..width * height)
            .flat_map(|i| if inked(i % width, i / width) { [10, 20, 30, 255] } else { [0; 4] })
            .collect()
    }

    #[test]
    fn the_transparent_border_is_not_sent_and_the_hot_spot_stays() {
        let arrow = image(32, 32, |x, y| (4..16).contains(&x) && (2..21).contains(&y));
        let shape = CursorShape::new(&arrow, 32, 32, (4, 2), 1920.0).unwrap();
        assert_eq!((shape.width, shape.height, shape.hot), (12, 19, (0, 0)));
        assert_eq!(shape.span, (12.0f64 / 1920.0 * 65535.0).round() as u16);
        assert_eq!(shape.pixels, [10, 20, 30, 255].repeat(12 * 19));
        // The hot spot of a hand can lie beside its pixels.
        assert_eq!(CursorShape::new(&arrow, 32, 32, (0, 0), 1920.0).unwrap().hot, (-4, -2));
        assert!(CursorShape::new(&image(32, 32, |_, _| false), 32, 32, (0, 0), 1920.0).is_none());
        assert!(CursorShape::new(&arrow[1..], 32, 32, (0, 0), 1920.0).is_none());
    }

    #[test]
    fn the_largest_shape_fits_one_message() {
        let shape = CursorShape::new(&image(512, 512, |_, _| true), 512, 512, (256, 256), 3840.0).unwrap();
        assert!(shape.width <= 96 && shape.height <= 96);
        assert_eq!(shape.span, ((shape.width as f64 * 6.0) / 3840.0 * 65535.0).round() as u16);
        assert!(serde_json::to_vec(&shape.message()).unwrap().len() < crate::control::MAX_CONTROL_FRAME_BYTES / 4);
    }

    #[test]
    fn equal_shapes_share_a_number() {
        let make = |hot| CursorShape::new(&image(32, 32, |x, y| x < 9 && y < 9), 32, 32, hot, 1920.0).unwrap().id;
        assert_eq!(make((0, 0)), make((0, 0)));
        assert_ne!(make((0, 0)), make((4, 4)));
    }
}
