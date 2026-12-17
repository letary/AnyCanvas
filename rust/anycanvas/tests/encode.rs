#![cfg(feature = "encode")]
//! The encoder, checked by decoding what it wrote with independent decoders.

use anycanvas::encode;
use std::io::Cursor;

/// Deterministic noise (xorshift32).
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut s = seed;
    (0..len)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as u8
        })
        .collect()
}

fn opaque(mut rgba: Vec<u8>) -> Vec<u8> {
    rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    rgba
}

/// Decodes a PNG back to straight RGBA8; also returns whether it was stored as RGB.
fn decode_png(bytes: &[u8]) -> (Vec<u8>, u32, u32, bool) {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    let rgb = match info.color_type {
        png::ColorType::Rgb => true,
        png::ColorType::Rgba => false,
        other => panic!("unexpected color type {other:?}"),
    };
    buf.truncate(info.line_size * info.height as usize);
    let rgba = if rgb {
        buf.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
    } else {
        buf
    };
    (rgba, info.width, info.height, rgb)
}

fn png_round_trip(rgba: &[u8], width: u32, height: u32) -> bool {
    let bytes = encode::png(rgba, width, height).unwrap();
    let (back, w, h, rgb) = decode_png(&bytes);
    assert_eq!((w, h), (width, height));
    assert!(back == rgba, "pixels differ at {width}x{height}");
    rgb
}

#[test]
fn png_opaque_is_rgb_and_exact() {
    let rgba = opaque(noise(32 * 24 * 4, 1));
    assert!(png_round_trip(&rgba, 32, 24));
}

#[test]
fn png_translucent_is_rgba_and_exact() {
    let mut rgba = opaque(noise(17 * 9 * 4, 2));
    rgba[4 * 40 + 3] = 128;
    assert!(!png_round_trip(&rgba, 17, 9));
}

#[test]
fn png_one_pixel() {
    assert!(png_round_trip(&[10, 20, 30, 255], 1, 1));
    assert!(!png_round_trip(&[10, 20, 30, 0], 1, 1));
}

#[test]
fn png_wide_single_row() {
    let rgba = noise(5000 * 4, 3);
    png_round_trip(&rgba, 5000, 1);
}

#[test]
fn png_noise() {
    let rgba = noise(301 * 157 * 4, 4);
    assert!(!png_round_trip(&rgba, 301, 157));
}

#[test]
fn png_smooth_compresses() {
    // A gradient filters to near-constant rows: far below the raw size.
    let (w, h) = (256u32, 256u32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| [(i % w) as u8, (i / w) as u8, 128, 255])
        .collect();
    let bytes = encode::png(&rgba, w, h).unwrap();
    assert!(bytes.len() < rgba.len() / 20, "{} bytes", bytes.len());
    assert!(png_round_trip(&rgba, w, h));
}

#[test]
fn jpeg_round_trip_within_tolerance() {
    let (w, h) = (64u32, 48u32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            [(x * 4) as u8, (y * 5) as u8, ((x + y) * 2) as u8, 7] // alpha is ignored
        })
        .collect();
    let bytes = encode::jpeg(&rgba, w, h, 90).unwrap();
    let mut decoder = zune_jpeg::JpegDecoder::new(Cursor::new(&bytes));
    let rgb = decoder.decode().unwrap();
    let info = decoder.info().unwrap();
    assert_eq!((u32::from(info.width), u32::from(info.height)), (w, h));
    assert_eq!(rgb.len(), (w * h * 3) as usize);
    let mut total = 0u64;
    for (a, b) in rgba.as_chunks::<4>().0.iter().zip(rgb.as_chunks::<3>().0) {
        for c in 0..3 {
            let d = a[c].abs_diff(b[c]);
            assert!(d <= 24, "channel off by {d}");
            total += u64::from(d);
        }
    }
    let mean = total as f64 / (w * h * 3) as f64;
    assert!(mean < 3.0, "mean error {mean}");
}

#[test]
fn jpeg_quality_is_clamped() {
    let rgba = opaque(noise(8 * 8 * 4, 5));
    assert!(encode::jpeg(&rgba, 8, 8, 0).is_some());
    assert!(encode::jpeg(&rgba, 8, 8, 255).is_some());
}

#[test]
fn bad_sizes_give_none() {
    let rgba = vec![0; 16];
    assert!(encode::png(&rgba, 0, 4).is_none());
    assert!(encode::png(&rgba, 2, 3).is_none());
    assert!(encode::png(&[], 0, 0).is_none());
    assert!(encode::png(&rgba, u32::MAX, u32::MAX).is_none());
    assert!(encode::jpeg(&rgba, 4, 0, 80).is_none());
    assert!(encode::jpeg(&rgba, 3, 1, 80).is_none());
    assert!(encode::jpeg(&rgba, u32::MAX, u32::MAX, 80).is_none());
    // JPEG keeps each dimension in 16 bits.
    let wide = vec![0; 70_000 * 4];
    assert!(encode::jpeg(&wide, 70_000, 1, 80).is_none());
    assert!(encode::png(&wide, 70_000, 1).is_some());
}
