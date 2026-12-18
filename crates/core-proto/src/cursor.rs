//! Reliable ordered cursor shape stream following the single `MAGIC_CURSOR_STREAM` byte.
//! Each frame starts with a tag and a big-endian `u32` sequence number. The
//! remaining fields depend on the tag:
//!
//! ```text
//! 1: hidden marker 0                              (6 bytes total)
//! 2: standard ID                                  (6 bytes total)
//! 3: bitmap hash                                  (13 bytes total)
//! 4: bitmap hash, width, height, hot_x, hot_y, dpi,
//!    codec, payload length, payload               (28-byte header)
//! ```
//!
//! The hash is eight bytes, bitmap metrics are big-endian `u16`, the codec is
//! one byte, and the payload length is a big-endian `u32`. The hash is the
//! first eight bytes of BLAKE3 over `fastdesk/v1/cursor\0`, the ten metric bytes,
//! and row-major straight RGBA. Codec 0 is raw RGBA, 1 is reserved for Zstd,
//! and 2 is zlib. Create a fresh encoder and cache for each stream. On a read,
//! decode, or write failure, discard that stream and its cursor state.

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::core::{
    decompress,
    inflate_flags::{TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF},
    DecompressorOxide,
};
use miniz_oxide::inflate::TINFLStatus;
use std::{collections::VecDeque, sync::Arc};
use tokio::io::{AsyncRead, AsyncReadExt};

pub const MAGIC_CURSOR_STREAM: u8 = 0xFA;

const HIDDEN: u8 = 1;
const STANDARD: u8 = 2;
const CUSTOM_REF: u8 = 3;
const CUSTOM_BITMAP: u8 = 4;
const CODEC_RAW: u8 = 0;
const CODEC_ZLIB: u8 = 2;

const PREFIX_LEN: usize = 5;
const BITMAP_HEADER_LEN: usize = 28;
const MAX_DIMENSION: u16 = 256;
const MAX_PAYLOAD_LEN: usize = MAX_DIMENSION as usize * MAX_DIMENSION as usize * 4;
const CACHE_CAPACITY: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CursorShape {
    Hidden,
    /// IDs 1–14 are Arrow, IBeam, Wait, Cross, UpArrow, SizeNWSE, SizeNESW,
    /// SizeWE, SizeNS, SizeAll, No, Hand, AppStarting, and Help, respectively.
    Standard(u8),
    Custom(Arc<CursorBitmap>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorBitmap {
    pub width: u16,
    pub height: u16,
    pub hot_x: u16,
    pub hot_y: u16,
    /// Host DPI, with 96 representing 100% scale.
    pub dpi: u16,
    /// Row-major straight RGBA, four bytes per pixel without row padding.
    pub rgba: Vec<u8>,
}

impl CursorShape {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Hidden | Self::Standard(1..=14) => Ok(()),
            Self::Standard(id) => Err(format!("unsupported standard cursor ID {id}")),
            Self::Custom(bitmap) => {
                if bitmap.rgba.len() != bitmap.rgba_len()? {
                    return Err("invalid cursor RGBA length".into());
                }
                Ok(())
            }
        }
    }
}

impl CursorBitmap {
    fn rgba_len(&self) -> Result<usize, String> {
        if !(1..=MAX_DIMENSION).contains(&self.width) || !(1..=MAX_DIMENSION).contains(&self.height)
        {
            return Err("cursor dimensions out of range".into());
        }
        if self.hot_x >= self.width || self.hot_y >= self.height {
            return Err("cursor hotspot out of bounds".into());
        }
        if !(48..=960).contains(&self.dpi) {
            return Err("cursor DPI out of range".into());
        }
        Ok(usize::from(self.width) * usize::from(self.height) * 4)
    }

    fn metrics(&self) -> [u8; 10] {
        let mut result = [0; 10];
        let values = [self.width, self.height, self.hot_x, self.hot_y, self.dpi];
        for (bytes, value) in result.chunks_exact_mut(2).zip(values) {
            bytes.copy_from_slice(&value.to_be_bytes());
        }
        result
    }

    fn digest(&self) -> blake3::Hash {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"fastdesk/v1/cursor\0");
        hasher.update(&self.metrics());
        hasher.update(&self.rgba);
        hasher.finalize()
    }
}

type ShapeHash = [u8; 8];

