//! Debounced buttons with short and long presses.

use esp_hal::gpio::Input;

use crate::{config::LONG_PRESS_MS, now_ms};

#[derive(Clone, Copy, PartialEq)]
pub enum Ev {
    None,
    Short,
    Long,
}

pub struct Button {
    pin: Input<'static>,
    pub down: bool,
    bounce: u8,
    pub long_fired: bool,
    t_down: u64,
}

impl Button {
    pub fn new(pin: Input<'static>) -> Self {
        Self { pin, down: false, bounce: 0, long_fired: false, t_down: 0 }
    }

    /// Called every POLL_MS. A level change must hold for two polls to count.
    pub fn poll(&mut self) -> Ev {
        let level = self.pin.is_low();
        let now = now_ms();
        if level != self.down {
            self.bounce += 1;
            if self.bounce < 2 {
                return Ev::None;
            }
            self.bounce = 0;
            self.down = level;
            if level {
                self.t_down = now;
                self.long_fired = false;
                return Ev::None;
            }
            return if self.long_fired { Ev::None } else { Ev::Short };
        }
        self.bounce = 0;
        if self.down && !self.long_fired && now - self.t_down >= LONG_PRESS_MS {
            self.long_fired = true;
            return Ev::Long;
        }
        Ev::None
    }
}
