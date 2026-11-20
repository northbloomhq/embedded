//! Drawing into a `u16` framebuffer: rectangles, a 5x7 font, 7-segment
//! numerals and circles. No dependencies and no allocation.
//!
//! Colours are whatever `u16` the display wants; the canvas only copies them.

#![no_std]

/// RGB888 -> RGB565 with the bytes swapped, so a little-endian `u16` buffer
/// goes out big-endian: the wire order of SPI panels like the GC9107. The
/// GC9107 driver has the same function, since drivers don't depend on this
/// crate; this one is for code that draws without knowing the board.
pub const fn rgb(r: u8, g: u8, b: u8) -> u16 {
    let c = (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3);
    c.swap_bytes()
}

pub struct Canvas<'a> {
    fb: &'a mut [u16],
    w: usize,
    h: usize,
}

// 5x7 font: five columns per glyph, bit 0 = top row.
const FONT_CHARS: &[u8] = b" -.:?/%0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const FONT: [[u8; 5]; 43] = [
    [0x00, 0x00, 0x00, 0x00, 0x00], // ' '
    [0x08, 0x08, 0x08, 0x08, 0x08], // -
    [0x00, 0x60, 0x60, 0x00, 0x00], // .
    [0x00, 0x36, 0x36, 0x00, 0x00], // :
    [0x02, 0x01, 0x51, 0x09, 0x06], // ?
    [0x20, 0x10, 0x08, 0x04, 0x02], // /
    [0x23, 0x13, 0x08, 0x64, 0x62], // %
    [0x3E, 0x51, 0x49, 0x45, 0x3E], // 0
    [0x00, 0x42, 0x7F, 0x40, 0x00], // 1
    [0x42, 0x61, 0x51, 0x49, 0x46], // 2
    [0x21, 0x41, 0x45, 0x4B, 0x31], // 3
    [0x18, 0x14, 0x12, 0x7F, 0x10], // 4
    [0x27, 0x45, 0x45, 0x45, 0x39], // 5
    [0x3C, 0x4A, 0x49, 0x49, 0x30], // 6
    [0x01, 0x71, 0x09, 0x05, 0x03], // 7
    [0x36, 0x49, 0x49, 0x49, 0x36], // 8
    [0x06, 0x49, 0x49, 0x29, 0x1E], // 9
    [0x7E, 0x11, 0x11, 0x11, 0x7E], // A
    [0x7F, 0x49, 0x49, 0x49, 0x36], // B
    [0x3E, 0x41, 0x41, 0x41, 0x22], // C
    [0x7F, 0x41, 0x41, 0x22, 0x1C], // D
    [0x7F, 0x49, 0x49, 0x49, 0x41], // E
    [0x7F, 0x09, 0x09, 0x09, 0x01], // F
    [0x3E, 0x41, 0x49, 0x49, 0x7A], // G
    [0x7F, 0x08, 0x08, 0x08, 0x7F], // H
    [0x00, 0x41, 0x7F, 0x41, 0x00], // I
    [0x20, 0x40, 0x41, 0x3F, 0x01], // J
    [0x7F, 0x08, 0x14, 0x22, 0x41], // K
    [0x7F, 0x40, 0x40, 0x40, 0x40], // L
    [0x7F, 0x02, 0x0C, 0x02, 0x7F], // M
    [0x7F, 0x04, 0x08, 0x10, 0x7F], // N
    [0x3E, 0x41, 0x41, 0x41, 0x3E], // O
    [0x7F, 0x09, 0x09, 0x09, 0x06], // P
    [0x3E, 0x41, 0x51, 0x21, 0x5E], // Q
    [0x7F, 0x09, 0x19, 0x29, 0x46], // R
    [0x46, 0x49, 0x49, 0x49, 0x31], // S
    [0x01, 0x01, 0x7F, 0x01, 0x01], // T
    [0x3F, 0x40, 0x40, 0x40, 0x3F], // U
    [0x1F, 0x20, 0x40, 0x20, 0x1F], // V
    [0x3F, 0x40, 0x38, 0x40, 0x3F], // W
    [0x63, 0x14, 0x08, 0x14, 0x63], // X
    [0x07, 0x08, 0x70, 0x08, 0x07], // Y
    [0x61, 0x51, 0x49, 0x45, 0x43], // Z
];

fn glyph(c: u8) -> &'static [u8; 5] {
    let c = c.to_ascii_uppercase();
    match FONT_CHARS.iter().position(|&f| f == c) {
        Some(i) => &FONT[i],
        None => &FONT[4], // '?'
    }
}

// 7-segment: bits 0..6 = a top, b upper right, c lower right, d bottom,
// e lower left, f upper left, g middle.
const SEG_DIGITS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];