fn shape_hash(digest: blake3::Hash) -> ShapeHash {
    digest.as_bytes()[..8].try_into().unwrap()
}

struct CursorLru<T> {
    entries: VecDeque<(ShapeHash, T)>,
}

impl<T> Default for CursorLru<T> {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
        }
    }
}

impl<T> CursorLru<T> {
    fn remove(&mut self, hash: ShapeHash) -> Option<T> {
        let index = self.entries.iter().position(|(key, _)| *key == hash)?;
        self.entries.remove(index).map(|(_, value)| value)
    }

    fn insert(&mut self, hash: ShapeHash, value: T) -> Option<T> {
        let previous = self.remove(hash);
        if self.entries.len() == CACHE_CAPACITY {
            self.entries.pop_back();
        }
        self.entries.push_front((hash, value));
        previous
    }

    fn get(&mut self, hash: ShapeHash) -> Option<&T> {
        let value = self.remove(hash)?;
        self.entries.push_front((hash, value));
        self.entries.front().map(|(_, value)| value)
    }
}

/// Tracks the last emitted shape and mirrors the cache on the receiving end.
#[derive(Default)]
pub struct CursorEncoder {
    next_seq: u32,
    last_shape: Option<CursorShape>,
    cache: CursorLru<blake3::Hash>,
}

impl CursorEncoder {
    /// Returns a complete frame when the shape changes. Write each returned
    /// frame in order on the same cursor stream.
    pub fn encode(&mut self, shape: &CursorShape) -> Result<Option<Vec<u8>>, String> {
        if self.last_shape.as_ref() == Some(shape) {
            return Ok(None);
        }
        shape.validate()?;

        let packet = match shape {
            CursorShape::Hidden => make_packet(HIDDEN, self.next_seq, &[0]),
            CursorShape::Standard(id) => make_packet(STANDARD, self.next_seq, &[*id]),
            CursorShape::Custom(bitmap) => {
                let digest = bitmap.digest();
                let hash = shape_hash(digest);
                // A truncated hash collision can reuse the key only after a full bitmap.
                if self.cache.insert(hash, digest) == Some(digest) {
                    make_packet(CUSTOM_REF, self.next_seq, &hash)
                } else {
                    let compressed = compress_to_vec_zlib(&bitmap.rgba, 3);
                    let (codec, payload) = if compressed.len() < bitmap.rgba.len() {
                        (CODEC_ZLIB, compressed.as_slice())
                    } else {
                        (CODEC_RAW, bitmap.rgba.as_slice())
                    };
                    let mut packet = Vec::with_capacity(BITMAP_HEADER_LEN + payload.len());
                    packet.push(CUSTOM_BITMAP);
                    packet.extend_from_slice(&self.next_seq.to_be_bytes());
                    packet.extend_from_slice(&hash);
                    packet.extend_from_slice(&bitmap.metrics());
                    packet.push(codec);
                    packet.extend_from_slice(&(payload.len() as u32).to_be_bytes());
                    packet.extend_from_slice(payload);
                    packet
                }
            }
        };

        self.next_seq = self.next_seq.wrapping_add(1);
        self.last_shape = Some(shape.clone());
        Ok(Some(packet))
    }
}

fn make_packet(kind: u8, seq: u32, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(PREFIX_LEN + data.len());
    packet.push(kind);
    packet.extend_from_slice(&seq.to_be_bytes());
    packet.extend_from_slice(data);
    packet
}

fn header_len(kind: u8) -> Result<usize, String> {
    match kind {
        HIDDEN | STANDARD => Ok(6),
        CUSTOM_REF => Ok(13),
        CUSTOM_BITMAP => Ok(BITMAP_HEADER_LEN),
        _ => Err(format!("unsupported cursor frame kind {kind}")),
    }
}

struct BitmapHeader {
    bitmap: CursorBitmap,
    rgba_len: usize,
    payload_len: usize,
    codec: u8,
}

