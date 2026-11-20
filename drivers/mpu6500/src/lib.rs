//! MPU-6050/6500/9250 accelerometer over I2C.
//!
//! Accelerometer only: +-2 g, 44 Hz low-pass. The gyro and (on the 9250) the
//! magnetometer are left alone. Works with any `embedded-hal` 1.0 I2C bus.

#![no_std]

use embedded_hal::{delay::DelayNs, i2c::I2c};

const REG_CONFIG: u8 = 0x1A;
const REG_ACCEL_CONFIG: u8 = 0x1C;
const REG_ACCEL_CONFIG2: u8 = 0x1D;
const REG_ACCEL_XOUT_H: u8 = 0x3B;
const REG_PWR_MGMT_1: u8 = 0x6B;
const REG_WHO_AM_I: u8 = 0x75;

/// The two addresses the chip can have (AD0 low / high).
pub const ADDRESSES: [u8; 2] = [0x68, 0x69];

pub struct Mpu6500<I2C> {
    i2c: I2C,
    addr: u8,
    whoami: u8,
}

impl<I2C: I2c> Mpu6500<I2C> {
    /// Probes 0x68 then 0x69 and configures the chip. Fails with the bus
    /// error from the last address tried if nothing answers.
    pub fn new(mut i2c: I2C, delay: &mut impl DelayNs) -> Result<Self, I2C::Error> {
        let mut id = [0u8];
        let mut probe = |addr: u8| i2c.write_read(addr, &[REG_WHO_AM_I], &mut id).map(|()| addr);
        let addr = match probe(ADDRESSES[0]) {
            Ok(a) => a,
            Err(_) => probe(ADDRESSES[1])?,
        };
        let mut imu = Self { i2c, addr, whoami: id[0] };
        imu.write(REG_PWR_MGMT_1, 0x01)?; // wake, PLL clock
        delay.delay_ms(10);
        imu.write(REG_CONFIG, 0x03)?;
        imu.write(REG_ACCEL_CONFIG, 0x00)?;
        imu.write(REG_ACCEL_CONFIG2, 0x03)?;
        Ok(imu)
    }

    fn write(&mut self, reg: u8, val: u8) -> Result<(), I2C::Error> {
        self.i2c.write(self.addr, &[reg, val])
    }

    /// Raw WHO_AM_I value.
    pub fn whoami(&self) -> u8 {
        self.whoami
    }

    /// Chip name from WHO_AM_I.
    pub fn name(&self) -> &'static str {
        match self.whoami {
            0x71 => "MPU-9250",
            0x73 => "MPU-9255",
            0x70 => "MPU-6500",
            0x68 => "MPU-6050",
            _ => "unknown",
        }
    }

    /// Acceleration in g.
    pub fn read_accel(&mut self) -> Result<[f32; 3], I2C::Error> {
        let mut b = [0u8; 6];
        self.i2c.write_read(self.addr, &[REG_ACCEL_XOUT_H], &mut b)?;
        let a = |i: usize| i16::from_be_bytes([b[i], b[i + 1]]) as f32 / 16384.0;
        Ok([a(0), a(2), a(4)])
    }

    /// Gives the bus back.
    pub fn release(self) -> I2C {
        self.i2c
    }
}