fn seg_advance(c: u8, t: i32) -> i32 {
    if c == b'.' { 2 * t } else { 6 * t }
}

pub fn text_width(s: &str, scale: i32) -> i32 {
    let n = s.len() as i32;
    if n > 0 { (n * 6 - 1) * scale } else { 0 }
}

pub fn seg_width(s: &str, t: i32) -> i32 {
    let w: i32 = s.bytes().map(|c| seg_advance(c, t)).sum();
    if w > 0 { w - t } else { 0 } // no trailing gap
}

impl<'a> Canvas<'a> {
    /// `fb` holds `w * h` pixels, row by row.
    pub fn new(fb: &'a mut [u16], w: usize, h: usize) -> Self {
        assert_eq!(fb.len(), w * h);
        Self { fb, w, h }
    }

    pub fn width(&self) -> i32 {
        self.w as i32
    }

    pub fn height(&self) -> i32 {
        self.h as i32
    }

    /// The pixels, for sending to the display.
    pub fn pixels(&self) -> &[u16] {
        self.fb
    }

    pub fn clear(&mut self, color: u16) {
        self.fb.fill(color);
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u16) {
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = (x + w).clamp(0, self.w as i32) as usize;
        let y1 = (y + h).clamp(0, self.h as i32) as usize;
        if x0 >= x1 {
            return;
        }
        for yy in y0..y1 {
            self.fb[yy * self.w + x0..yy * self.w + x1].fill(color);
        }
    }

    pub fn text(&mut self, mut x: i32, y: i32, s: &str, scale: i32, color: u16) {
        for c in s.bytes() {
            let g = glyph(c);
            for (col, bits) in g.iter().enumerate() {
                for row in 0..7 {
                    if bits & (1 << row) != 0 {
                        self.rect(x + col as i32 * scale, y + row * scale, scale, scale, color);
                    }
                }
            }
            x += 6 * scale;
        }
    }

    pub fn text_centered(&mut self, y: i32, s: &str, scale: i32, color: u16) {
        self.text((self.w as i32 - text_width(s, scale)) / 2, y, s, scale, color);
    }

    pub fn seg(&mut self, mut x: i32, y: i32, s: &str, t: i32, color: u16) {
        let w = 5 * t;
        for c in s.bytes() {
            if c == b'.' {
                self.rect(x, y + 8 * t, t, t, color);
            } else {
                let m = match c {
                    b'-' => 0x40,
                    b'0'..=b'9' => SEG_DIGITS[(c - b'0') as usize],
                    _ => 0,
                };
                if m & 0x01 != 0 {
                    self.rect(x + t, y, w - 2 * t, t, color);
                }
                if m & 0x02 != 0 {
                    self.rect(x + w - t, y + t, t, 3 * t, color);
                }
                if m & 0x04 != 0 {
                    self.rect(x + w - t, y + 5 * t, t, 3 * t, color);
                }
                if m & 0x08 != 0 {
                    self.rect(x + t, y + 8 * t, w - 2 * t, t, color);
                }
                if m & 0x10 != 0 {
                    self.rect(x, y + 5 * t, t, 3 * t, color);
                }
                if m & 0x20 != 0 {
                    self.rect(x, y + t, t, 3 * t, color);
                }
                if m & 0x40 != 0 {
                    self.rect(x + t, y + 4 * t, w - 2 * t, t, color);
                }
            }
            x += seg_advance(c, t);
        }
    }

    fn annulus(&mut self, cx: i32, cy: i32, r_out: i32, r_in: i32, color: u16) {
        let o2 = r_out * r_out + r_out;
        let i2 = if r_in > 0 { r_in * r_in - r_in } else { -1 };
        for dy in -r_out..=r_out {
            let y = cy + dy;
            if y < 0 || y >= self.h as i32 {
                continue;
            }
            for dx in -r_out..=r_out {
                let x = cx + dx;
                let d2 = dx * dx + dy * dy;
                if x < 0 || x >= self.w as i32 || d2 > o2 || d2 < i2 {
                    continue;
                }
                self.fb[y as usize * self.w + x as usize] = color;
            }
        }
    }

    pub fn disc(&mut self, cx: i32, cy: i32, r: i32, color: u16) {
        self.annulus(cx, cy, r, 0, color);
    }

    pub fn ring(&mut self, cx: i32, cy: i32, r: i32, thick: i32, color: u16) {
        self.annulus(cx, cy, r, r - thick + 1, color);
    }
}

/// Fixed-size string for formatting numbers onto the screen without an allocator.
pub struct StrBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StrBuf<N> {
    pub const fn new() -> Self {
        Self { buf: [0; N], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        // Only whole &str values are ever appended, so this is always valid UTF-8.
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("?")
    }
}

impl<const N: usize> Default for StrBuf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> core::fmt::Write for StrBuf<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > N {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}
