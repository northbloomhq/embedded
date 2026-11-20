//! HX711 load-cell ADC (bit-banged).
//!
//! DOUT low = data ready. 24 SCK pulses shift the result out MSB first, then
//! 1..3 more pulses pick channel/gain for the next conversion. SCK high for
//! more than 60 us powers the chip down, so the shift-out runs with interrupts
//! off (about 60 us).
//!
//! Works with any HAL that implements `embedded-hal` 1.0 pins and delay and
//! `embedded-hal-async` `Wait` on the DOUT pin.

#![no_std]

use embedded_hal::{
    delay::DelayNs,
    digital::{InputPin, OutputPin},
};
use embedded_hal_async::digital::Wait;

/// Largest and smallest raw values; the chip returns these when the input is
/// out of range.
pub const RAW_MAX: i32 = 0x7F_FFFF;
pub const RAW_MIN: i32 = -0x80_0000;

/// Input channel and gain for the next conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gain {
    /// Channel A, gain 128 (the usual load-cell setting).
    A128 = 1,
    /// Channel B, gain 32.
    B32 = 2,
    /// Channel A, gain 64.
    A64 = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<I, O> {
    Dout(I),
    Sck(O),
}

pub struct Hx711<DOUT, SCK, D> {
    dout: DOUT,
    sck: SCK,
    delay: D,
    gain: Gain,
}

type Res<T, DOUT, SCK> = Result<
    T,
    Error<<DOUT as embedded_hal::digital::ErrorType>::Error, <SCK as embedded_hal::digital::ErrorType>::Error>,
>;

impl<DOUT, SCK, D> Hx711<DOUT, SCK, D>
where
    DOUT: InputPin + Wait,
    SCK: OutputPin,
    D: DelayNs,
{
    /// Drives SCK low, which powers the chip up and starts it converting.
    ///
    /// `dout` should have its pull-up on, so a missing chip reads as "busy".
    pub fn new(dout: DOUT, mut sck: SCK, delay: D, gain: Gain) -> Result<Self, SCK::Error> {
        sck.set_low()?;
        Ok(Self { dout, sck, delay, gain })
    }

    /// Waits for the next conversion and returns it, sign-extended to 32 bits.
    ///
    /// This waits for as long as DOUT stays high, so wrap it in a timeout to
    /// notice a missing or unpowered chip. Dropping the future while it waits
    /// is safe; the shift-out itself never yields.
    pub async fn read(&mut self) -> Res<i32, DOUT, SCK> {
        if self.dout.is_high().map_err(Error::Dout)? {
            self.dout.wait_for_low().await.map_err(Error::Dout)?;
        }
        let v = critical_section::with(|_| self.shift_out())?;
        Ok(((v << 8) as i32) >> 8) // sign-extend 24 -> 32 bits
    }

    fn shift_out(&mut self) -> Res<u32, DOUT, SCK> {
        let mut v: u32 = 0;
        for _ in 0..24 {
            self.sck.set_high().map_err(Error::Sck)?;
            self.delay.delay_us(1);
            v = (v << 1) | self.dout.is_high().map_err(Error::Dout)? as u32;
            self.sck.set_low().map_err(Error::Sck)?;
            self.delay.delay_us(1);
        }
        for _ in 0..self.gain as u8 {
            self.sck.set_high().map_err(Error::Sck)?;
            self.delay.delay_us(1);
            self.sck.set_low().map_err(Error::Sck)?;
            self.delay.delay_us(1);
        }
        Ok(v)
    }
}
