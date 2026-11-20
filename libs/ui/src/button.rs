//! Debounced buttons with short and long presses, and a two-button chord.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ev {
    None,
    Short,
    Long,
}

pub struct Button {
    long_ms: u64,
    down: bool,
    bounce: u8,
    /// Set once the press has produced (or must not produce) its event.
    long_fired: bool,
    t_down: u64,
}

impl Button {
    /// `long_ms`: how long a press must be held to count as long.
    pub const fn new(long_ms: u64) -> Self {
        Self { long_ms, down: false, bounce: 0, long_fired: false, t_down: 0 }
    }

    /// Debounced state.
    pub fn is_down(&self) -> bool {
        self.down
    }

    /// No event from the current press, short or long.
    pub fn suppress(&mut self) {
        self.long_fired = true;
    }

    /// Call at a steady rate with the raw level (`true` = pressed). A change
    /// must hold for two polls to count. Short fires on release, long while
    /// still held.
    pub fn poll(&mut self, pressed: bool, now_ms: u64) -> Ev {
        if pressed != self.down {
            self.bounce += 1;
            if self.bounce < 2 {
                return Ev::None;
            }
            self.bounce = 0;
            self.down = pressed;
            if pressed {
                self.t_down = now_ms;
                self.long_fired = false;
                return Ev::None;
            }
            return if self.long_fired { Ev::None } else { Ev::Short };
        }
        self.bounce = 0;
        if self.down && !self.long_fired && now_ms - self.t_down >= self.long_ms {
            self.long_fired = true;
            return Ev::Long;
        }
        Ev::None
    }
}

/// Two buttons held together. While both are (or were, until both are up
/// again) down, their own events are swallowed.
pub struct Chord {
    hold_ms: u64,
    /// (since, fired)
    state: Option<(u64, bool)>,
}

impl Chord {
    pub const fn new(hold_ms: u64) -> Self {
        Self { hold_ms, state: None }
    }

    /// Call after polling both buttons, with their events. Returns true once
    /// when both have been held for `hold_ms`; clears `ea`/`eb` while the
    /// chord lasts.
    pub fn poll(&mut self, a: &mut Button, b: &mut Button, ea: &mut Ev, eb: &mut Ev, now_ms: u64) -> bool {
        let mut fire = false;
        if a.is_down() && b.is_down() && self.state.is_none() {
            self.state = Some((now_ms, false));
            a.suppress(); // no short/long events from this press
            b.suppress();
        }
        if let Some((since, fired)) = self.state {
            *ea = Ev::None;
            *eb = Ev::None;
            if !fired && a.is_down() && b.is_down() && now_ms - since >= self.hold_ms {
                self.state = Some((since, true));
                fire = true;
            }
            if !a.is_down() && !b.is_down() {
                self.state = None;
            }
        }
        fire
    }
}
