//! LILYGO T-QT Pro: ESP32-S3 with a 0.85" 128x128 GC9107 panel and two buttons.
//!
//! | Function        | GPIO | Notes                         |
//! |-----------------|------|-------------------------------|
//! | LCD SCK         | 3    | SPI2                          |
//! | LCD MOSI        | 2    |                               |
//! | LCD CS          | 5    |                               |
//! | LCD DC          | 6    |                               |
//! | LCD RST         | 1    |                               |
//! | LCD backlight   | 10   | active low                    |
//! | Left button     | 0    | BOOT; active low, needs pull-up |
//! | Right button    | 47   | active low, needs pull-up     |
//!
//! "Left" and "right" are with the USB port at the bottom, which is how
//! [`Display`] orients the picture.
//!
//! Free on the headers: 16, 17, 18, 48 (right) and 33-39 (left). 33-37 are
//! only free on the usual FN4R2 module; a variant with octal PSRAM uses them.
//! Not brought out or not for general use: 19/20 (USB), 26-32 (flash and
//! PSRAM) and the strapping pins 45/46.

#![no_std]

use esp_hal::{
    Blocking,
    delay::Delay,
    dma_rx_buffer, dma_tx_buffer,
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    peripherals::{DMA_CH0, GPIO0, GPIO1, GPIO2, GPIO3, GPIO5, GPIO6, GPIO10, GPIO47, SPI2},
    spi::{
        Mode,
        master::{Config as SpiConfig, Spi, SpiDma},
    },
    time::Rate,
};
use northbloom_gc9107::{Config as PanelConfig, Gc9107};

pub use northbloom_gc9107::rgb;

pub const LCD_W: usize = 128;
pub const LCD_H: usize = 128;

/// One frame of pixels in wire order; build colours with [`rgb`].
pub type Framebuffer = [u16; LCD_W * LCD_H];

/// Everything the on-board display occupies.
pub struct DisplayResources {
    pub spi: SPI2<'static>,
    pub dma: DMA_CH0<'static>,
    pub sck: GPIO3<'static>,
    pub mosi: GPIO2<'static>,
    pub cs: GPIO5<'static>,
    pub dc: GPIO6<'static>,
    pub rst: GPIO1<'static>,
    pub backlight: GPIO10<'static>,
}

/// The on-board panel on SPI2 with DMA at 40 MHz.
pub struct Display {
    panel: Gc9107<SpiDma<'static, Blocking>, Output<'static>>,
    backlight: Output<'static>,
    // Held so the pin keeps driving its level.
    _rst: Output<'static>,
}

impl Display {
    /// Resets and configures the panel, shows `fb` and turns the backlight on.
    pub fn new(r: DisplayResources, fb: &Framebuffer) -> Self {
        let out = OutputConfig::default();
        let spi = Spi::new(r.spi, SpiConfig::default().with_frequency(Rate::from_mhz(40)).with_mode(Mode::_0))
            .unwrap()
            .with_sck(r.sck)
            .with_mosi(r.mosi)
            .with_cs(r.cs)
            .with_dma(r.dma)
            .with_buffers(dma_rx_buffer!(64).unwrap(), dma_tx_buffer!(32736).unwrap());
        let dc = Output::new(r.dc, Level::Low, out);
        let mut rst = Output::new(r.rst, Level::High, out);
        let mut backlight = Output::new(r.backlight, Level::High, out); // off

        let mut delay = Delay::new();
        let mut panel = Gc9107::new(
            spi,
            dc,
            PanelConfig { width: LCD_W as u16, height: LCD_H as u16, offset_x: 2, offset_y: 1, rotate_180: true },
        );
        // Pin errors are Infallible; an SPI error here would only mean a
        // blank screen, and there is nowhere to report it but the screen.
        let _ = panel.reset(&mut rst, &mut delay);
        let _ = panel.init(&mut delay);
        let _ = panel.flush(fb); // clear RAM before the panel becomes visible
        let _ = panel.display_on();
        backlight.set_low();

        Self { panel, backlight, _rst: rst }
    }

    /// Sends a frame of `LCD_W * LCD_H` pixels.
    pub fn flush(&mut self, fb: &[u16]) {
        let _ = self.panel.flush(fb);
    }

    pub fn set_backlight(&mut self, on: bool) {
        self.backlight.set_level(if on { Level::Low } else { Level::High });
    }
}

/// The two buttons as pulled-up inputs: `(left, right)`, low while pressed.
pub fn buttons(left: GPIO0<'static>, right: GPIO47<'static>) -> (Input<'static>, Input<'static>) {
    let cfg = InputConfig::default().with_pull(Pull::Up);
    (Input::new(left, cfg), Input::new(right, cfg))
}
