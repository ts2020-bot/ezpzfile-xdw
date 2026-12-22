//! CCITT T.4 1D (MH) pages: DocuWorks kind 8 (high compression scans).
//!
//! The kind 8 payload (field 0x86) is a bit stream: each line is prefixed by
//! an EOL (`000000000001`), a T.4 1D run-length line of `0x87` x `0x88`
//! pixels, and the picture ends with RTC (six EOLs) and zero padding.  The
//! pixel rows are stored at 200 dpi across and 100 dpi down (0x8b/0x8c =
//! 7874/3937 px/m), so the picture is stretched to the object's box, which is
//! what the caller's matrix does.

use crate::gfx::{Image, ImageData};

// Tables from CCITT T.4 (RFC 804 Table 1a/1b/2a/2b/3), entries
// (code, bits, run), sorted by (bits, code).
static WHITE_TERM: &[(u16, u8, u16)] = &[
    (0x0007, 4, 2),
    (0x0008, 4, 3),
    (0x000b, 4, 4),
    (0x000c, 4, 5),
    (0x000e, 4, 6),
    (0x000f, 4, 7),
    (0x0007, 5, 10),
    (0x0008, 5, 11),
    (0x0013, 5, 8),
    (0x0014, 5, 9),
    (0x0003, 6, 13),
    (0x0007, 6, 1),
    (0x0008, 6, 12),
    (0x002a, 6, 16),
    (0x002b, 6, 17),
    (0x0034, 6, 14),
    (0x0035, 6, 15),
    (0x0003, 7, 22),
    (0x0004, 7, 23),
    (0x0008, 7, 20),
    (0x000c, 7, 19),
    (0x0013, 7, 26),
    (0x0017, 7, 21),
    (0x0018, 7, 28),
    (0x0024, 7, 27),
    (0x0027, 7, 18),
    (0x0028, 7, 24),
    (0x002b, 7, 25),
    (0x0002, 8, 29),
    (0x0003, 8, 30),
    (0x0004, 8, 45),
    (0x0005, 8, 46),
    (0x000a, 8, 47),
    (0x000b, 8, 48),
    (0x0012, 8, 33),
    (0x0013, 8, 34),
    (0x0014, 8, 35),
    (0x0015, 8, 36),
    (0x0016, 8, 37),
    (0x0017, 8, 38),
    (0x001a, 8, 31),
    (0x001b, 8, 32),
    (0x0024, 8, 53),
    (0x0025, 8, 54),
    (0x0028, 8, 39),
    (0x0029, 8, 40),
    (0x002a, 8, 41),
    (0x002b, 8, 42),
    (0x002c, 8, 43),
    (0x002d, 8, 44),
    (0x0032, 8, 61),
    (0x0033, 8, 62),
    (0x0034, 8, 63),
    (0x0035, 8, 0),
    (0x004a, 8, 59),
    (0x004b, 8, 60),
    (0x0052, 8, 49),
    (0x0053, 8, 50),
    (0x0054, 8, 51),
    (0x0055, 8, 52),
    (0x0058, 8, 55),
    (0x0059, 8, 56),
    (0x005a, 8, 57),
    (0x005b, 8, 58),
];
static WHITE_MAKEUP: &[(u16, u8, u16)] = &[
    (0x0012, 5, 128),
    (0x001b, 5, 64),
    (0x0017, 6, 192),
    (0x0018, 6, 1664),
    (0x0037, 7, 256),
    (0x0036, 8, 320),
    (0x0037, 8, 384),
    (0x0064, 8, 448),
    (0x0065, 8, 512),
    (0x0067, 8, 640),
    (0x0068, 8, 576),
    (0x0098, 9, 1472),
    (0x0099, 9, 1536),
    (0x009a, 9, 1600),
    (0x009b, 9, 1728),
    (0x00cc, 9, 704),
    (0x00cd, 9, 768),
    (0x00d2, 9, 832),
    (0x00d3, 9, 896),
    (0x00d4, 9, 960),
    (0x00d5, 9, 1024),
    (0x00d6, 9, 1088),
    (0x00d7, 9, 1152),
    (0x00d8, 9, 1216),
    (0x00d9, 9, 1280),
    (0x00da, 9, 1344),
    (0x00db, 9, 1408),
];
static BLACK_TERM: &[(u16, u8, u16)] = &[
    (0x0002, 2, 3),
    (0x0003, 2, 2),
    (0x0002, 3, 1),
    (0x0003, 3, 4),
    (0x0002, 4, 6),
    (0x0003, 4, 5),
    (0x0003, 5, 7),
    (0x0004, 6, 9),
    (0x0005, 6, 8),
    (0x0004, 7, 10),
    (0x0005, 7, 11),
    (0x0007, 7, 12),
    (0x0004, 8, 13),
    (0x0007, 8, 14),
    (0x0018, 9, 15),
    (0x0008, 10, 18),
    (0x0017, 10, 16),
    (0x0018, 10, 17),
    (0x0037, 10, 0),
    (0x0017, 11, 24),
    (0x0018, 11, 25),
    (0x0028, 11, 23),
    (0x0037, 11, 22),
    (0x0067, 11, 19),
    (0x0068, 11, 20),
    (0x006c, 11, 21),
    (0x0024, 12, 52),
    (0x0027, 12, 55),
    (0x0028, 12, 56),
    (0x002b, 12, 59),
    (0x002c, 12, 60),
    (0x0037, 12, 53),
    (0x0038, 12, 54),
    (0x0052, 12, 50),
    (0x0053, 12, 51),
    (0x0054, 12, 44),
    (0x0055, 12, 45),
    (0x0056, 12, 46),
    (0x0057, 12, 47),
    (0x0058, 12, 57),
    (0x0059, 12, 58),
    (0x005a, 12, 61),
    (0x0064, 12, 48),
    (0x0065, 12, 49),
    (0x0066, 12, 62),
    (0x0067, 12, 63),
    (0x0068, 12, 30),
    (0x0069, 12, 31),
    (0x006a, 12, 32),
    (0x006b, 12, 33),
    (0x006c, 12, 40),
    (0x006d, 12, 41),
    (0x00ca, 12, 26),
    (0x00cb, 12, 27),
    (0x00cc, 12, 28),
    (0x00cd, 12, 29),
    (0x00d2, 12, 34),
    (0x00d3, 12, 35),
    (0x00d4, 12, 36),
    (0x00d5, 12, 37),
    (0x00d6, 12, 38),
    (0x00d7, 12, 39),
    (0x00da, 12, 42),
    (0x00db, 12, 43),
];
static BLACK_MAKEUP: &[(u16, u8, u16)] = &[
    (0x000f, 10, 64),
    (0x0033, 12, 320),
    (0x0034, 12, 384),
    (0x0035, 12, 448),
    (0x005b, 12, 256),
    (0x00c8, 12, 128),
    (0x00c9, 12, 192),
    (0x004a, 13, 640),
    (0x004b, 13, 704),
    (0x004c, 13, 768),
    (0x004d, 13, 832),
    (0x0052, 13, 1280),
    (0x0053, 13, 1344),
    (0x0054, 13, 1408),
    (0x0055, 13, 1472),
    (0x005a, 13, 1536),
    (0x005b, 13, 1600),
    (0x0064, 13, 1664),
    (0x0065, 13, 1728),
    (0x006c, 13, 512),
    (0x006d, 13, 576),
    (0x0072, 13, 896),
    (0x0073, 13, 960),
    (0x0074, 13, 1024),
    (0x0075, 13, 1088),
    (0x0076, 13, 1152),
    (0x0077, 13, 1216),
];
static EXT_MAKEUP: &[(u16, u8, u16)] = &[
    (0x0008, 11, 1792),
    (0x000c, 11, 1856),
    (0x000d, 11, 1920),
    (0x0012, 12, 1984),
    (0x0013, 12, 2048),
    (0x0014, 12, 2112),
    (0x0015, 12, 2176),
    (0x0016, 12, 2240),
    (0x0017, 12, 2304),
    (0x001c, 12, 2368),
    (0x001d, 12, 2432),
    (0x001e, 12, 2496),
    (0x001f, 12, 2560),
];

