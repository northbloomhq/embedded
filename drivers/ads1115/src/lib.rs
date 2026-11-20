//! ADS1115 16-bit, 4-channel ADC with programmable gain, over I2C.
//!
//! Single-shot conversions only; the comparator and ALERT pin are left off.
//! Either call [`Ads1115::read`], which blocks for one conversion, or drive it
//! yourself with [`start`](Ads1115::start), a wait of
//! [`Rate::conversion_us`] and [`result`](Ads1115::result), which is the way
//! to use it from async code.
//!
//! Inputs must stay between GND and VDD whatever the gain: the gain sets the
//! scale of the result, not what the pins tolerate.

#![no_std]

use embedded_hal::{delay::DelayNs, i2c::I2c};

const REG_CONVERSION: u8 = 0x00;
const REG_CONFIG: u8 = 0x01;

const CFG_START: u16 = 1 << 15; // write: start a conversion; read: 1 = idle
const CFG_SINGLE_SHOT: u16 = 1 << 8;
const CFG_COMP_OFF: u16 = 0b11;

/// I2C address, chosen by what the ADDR pin is tied to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Address {
    Gnd = 0x48,
    Vdd = 0x49,
    Sda = 0x4A,
    Scl = 0x4B,
}

/// What to measure: one input against GND, or the difference of two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mux {
    A0MinusA1 = 0,
    A0MinusA3 = 1,
    A1MinusA3 = 2,
    A2MinusA3 = 3,
    A0 = 4,
    A1 = 5,
    A2 = 6,
    A3 = 7,
}

/// Full-scale range. The default at power-up is 2.048 V.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gain {
    /// +-6.144 V, 187.5 uV per count
    Fs6V144 = 0,
    /// +-4.096 V, 125 uV per count
    Fs4V096 = 1,
    /// +-2.048 V, 62.5 uV per count
    Fs2V048 = 2,
    /// +-1.024 V, 31.25 uV per count
    Fs1V024 = 3,
    /// +-0.512 V, 15.625 uV per count
    Fs0V512 = 4,
    /// +-0.256 V, 7.8125 uV per count
    Fs0V256 = 5,
}

impl Gain {
    /// Full scale in microvolts.
    pub const fn full_scale_uv(self) -> i32 {
        6_144_000 >> (self as u8)
    }
}

/// Conversions per second. Slower rates average more and are quieter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    Sps8 = 0,
    Sps16 = 1,
    Sps32 = 2,
    Sps64 = 3,
    Sps128 = 4,
    Sps250 = 5,
    Sps475 = 6,
    Sps860 = 7,
}

impl Rate {
    pub const fn hz(self) -> u32 {
        [8, 16, 32, 64, 128, 250, 475, 860][self as usize]
    }

    /// How long to wait after [`Ads1115::start`]: one conversion plus the
    /// chip's 10 % clock tolerance and its wake-up time.
    pub const fn conversion_us(self) -> u32 {
        1_100_000 / self.hz() + 100
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    I2c(E),
    /// The conversion did not finish in twice its nominal time.
    Timeout,
}

pub struct Ads1115<I2C> {
    i2c: I2C,
    addr: u8,
    gain: Gain,
    rate: Rate,
}

impl<I2C: I2c> Ads1115<I2C> {
    /// Does not touch the bus; a missing chip shows up as an error from the
    /// first conversion.
    pub fn new(i2c: I2C, addr: Address, gain: Gain, rate: Rate) -> Self {
        Self { i2c, addr: addr as u8, gain, rate }
    }

    pub fn gain(&self) -> Gain {
        self.gain
    }

    pub fn rate(&self) -> Rate {
        self.rate
    }

    /// Applies from the next [`start`](Self::start).
    pub fn set_gain(&mut self, gain: Gain) {
        self.gain = gain;
    }

    /// Applies from the next [`start`](Self::start).
    pub fn set_rate(&mut self, rate: Rate) {
        self.rate = rate;
    }

    /// Starts one conversion of `mux`.
    pub fn start(&mut self, mux: Mux) -> Result<(), I2C::Error> {
        let cfg = CFG_START
            | (mux as u16) << 12
            | (self.gain as u16) << 9
            | CFG_SINGLE_SHOT
            | (self.rate as u16) << 5
            | CFG_COMP_OFF;
        let [hi, lo] = cfg.to_be_bytes();
        self.i2c.write(self.addr, &[REG_CONFIG, hi, lo])
    }

    /// Whether the conversion started last has finished.
    pub fn is_ready(&mut self) -> Result<bool, I2C::Error> {
        let mut b = [0u8; 2];
        self.i2c.write_read(self.addr, &[REG_CONFIG], &mut b)?;
        Ok(u16::from_be_bytes(b) & CFG_START != 0)
    }

    /// The latest finished conversion, in counts.
    pub fn result(&mut self) -> Result<i16, I2C::Error> {
        let mut b = [0u8; 2];
        self.i2c.write_read(self.addr, &[REG_CONVERSION], &mut b)?;
        Ok(i16::from_be_bytes(b))
    }

    /// One conversion, blocking for [`Rate::conversion_us`].
    pub fn read(&mut self, mux: Mux, delay: &mut impl DelayNs) -> Result<i16, Error<I2C::Error>> {
        self.start(mux).map_err(Error::I2c)?;
        let wait = self.rate.conversion_us();
        delay.delay_us(wait);
        for _ in 0..10 {
            if self.is_ready().map_err(Error::I2c)? {
                return self.result().map_err(Error::I2c);
            }
            delay.delay_us(wait / 10);
        }
        Err(Error::Timeout)
    }

    /// Counts to microvolts at the current gain.
    pub fn to_microvolts(&self, raw: i16) -> i32 {
        ((raw as i64 * self.gain.full_scale_uv() as i64) >> 15) as i32
    }

    /// Gives the bus back.
    pub fn release(self) -> I2C {
        self.i2c
    }
}