impl BitmapHeader {
    fn parse(header: &[u8]) -> Result<Self, String> {
        let u16_at = |offset| u16::from_be_bytes([header[offset], header[offset + 1]]);
        let bitmap = CursorBitmap {
            width: u16_at(13),
            height: u16_at(15),
            hot_x: u16_at(17),
            hot_y: u16_at(19),
            dpi: u16_at(21),
            rgba: Vec::new(),
        };
        let rgba_len = bitmap.rgba_len()?;
        let codec = header[23];
        let payload_len = u32::from_be_bytes(header[24..28].try_into().unwrap()) as usize;
        match codec {
            CODEC_RAW if payload_len == rgba_len => {}
            CODEC_ZLIB if (1..=MAX_PAYLOAD_LEN).contains(&payload_len) => {}
            CODEC_RAW | CODEC_ZLIB => return Err("invalid cursor bitmap payload length".into()),
            _ => return Err(format!("unsupported cursor bitmap codec {codec}")),
        }
        Ok(Self {
            bitmap,
            rgba_len,
            payload_len,
            codec,
        })
    }

    fn decode(mut self, payload: &[u8]) -> Result<CursorBitmap, String> {
        if payload.len() != self.payload_len {
            return Err("invalid cursor bitmap frame length".into());
        }
        self.bitmap.rgba = if self.codec == CODEC_RAW {
            payload.to_vec()
        } else {
            let mut rgba = vec![0; self.rgba_len];
            let (status, consumed, produced) = decompress(
                &mut DecompressorOxide::new(),
                payload,
                &mut rgba,
                0,
                TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
            );
            if (status, consumed, produced) != (TINFLStatus::Done, payload.len(), self.rgba_len) {
                return Err("invalid compressed cursor bitmap".into());
            }
            rgba
        };
        Ok(self.bitmap)
    }
}

/// Holds the 64 most recently received or referenced custom cursor bitmaps.
#[derive(Default)]
pub struct CursorShapeCache {
    next_seq: Option<u32>,
    cache: CursorLru<Arc<CursorBitmap>>,
}

impl CursorShapeCache {
    pub fn decode(&mut self, packet: &[u8]) -> Result<CursorShape, String> {
        let kind = *packet.first().ok_or("empty cursor frame")?;
        let header_len = header_len(kind)?;
        if packet.len() < header_len || (kind != CUSTOM_BITMAP && packet.len() != header_len) {
            return Err("invalid cursor frame length".into());
        }
        let seq = u32::from_be_bytes(packet[1..PREFIX_LEN].try_into().unwrap());
        if self.next_seq.is_some_and(|expected| seq != expected) {
            return Err("out-of-order cursor frame".into());
        }

        let shape = match kind {
            HIDDEN if packet[5] == 0 => CursorShape::Hidden,
            STANDARD => {
                let shape = CursorShape::Standard(packet[5]);
                shape.validate()?;
                shape
            }
            CUSTOM_REF => {
                let hash = packet[5..13].try_into().unwrap();
                let bitmap = self
                    .cache
                    .get(hash)
                    .ok_or("unknown cursor bitmap reference")?;
                CursorShape::Custom(Arc::clone(bitmap))
            }
            CUSTOM_BITMAP => {
                let hash: ShapeHash = packet[5..13].try_into().unwrap();
                let bitmap =
                    BitmapHeader::parse(&packet[..header_len])?.decode(&packet[header_len..])?;
                if shape_hash(bitmap.digest()) != hash {
                    return Err("cursor bitmap hash mismatch".into());
                }
                let bitmap = Arc::new(bitmap);
                self.cache.insert(hash, Arc::clone(&bitmap));
                CursorShape::Custom(bitmap)
            }
            _ => return Err("invalid hidden cursor marker".into()),
        };

        self.next_seq = Some(seq.wrapping_add(1));
        Ok(shape)
    }
}