fn mask(n: u32) -> u32 {
    if n >= 32 {
        u32::MAX
    } else {
        (1u32 << n) - 1
    }
}

/// MSB-first bit reader with a rolling accumulator.
struct Bits<'a> {
    d: &'a [u8],
    byte: usize,
    acc: u32,
    n: u32,
}

impl<'a> Bits<'a> {
    fn new(d: &'a [u8]) -> Bits<'a> {
        Bits { d, byte: 0, acc: 0, n: 0 }
    }
    fn refill(&mut self) {
        while self.n <= 16 && self.byte < self.d.len() {
            self.acc = ((self.acc & mask(self.n)) << 8) | self.d[self.byte] as u32;
            self.byte += 1;
            self.n += 8;
        }
    }
    /// The next `l` bits (zero past the end), without consuming them.
    fn peek(&mut self, l: u32) -> u32 {
        if self.n < l {
            self.refill();
        }
        if self.n >= l {
            (self.acc >> (self.n - l)) & mask(l)
        } else {
            (self.acc << (l - self.n)) & mask(l)
        }
    }
    fn skip(&mut self, l: u32) {
        if self.n < l {
            self.refill();
        }
        if self.n >= l {
            self.n -= l;
            self.acc &= mask(self.n);
        } else {
            self.acc = 0;
            self.n = 0;
        }
    }
    fn left(&self) -> i64 {
        (self.d.len() as i64) * 8 - (self.byte as i64) * 8 + self.n as i64
    }
}

/// Look up a code in a prefix-free table: the first entry that matches the
/// bits ahead is the code (no code is a prefix of another).
fn lookup(tab: &[(u16, u8, u16)], b: &mut Bits) -> Option<(u16, u8)> {
    for &(code, len, run) in tab {
        if b.peek(len as u32) == code as u32 {
            return Some((run, len));
        }
    }
    None
}

/// Skip padding zeros and consume one EOL.  False when a non-zero bit shows
/// up before the EOL (a decoding error) or the data runs out.
fn find_eol(b: &mut Bits) -> bool {
    loop {
        if b.left() < 12 {
            return false;
        }
        if b.peek(12) == 1 {
            b.skip(12);
            return true;
        }
        if b.peek(1) != 0 {
            return false;
        }
        b.skip(1);
    }
}

/// Decode one T.4 1D line into `row` (1 = black; the caller clears it).
fn decode_line(b: &mut Bits, width: usize, row: &mut [u8]) -> bool {
    let mut x = 0usize;
    let mut white = true;
    let mut guard = 0u32;
    while x < width {
        guard += 1;
        if guard > 1_000_000 {
            return false;
        }
        let mut total = 0usize;
        loop {
            let makeup = if white { WHITE_MAKEUP } else { BLACK_MAKEUP };
            if let Some((run, len)) = lookup(makeup, b) {
                total += run as usize;
                b.skip(len as u32);
                continue;
            }
            if let Some((run, len)) = lookup(EXT_MAKEUP, b) {
                total += run as usize;
                b.skip(len as u32);
                continue;
            }
            let term = if white { WHITE_TERM } else { BLACK_TERM };
            if let Some((run, len)) = lookup(term, b) {
                total += run as usize;
                b.skip(len as u32);
                break;
            }
            return false;
        }
        if !white {
            let end = (x + total).min(width);
            for v in row[x..end].iter_mut() {
                *v = 1;
            }
        }
        x += total;
        white = !white;
    }
    true
}

/// Decode a kind 8 payload (already expanded) of `width` x `height` pixels.
/// An RGBA picture, white paper and black ink (gamma 0).
pub fn decode(data: &[u8], width: u32, height: u32) -> Result<Image, String> {
    if width == 0 || height == 0 || width > 30000 || height > 30000 {
        return Err(format!("t4: bad size {width}x{height}"));
    }
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![255u8; w * h * 4];
    let mut row = vec![0u8; w];
    let mut b = Bits::new(data);
    for y in 0..h {
        if !find_eol(&mut b) {
            return Err(format!("t4: no EOL before line {y}"));
        }
        row.iter_mut().for_each(|v| *v = 0);
        if !decode_line(&mut b, w, &mut row) {
            return Err(format!("t4: line {y} not readable"));
        }
        let base = y * w * 4;
        for (x, &v) in row.iter().enumerate() {
            if v != 0 {
                let p = base + x * 4;
                rgba[p] = 0;
                rgba[p + 1] = 0;
                rgba[p + 2] = 0;
            }
        }
    }
    Ok(Image { w: width, h: height, data: ImageData::Rgba(rgba) })
}
