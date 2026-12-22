//! DocuWorks kind 10 (high compression "Adp") pages.
//!
//! The kind 10 payload (field 0x86) is a 40-byte BITMAPINFOHEADER, a
//! palette, and a bit stream of byte runs and deltas (the decoder in mpcpd.dll
//! at 0x60b210e0..0x60b21a00).  Rows are stored one after the other, each
//! `width * bytespp` bytes; runs may carry over into the next row.  The
//! picture is returned as RGBA, expanded by the caller's matrix.

use crate::gfx::{Image, ImageData};

const TT: [u8; 8] = [0, 0, 0, 0, 1, 1, 2, 3];
const T3: [[u8; 3]; 2] = [[1, 0, 2], [0, 1, 2]];
const LEN_EXTRA: [u8; 16] = [0, 0, 0, 0, 1, 2, 4, 3, 3, 3, 4, 5, 6, 9, 14, 1];
const LEN_BASE: [u32; 16] = [1, 1, 2, 3, 4, 6, 10, 26, 34, 42, 50, 66, 98, 162, 674, 16777216];
const S_EXTRA: [i32; 16] = [0, 0, 0, 1, 2, 3, 5, 5, 6, 0, 0, 0, 0, 1, -1, 2];
const S_BASE: [i32; 16] = [0, 1, -1, 2, 4, 8, 16, 48, 80, 0, 0, 0, 0, 0, 0, 0];

/// MSB-first bit reader (mpcpd 0x60b210e0 / 0x60b21150 / 0x60b211d0).
struct Br<'a> {
    d: &'a [u8],
    pos: usize,
    end: usize,
    acc: u32,
    bits: i32,
}

impl<'a> Br<'a> {
    fn new(d: &'a [u8]) -> Br<'a> {
        let mut b = Br { d, pos: 0, end: d.len(), acc: 0, bits: 0 };
        b.refill();
        b
    }
    fn byte(&mut self) -> u32 {
        if self.pos < self.end {
            let v = self.d[self.pos] as u32;
            self.pos += 1;
            v
        } else {
            0
        }
    }
    fn refill(&mut self) {
        let mut edi = 24 - self.bits;
        if edi < 0 {
            return;
        }
        while edi >= 0 {
            let b = self.byte();
            self.acc |= (b & 0xff) << (edi as u32);
            self.bits += 8;
            edi -= 8;
        }
    }
    fn consume(&mut self, n: i32) {
        self.bits -= n;
        self.acc = self.acc.wrapping_shl(n as u32);
        if self.bits <= 16 {
            self.refill();
        }
    }
    fn read(&mut self, n: i32) -> u32 {
        if n <= 0 {
            return 0;
        }
        let old = self.acc;
        self.bits -= n;
        self.acc = old.wrapping_shl(n as u32);
        if self.bits <= 16 {
            self.refill();
        }
        old >> (32 - n)
    }
    fn pushback(&mut self, n: i32, value: u32) {
        if n <= 0 {
            return;
        }
        if self.bits + n > 32 {
            self.bits -= 8;
            self.pos = self.pos.saturating_sub(1);
        }
        let v = if n >= 32 { value } else { value << (32 - n) };
        self.acc = v | (self.acc >> (n as u32));
        self.bits += n;
    }
    fn align(&mut self) {
        let c = self.bits % 8;
        if c > 0 {
            self.acc = self.acc.wrapping_shl(c as u32);
            self.bits -= c;
        }
    }
}

fn read_token(br: &mut Br, tidx: usize) -> u8 {
    let old = br.acc;
    br.consume(3);
    let idx = (old >> 29) as usize;
    let t = TT[idx & 7];
    if t == 3 {
        let old = br.acc;
        br.consume(2);
        return ((old >> 30) + 3) as u8;
    }
    if t <= 1 {
        br.pushback((2 - t) as i32, idx as u32);
        return T3[tidx][t as usize];
    }
    T3[tidx][2]
}

fn read_len(br: &mut Br) -> u32 {
    let old = br.acc;
    br.consume(3);
    let mut v = (old >> 29) as usize;
    if v <= 1 {
        br.pushback(1, v as u32);
        return 1;
    }
    if v == 7 {
        v = 7 + br.read(3) as usize;
    }
    if v > 15 {
        v = 15;
    }
    let mut base = LEN_BASE[v];
    let e = LEN_EXTRA[v] as i32;
    if e > 0 {
        base = base.wrapping_add(br.read(e));
    }
    base
}

fn read_signed(br: &mut Br, count: usize, out: &mut [i32]) {
    for o in out.iter_mut().take(count) {
        let old = br.acc;
        br.consume(3);
        let mut v = (old >> 29) as usize;
        if v == 7 {
            let old = br.acc;
            br.consume(1);
            v = 7 + (old >> 31) as usize;
        }
        if v > 15 {
            v = 15;
        }
        let mut base = S_BASE[v];
        if v >= 3 {
            let old = br.acc;
            br.consume(1);
            let sign = old >> 31;
            let e = S_EXTRA[v];
            if e > 0 {
                base = base.wrapping_add(br.read(e) as i32);
            }
            if sign != 0 {
                base = -base;
            }
        }
        *o = base;
    }
}

/// mpcpd 0x60b21430: 0 = table toggle, 1 = EOI, -1 = bad code.
fn read_ctrl(br: &mut Br) -> i32 {
    let old = br.acc;
    br.consume(1);
    let bit = old >> 31;
    if bit != 1 {
        return bit as i32;
    }
    let old = br.acc;
    br.consume(3);
    if (old >> 29) != 6 {
        return -1;
    }
    br.align();
    1
}

const OFF: usize = 16;

struct Line<'a> {
    w: usize,
    h: usize,
    bytespp: usize,
    linebytes: usize,
    buf_a: Vec<u8>,
    buf_b: Vec<u8>,
    br: Br<'a>,
    tidx: usize,
    pending: usize,
    prev: usize,
    row: usize,
    table: [u8; 5],
    state: i32,
    reason: &'static str,
}

