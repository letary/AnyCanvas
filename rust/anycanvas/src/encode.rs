//! PNG and JPEG encoding of straight RGBA8 pixels, top row first.
//!
//! The PNG container is written here over `miniz_oxide`'s deflate; JPEG comes from `jpeg-encoder`.
//! Every entry returns `None` for a zero size or one that does not match the pixels.

use jpeg_encoder::{ColorType, Encoder};

/// Straight RGBA8, top row first. None for a size that does not match `rgba` or is zero.
pub fn png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    check(rgba, width, height)?;
    // PNG caps each dimension at 2^31 - 1.
    if width > i32::MAX as u32 || height > i32::MAX as u32 {
        return None;
    }

    // An opaque image is written as RGB: a quarter less data to filter and deflate.
    let opaque = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let rgb: Vec<u8>;
    let (pixels, bpp, color_type) = if opaque {
        rgb = rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
        (rgb.as_slice(), 3, 2)
    } else {
        (rgba, 4, 6)
    };

    let stride = width as usize * bpp;
    let mut raw = Vec::with_capacity(height as usize * (stride + 1));
    let zero = vec![0; stride];
    let mut best = vec![0; stride];
    let mut cand = vec![0; stride];
    let mut prev = zero.as_slice();
    for row in pixels.chunks_exact(stride) {
        let mut best_kind = 0;
        let mut best_cost = u64::MAX;
        for kind in 0..5 {
            filter(kind, row, prev, bpp, &mut cand);
            let cost = cand.iter().map(|&v| u64::from((v as i8).unsigned_abs())).sum();
            if cost < best_cost {
                best_cost = cost;
                best_kind = kind;
                std::mem::swap(&mut best, &mut cand);
            }
        }
        raw.push(best_kind);
        raw.extend_from_slice(&best);
        prev = row;
    }
    let data = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);

    let mut ihdr = [0; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = color_type;
    // compression, filter method and interlace stay 0.

    let mut out = Vec::with_capacity(data.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    chunk(&mut out, b"IHDR", &ihdr);
    // A chunk's length must stay below 2^31.
    for part in data.chunks(1 << 30) {
        chunk(&mut out, b"IDAT", part);
    }
    chunk(&mut out, b"IEND", &[]);
    Some(out)
}

/// quality 1..=100 (clamped); alpha is ignored, as stb does.
pub fn jpeg(rgba: &[u8], width: u32, height: u32, quality: u8) -> Option<Vec<u8>> {
    check(rgba, width, height)?;
    // JPEG stores each dimension in 16 bits.
    let w = u16::try_from(width).ok()?;
    let h = u16::try_from(height).ok()?;
    let mut out = Vec::new();
    Encoder::new(&mut out, quality.clamp(1, 100))
        .encode(rgba, w, h, ColorType::Rgba)
        .ok()?;
    Some(out)
}

/// Some when the size is nonzero and `rgba` holds exactly that many pixels.
fn check(rgba: &[u8], width: u32, height: u32) -> Option<()> {
    let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    (len != 0 && len == rgba.len()).then_some(())
}

/// Writes `row` through PNG filter `kind` (0 none, 1 sub, 2 up, 3 average, 4 Paeth) into `out`.
fn filter(kind: u8, row: &[u8], prev: &[u8], bpp: usize, out: &mut [u8]) {
    for i in 0..row.len() {
        let a = if i >= bpp { row[i - bpp] } else { 0 };
        let b = prev[i];
        let c = if i >= bpp { prev[i - bpp] } else { 0 };
        let predict = match kind {
            0 => 0,
            1 => a,
            2 => b,
            3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
            _ => paeth(a, b, c),
        };
        out[i] = row[i].wrapping_sub(predict);
    }
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let pa = (p - i16::from(a)).abs();
    let pb = (p - i16::from(b)).abs();
    let pc = (p - i16::from(c)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// CRC-32 (ISO 3309), as PNG chunks carry it.
fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut n = 0;
        while n < 256 {
            let mut c = n as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            table[n] = c;
            n += 1;
        }
        table
    };
    !bytes.iter().fold(!0u32, |c, &b| TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8))
}
