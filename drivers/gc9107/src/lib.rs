//! GC9107 LCD controller on 4-wire SPI, RGB565.
//!
//! The controller takes the GC9A01 vendor init sequence. Panels smaller than
//! the controller's RAM sit at an offset inside it; pass that in [`Config`].
//!
//! The bus is an `embedded-hal` 1.0 `SpiBus` with chip select handled by the
//! bus (hardware CS) or tied low. Reset and backlight are board business:
//! call [`Gc9107::reset`] with the reset pin, then [`Gc9107::init`], write a
//! first frame and only then [`Gc9107::display_on`].

#![no_std]

use embedded_hal::{delay::DelayNs, digital::OutputPin, spi::SpiBus};

/// RGB888 -> RGB565 in wire order (big-endian), as [`Gc9107::flush`] wants it.
pub const fn rgb(r: u8, g: u8, b: u8) -> u16 {
    let c = (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3);
    c.swap_bytes()
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Visible size in pixels.
    pub width: u16,
    pub height: u16,
    /// Where the glass starts inside the controller's RAM.
    pub offset_x: u16,
    pub offset_y: u16,
    /// Mirror both axes.
    pub rotate_180: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<S, P> {
    Spi(S),
    Pin(P),
}

const MADCTL_BGR: u8 = 1 << 3;
const MADCTL_MX: u8 = 1 << 6;
const MADCTL_MY: u8 = 1 << 7;

// Vendor init table, ending with 0x35 TEON.
const INIT: &[(u8, &[u8])] = &[
    (0xEF, &[]),
    (0xEB, &[0x14]),
    (0xFE, &[]),
    (0xEF, &[]),
    (0xEB, &[0x14]),
    (0x84, &[0x40]),
    (0x85, &[0xFF]),
    (0x86, &[0xFF]),
    (0x87, &[0xFF]),
    (0x88, &[0x0A]),
    (0x89, &[0x21]),
    (0x8A, &[0x00]),
    (0x8B, &[0x80]),
    (0x8C, &[0x01]),
    (0x8D, &[0x01]),
    (0x8E, &[0xFF]),
    (0x8F, &[0xFF]),
    (0xB6, &[0x00, 0x20]),
    (0x90, &[0x08, 0x08, 0x08, 0x08]),
    (0xBD, &[0x06]),
    (0xBC, &[0x00]),
    (0xFF, &[0x60, 0x01, 0x04]),
    (0xC3, &[0x13]),
    (0xC4, &[0x13]),
    (0xC9, &[0x22]),
    (0xBE, &[0x11]),
    (0xE1, &[0x10, 0x0E]),
    (0xDF, &[0x21, 0x0C, 0x02]),
    (0xF0, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF1, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xF2, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF3, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xED, &[0x1B, 0x0B]),
    (0xAE, &[0x77]),
    (0xCD, &[0x63]),
    (0x70, &[0x07, 0x07, 0x04, 0x0E, 0x0F, 0x09, 0x07, 0x08, 0x03]),
    (0xE8, &[0x34]),
    (0x62, &[0x18, 0x0D, 0x71, 0xED, 0x70, 0x70, 0x18, 0x0F, 0x71, 0xEF, 0x70, 0x70]),
    (0x63, &[0x18, 0x11, 0x71, 0xF1, 0x70, 0x70, 0x18, 0x13, 0x71, 0xF3, 0x70, 0x70]),
    (0x64, &[0x28, 0x29, 0xF1, 0x01, 0xF1, 0x00, 0x07]),
    (0x66, &[0x3C, 0x00, 0xCD, 0x67, 0x45, 0x45, 0x10, 0x00, 0x00, 0x00]),
    (0x67, &[0x00, 0x3C, 0x00, 0x00, 0x00, 0x01, 0x54, 0x10, 0x32, 0x98]),
    (0x74, &[0x10, 0x85, 0x80, 0x00, 0x00, 0x4E, 0x00]),
    (0x98, &[0x3E, 0x07]),
    (0x35, &[]),
];

pub struct Gc9107<SPI, DC> {
    spi: SPI,
    dc: DC,
    cfg: Config,
}

impl<SPI: SpiBus, DC: OutputPin> Gc9107<SPI, DC> {
    pub fn new(spi: SPI, dc: DC, cfg: Config) -> Self {
        Self { spi, dc, cfg }
    }

    /// Hardware reset. Skip it if the reset line isn't wired.
    pub fn reset<RST: OutputPin>(&mut self, rst: &mut RST, delay: &mut impl DelayNs) -> Result<(), RST::Error> {
        rst.set_low()?;
        delay.delay_ms(10);
        rst.set_high()?;
        delay.delay_ms(150); // the controller wants 120 ms after reset
        Ok(())
    }

    /// Configures the controller. The display stays off, so the caller can
    /// [`flush`](Self::flush) a first frame before [`display_on`](Self::display_on).
    pub fn init(&mut self, delay: &mut impl DelayNs) -> Result<(), Error<SPI::Error, DC::Error>> {
        self.cmd(0x11, &[])?; // SLPOUT
        delay.delay_ms(100);
        self.cmd(0x36, &[MADCTL_BGR])?;
        self.cmd(0x3A, &[0x55])?; // RGB565
        for (c, d) in INIT {
            self.cmd(*c, d)?;
        }
        self.cmd(0x11, &[])?;
        delay.delay_ms(240);
        self.cmd(0x21, &[])?; // INVON
        let rot = if self.cfg.rotate_180 { MADCTL_MX | MADCTL_MY } else { 0 };
        self.cmd(0x36, &[MADCTL_BGR | rot])
    }

    pub fn display_on(&mut self) -> Result<(), Error<SPI::Error, DC::Error>> {
        self.cmd(0x29, &[]) // DISPON
    }

    fn cmd(&mut self, c: u8, data: &[u8]) -> Result<(), Error<SPI::Error, DC::Error>> {
        self.dc.set_low().map_err(Error::Pin)?;
        self.spi.write(&[c]).map_err(Error::Spi)?;
        if !data.is_empty() {
            self.dc.set_high().map_err(Error::Pin)?;
            self.spi.write(data).map_err(Error::Spi)?;
        }
        Ok(())
    }

    /// Sends a whole frame: `width * height` pixels, row by row, each in wire
    /// order (see [`rgb`]).
    pub fn flush(&mut self, fb: &[u16]) -> Result<(), Error<SPI::Error, DC::Error>> {
        let c = &self.cfg;
        debug_assert_eq!(fb.len(), c.width as usize * c.height as usize);
        let (x0, x1) = (c.offset_x, c.offset_x + c.width - 1);
        let (y0, y1) = (c.offset_y, c.offset_y + c.height - 1);
        self.cmd(0x2A, &[(x0 >> 8) as u8, x0 as u8, (x1 >> 8) as u8, x1 as u8])?;
        self.cmd(0x2B, &[(y0 >> 8) as u8, y0 as u8, (y1 >> 8) as u8, y1 as u8])?;
        // SAFETY: u16 has no padding; the byte view covers exactly the slice.
        let bytes = unsafe { core::slice::from_raw_parts(fb.as_ptr().cast::<u8>(), core::mem::size_of_val(fb)) };
        self.cmd(0x2C, bytes)
    }
}