impl<'a> Line<'a> {
    fn new(data: &'a [u8], w: usize, h: usize, bpp: usize) -> Line<'a> {
        let bytespp = bpp >> 3;
        let linebytes = w * bytespp;
        let bufsize = ((linebytes + 3) / 4) * 4 + 0x10;
        let init = if bytespp == 1 { 0u8 } else { 0xffu8 };
        Line {
            w,
            h,
            bytespp,
            linebytes,
            buf_a: vec![init; OFF + bufsize],
            buf_b: vec![init; OFF + bufsize],
            br: Br::new(data),
            tidx: 0,
            pending: 0,
            prev: 0,
            row: 0,
            table: [0, 2, 1, 3, if bytespp == 1 { 5 } else { 4 }],
            state: 1,
            reason: "?",
        }
    }

    /// mpcpd 0x60b21510: paint `count` pixels in the current row (`dst` in
    /// bytes from the row start), MTF table position `mode` (1..5).
    fn fill(&mut self, mode: usize, dst: usize, count: usize) -> usize {
        if mode < 1 || mode > 5 {
            self.state = 0;
            self.reason = "mode";
            return dst;
        }
        let code = self.table[mode - 1];
        if mode != 1 {
            for i in (1..mode).rev() {
                self.table[i] = self.table[i - 1];
            }
            self.table[0] = code;
        }
        if count == 0 {
            return dst;
        }
        let bpp = self.bytespp;
        let do_ = dst + OFF;
        if code == 0 {
            if bpp == 1 {
                let v = self.buf_b[do_ - 1];
                for i in 0..count {
                    self.buf_b[do_ + i] = v;
                }
            } else {
                let mut p = [0u8; 4];
                p[..bpp].copy_from_slice(&self.buf_b[do_ - bpp..do_]);
                for i in 0..count {
                    let o = do_ + i * bpp;
                    self.buf_b[o..o + bpp].copy_from_slice(&p[..bpp]);
                }
            }
        } else if code == 5 {
            for i in 0..count {
                self.buf_b[do_ + i] = self.buf_b[do_ + i - 8];
            }
        } else {
            let n = count * bpp;
            let sa = dst as i64 + (code as i64 - 2) * bpp as i64 + OFF as i64;
            let alen = self.buf_a.len() as i64;
            for i in 0..n {
                let si = sa + i as i64;
                let v = if si < 0 || si >= alen { 0 } else { self.buf_a[si as usize] };
                self.buf_b[do_ + i] = v;
            }
        }
        dst + count * bpp
    }

    fn next_row(&mut self) -> Option<Vec<u8>> {
        if self.state <= 0 {
            return None;
        }
        if self.h > 0 && self.row >= self.h {
            self.state = 0;
            self.reason = "h";
            return None;
        }
        let end = self.linebytes;
        let mut dst = 0usize;
        if self.pending > 0 {
            let n = if self.pending < self.w { self.pending } else { self.w };
            dst = self.fill(1, dst, n);
            self.pending -= n;
            if self.state <= 0 {
                return None;
            }
        }
        while dst < end {
            let tok = read_token(&mut self.br, self.tidx);
            if tok == 0 {
                let bpp = self.bytespp;
                let mut vals = [0i32; 4];
                read_signed(&mut self.br, bpp, &mut vals);
                let do_ = dst + OFF;
                for i in 0..bpp {
                    self.buf_b[do_ + i] = self.buf_b[do_ - bpp + i].wrapping_add(vals[i] as u8);
                }
                dst += bpp;
                self.prev = 0;
            } else if tok <= 5 {
                let v = read_len(&mut self.br) as usize;
                let mode = self.prev + tok as usize;
                let rem = (end - dst) / self.bytespp;
                let n = if v <= rem { v } else { rem };
                dst = self.fill(mode, dst, n);
                if self.state <= 0 {
                    return None;
                }
                self.pending = v - n;
                self.prev = if v < 0x42a1 { 1 } else { 0 };
            } else {
                let r = read_ctrl(&mut self.br);
                if r != 0 {
                    self.state = 0;
                    if r < 0 {
                        self.reason = "ctrl_error";
                    } else if dst != 0 {
                        self.reason = "eoi_midrow";
                    } else {
                        self.reason = "EOI";
                    }
                    return None;
                }
                self.tidx = if self.tidx == 0 { 1 } else { 0 };
            }
        }
        self.row += 1;
        std::mem::swap(&mut self.buf_a, &mut self.buf_b);
        Some(self.buf_a[OFF..OFF + self.linebytes].to_vec())
    }
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i32le(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Palette bytes after the 40-byte header (mpcpd 0x60b222e0 / 0x60b22320).
fn palette_bytes(blob: &[u8]) -> usize {
    let sz = u32le(blob, 0);
    if sz == 12 {
        let bpp = u16le(blob, 10) as usize;
        let n = match bpp {
            1 => 2,
            4 => 16,
            8 => 256,
            _ => 0,
        };
        return n * 3;
    }
    let mut used = u32le(blob, 0x20);
    if used == 0 {
        let bpp = u16le(blob, 0x0e) as usize;
        used = match bpp {
            1 => 2,
            4 => 16,
            8 => 256,
            _ => 0,
        } as u32;
    }
    (used & 0xffff) as usize * 4
}

/// Decode a kind 10 payload (already expanded) into an RGBA picture.
pub fn decode(blob: &[u8]) -> Result<Image, String> {
    if blob.len() < 40 {
        return Err(format!("adp: short picture ({} bytes)", blob.len()));
    }
    let sz = u32le(blob, 0);
    if sz != 40 {
        return Err(format!("adp: header size {sz}"));
    }
    let w = i32le(blob, 4);
    let h = i32le(blob, 8);
    let bpp = u16le(blob, 14) as usize;
    if w <= 0 || h == 0 || w > 30000 || h.abs() > 30000 {
        return Err(format!("adp: bad size {w}x{h}"));
    }
    if bpp != 8 && bpp != 24 && bpp != 32 {
        return Err(format!("adp: bad depth {bpp}"));
    }
    let pb = palette_bytes(blob);
    let data_off = 40 + pb;
    if data_off > blob.len() {
        return Err(format!("adp: palette overruns picture ({pb} bytes)"));
    }
    let (w, h) = (w as usize, h.unsigned_abs() as usize);
    let mut ln = Line::new(&blob[data_off..], w, h, bpp);
    let mut rows: Vec<Vec<u8>> = Vec::with_capacity(h);
    while let Some(r) = ln.next_row() {
        rows.push(r);
    }
    if rows.len() != h {
        return Err(format!("adp: {} of {h} rows ({})", rows.len(), ln.reason));
    }
    let bytespp = bpp >> 3;
    let mut rgba = vec![255u8; w * h * 4];
    for (y, row) in rows.iter().enumerate() {
        let base = y * w * 4;
        for x in 0..w {
            let s = x * bytespp;
            let p = base + x * 4;
            if bpp == 8 {
                let e = 40 + row[s] as usize * 4;
                rgba[p] = blob[e + 2];
                rgba[p + 1] = blob[e + 1];
                rgba[p + 2] = blob[e];
                rgba[p + 3] = 255;
            } else {
                rgba[p] = row[s + 2];
                rgba[p + 1] = row[s + 1];
                rgba[p + 2] = row[s];
                rgba[p + 3] = 255;
            }
        }
    }
    Ok(Image { w: w as u32, h: h as u32, data: ImageData::Rgba(rgba) })
}