/// Reads one complete frame after the caller reads the stream magic byte.
pub async fn read_cursor_packet<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut header = [0; BITMAP_HEADER_LEN];
    header[0] = reader.read_u8().await.map_err(|err| err.to_string())?;
    // Waiting for a shape change is unbounded. After the first byte,
    // a stalled partial record must release the last displayed pointer.
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let header_len = header_len(header[0])?;
        reader
            .read_exact(&mut header[1..header_len])
            .await
            .map_err(|err| err.to_string())?;
        let payload_len = if header[0] == CUSTOM_BITMAP {
            BitmapHeader::parse(&header)?.payload_len
        } else {
            0
        };

        let mut packet = Vec::with_capacity(header_len + payload_len);
        packet.extend_from_slice(&header[..header_len]);
        if payload_len > 0 {
            packet.resize(header_len + payload_len, 0);
            reader
                .read_exact(&mut packet[header_len..])
                .await
                .map_err(|err| err.to_string())?;
        }
        Ok(packet)
    })
    .await
    .map_err(|_| "incomplete cursor frame timed out".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[tokio::test]
    async fn partial_record_times_out_after_tag_instead_of_stalling_the_stream() {
        use tokio::io::AsyncWriteExt;
        let (mut wire, mut reader) = tokio::io::duplex(8);
        wire.write_all(&[STANDARD, 0, 0]).await.unwrap();
        let err = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            read_cursor_packet(&mut reader),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert!(err.contains("timed out"));
    }

    #[derive(Deserialize)]
    struct GoldenStream {
        stream_magic_hex: String,
        frames: Vec<GoldenFrame>,
    }

    #[derive(Deserialize)]
    struct GoldenFrame {
        shape: GoldenShape,
        frame_hex: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum GoldenShape {
        Hidden,
        Standard(u8),
        Custom {
            width: u16,
            height: u16,
            hot_x: u16,
            hot_y: u16,
            dpi: u16,
            rgba_hex: String,
        },
    }

    impl From<GoldenShape> for CursorShape {
        fn from(shape: GoldenShape) -> Self {
            match shape {
                GoldenShape::Hidden => Self::Hidden,
                GoldenShape::Standard(id) => Self::Standard(id),
                GoldenShape::Custom {
                    width,
                    height,
                    hot_x,
                    hot_y,
                    dpi,
                    rgba_hex,
                } => Self::Custom(Arc::new(CursorBitmap {
                    width,
                    height,
                    hot_x,
                    hot_y,
                    dpi,
                    rgba: hex::decode(rgba_hex).unwrap(),
                })),
            }
        }
    }

    #[tokio::test]
    async fn shared_golden_stream() {
        let golden: GoldenStream =
            serde_json::from_str(include_str!("../tests/fixtures/cursor_v1.json")).unwrap();
        let mut stream = hex::decode(golden.stream_magic_hex).unwrap();
        let frames: Vec<_> = golden
            .frames
            .into_iter()
            .map(|frame| (frame.shape.into(), hex::decode(frame.frame_hex).unwrap()))
            .collect();
        for (_, packet) in &frames {
            stream.extend_from_slice(packet);
        }

        let mut reader = stream.as_slice();
        assert_eq!(reader.read_u8().await.unwrap(), MAGIC_CURSOR_STREAM);
        let mut encoder = CursorEncoder::default();
        let mut golden_cache = CursorShapeCache::default();
        let mut encoded_cache = CursorShapeCache::default();
        for (shape, expected) in frames {
            let packet = read_cursor_packet(&mut reader).await.unwrap();
            assert_eq!(packet, expected);
            assert_eq!(golden_cache.decode(&packet).unwrap(), shape);

            let encoded = encoder.encode(&shape).unwrap().unwrap();
            if expected[0] == CUSTOM_BITMAP && expected[23] == CODEC_ZLIB {
                // Valid zlib encoders can produce different byte streams for the same image.
                assert_eq!(encoded[..24], expected[..24]);
            } else {
                assert_eq!(encoded, expected);
            }
            assert_eq!(encoded_cache.decode(&encoded).unwrap(), shape);
        }
        assert!(reader.is_empty());
    }

    fn pixel(value: u8) -> CursorBitmap {
        CursorBitmap {
            width: 1,
            height: 1,
            hot_x: 0,
            hot_y: 0,
            dpi: 96,
            rgba: vec![value, 0, 0, 128],
        }
    }

    fn encode_bitmap(bitmap: CursorBitmap, seq: u32, encoder: &mut CursorEncoder) -> Vec<u8> {
        let packet = encoder
            .encode(&CursorShape::Custom(Arc::new(bitmap)))
            .unwrap()
            .unwrap();
        assert_eq!(packet[1..PREFIX_LEN], seq.to_be_bytes());
        packet
    }

    #[test]
    fn dedup_keeps_sequence_and_accepted_changes_round_trip() {
        let mut encoder = CursorEncoder::default();
        let mut cache = CursorShapeCache::default();
        let originals = [CursorShape::Hidden, CursorShape::Standard(14)];
        for shape in originals {
            let packet = encoder.encode(&shape).unwrap().unwrap();
            assert_eq!(packet.len(), 6);
            assert_eq!(cache.decode(&packet).unwrap(), shape);
            assert!(encoder.encode(&shape).unwrap().is_none());
        }
        let packet = encode_bitmap(pixel(1), 2, &mut encoder);
        assert_eq!(
            cache.decode(&packet).unwrap(),
            CursorShape::Custom(Arc::new(pixel(1)))
        );
        let same = CursorShape::Custom(Arc::new(pixel(1)));
        assert!(encoder.encode(&same).unwrap().is_none());
        let mut invalid = pixel(2);
        invalid.rgba.pop();
        assert!(encoder
            .encode(&CursorShape::Custom(Arc::new(invalid)))
            .is_err());
        assert!(encoder.encode(&CursorShape::Standard(0)).is_err());
        let packet = encode_bitmap(pixel(2), 3, &mut encoder);
        assert_eq!(
            cache.decode(&packet).unwrap(),
            CursorShape::Custom(Arc::new(pixel(2)))
        );
    }

    #[test]
    fn sequence_wrap_rejects_gaps_duplicates_and_reordering() {
        let mut encoder = CursorEncoder {
            next_seq: u32::MAX,
            ..Default::default()
        };
        let mut cache = CursorShapeCache::default();
        let last = encoder.encode(&CursorShape::Hidden).unwrap().unwrap();
        let first = encoder.encode(&CursorShape::Standard(1)).unwrap().unwrap();
        let second = encoder.encode(&CursorShape::Standard(2)).unwrap().unwrap();
        assert_eq!(last[1..PREFIX_LEN], u32::MAX.to_be_bytes());
        assert_eq!(first[1..PREFIX_LEN], 0_u32.to_be_bytes());
        assert_eq!(cache.decode(&last).unwrap(), CursorShape::Hidden);
        assert!(cache.decode(&last).is_err());
        assert!(cache.decode(&second).is_err());
        assert_eq!(cache.decode(&first).unwrap(), CursorShape::Standard(1));
        assert!(cache.decode(&last).is_err());
        assert_eq!(cache.decode(&second).unwrap(), CursorShape::Standard(2));
    }

    #[test]
    fn cache_reference_touches_lru_and_evicted_shape_retransmits() {
        let mut encoder = CursorEncoder::default();
        let mut cache = CursorShapeCache::default();
        for value in 0..CACHE_CAPACITY as u8 {
            let packet = encode_bitmap(pixel(value), u32::from(value), &mut encoder);
            assert_eq!(packet[0], CUSTOM_BITMAP);
            cache.decode(&packet).unwrap();
        }
        let reference = encode_bitmap(pixel(0), 64, &mut encoder);
        assert_eq!((reference[0], reference.len()), (CUSTOM_REF, 13));
        assert!(CursorShapeCache::default().decode(&reference).is_err());
        assert_eq!(
            cache.decode(&reference).unwrap(),
            CursorShape::Custom(Arc::new(pixel(0)))
        );
        cache
            .decode(&encode_bitmap(pixel(64), 65, &mut encoder))
            .unwrap();

        let evicted_hash = shape_hash(pixel(1).digest());
        assert!(cache
            .decode(&make_packet(CUSTOM_REF, 66, &evicted_hash))
            .is_err());
        let recent = encode_bitmap(pixel(0), 66, &mut encoder);
        assert_eq!(recent[0], CUSTOM_REF);
        cache.decode(&recent).unwrap();
        let restored = encode_bitmap(pixel(1), 67, &mut encoder);
        assert_eq!(restored[0], CUSTOM_BITMAP);
        assert_eq!(
            cache.decode(&restored).unwrap(),
            CursorShape::Custom(Arc::new(pixel(1)))
        );
        assert_eq!(cache.cache.entries.len(), CACHE_CAPACITY);
    }

    #[test]
    fn hash_covers_metadata() {
        let original = CursorBitmap {
            width: 2,
            height: 2,
            rgba: vec![55; 16],
            ..pixel(0)
        };
        let mut encoder = CursorEncoder::default();
        let base = encode_bitmap(original.clone(), 0, &mut encoder);
        for (index, bitmap) in [
            CursorBitmap {
                dpi: 120,
                ..original.clone()
            },
            CursorBitmap {
                hot_x: 1,
                ..original.clone()
            },
            CursorBitmap {
                hot_y: 1,
                ..original.clone()
            },
            CursorBitmap {
                width: 1,
                height: 4,
                ..original
            },
        ]
        .into_iter()
        .enumerate()
        {
            let packet = encode_bitmap(bitmap, index as u32 + 1, &mut encoder);
            assert_eq!(packet[0], CUSTOM_BITMAP);
            assert_ne!(packet[5..13], base[5..13]);
        }
    }

    #[test]
    fn rejects_corrupt_frames_and_invalid_bitmap_metadata() {
        let bitmap = encode_bitmap(pixel(22), 0, &mut CursorEncoder::default());
        let mut cache = CursorShapeCache::default();
        for packet in [
            vec![],
            make_packet(99, 0, &[0]),
            make_packet(STANDARD, 0, &[0]),
            make_packet(STANDARD, 0, &[15]),
            make_packet(STANDARD, 0, &[1, 0]),
            make_packet(HIDDEN, 0, &[1]),
        ] {
            assert!(cache.decode(&packet).is_err());
        }
        for len in 1..bitmap.len() {
            assert!(cache.decode(&bitmap[..len]).is_err());
        }
        for (offset, replacement) in [
            (5, bitmap[5] ^ 1),   // hash
            (13, 2),              // width > 256
            (16, 0),              // zero height
            (18, 1),              // hotspot on the right edge
            (20, 1),              // hotspot on the bottom edge
            (22, 47),             // DPI < 48
            (21, 4),              // DPI > 960
            (23, 1),              // reserved codec
            (27, 3),              // incorrect raw length
            (28, bitmap[28] ^ 1), // RGBA hash mismatch
        ] {
            let mut packet = bitmap.clone();
            packet[offset] = replacement;
            assert!(
                cache.decode(&packet).is_err(),
                "accepted mutation at byte {offset}"
            );
        }
        assert!(cache.decode(&bitmap).is_ok());
    }

    #[test]
    fn rejects_bad_zlib_checksum_trailing_bytes_and_inexact_output() {
        let bitmap = CursorBitmap {
            width: 32,
            height: 32,
            rgba: vec![23; 32 * 32 * 4],
            ..pixel(0)
        };
        let mut packet = encode_bitmap(bitmap, 0, &mut CursorEncoder::default());
        assert_eq!(packet[23], CODEC_ZLIB);
        let mut cache = CursorShapeCache::default();
        *packet.last_mut().unwrap() ^= 1;
        assert!(cache.decode(&packet).is_err());
        *packet.last_mut().unwrap() ^= 1;
        assert!(cache.decode(&packet).is_ok());

        let mut cache = CursorShapeCache::default();
        for payload_len in [31 * 32 * 4, 33 * 32 * 4] {
            let payload = compress_to_vec_zlib(&vec![23; payload_len], 3);
            let mut wrong_output = packet[..BITMAP_HEADER_LEN].to_vec();
            wrong_output[24..28].copy_from_slice(&(payload.len() as u32).to_be_bytes());
            wrong_output.extend_from_slice(&payload);
            assert!(cache.decode(&wrong_output).is_err());
        }
        packet.push(0);
        let payload_len = (packet.len() - BITMAP_HEADER_LEN) as u32;
        packet[24..28].copy_from_slice(&payload_len.to_be_bytes());
        assert!(cache.decode(&packet).is_err());
    }

    #[tokio::test]
    async fn reader_rejects_oversize_payload_before_reading_it() {
        let bitmap = CursorBitmap {
            width: MAX_DIMENSION,
            height: MAX_DIMENSION,
            rgba: vec![0; MAX_PAYLOAD_LEN],
            ..pixel(0)
        };
        let mut packet = encode_bitmap(bitmap.clone(), 0, &mut CursorEncoder::default());
        let decoded = CursorShapeCache::default().decode(&packet).unwrap();
        assert_eq!(decoded, CursorShape::Custom(Arc::new(bitmap)));
        packet[24..28].copy_from_slice(&u32::MAX.to_be_bytes());
        let mut reader = packet.as_slice();
        assert_eq!(
            read_cursor_packet(&mut reader).await.unwrap_err(),
            "invalid cursor bitmap payload length"
        );
        assert_eq!(reader, &packet[BITMAP_HEADER_LEN..]);
    }
}
