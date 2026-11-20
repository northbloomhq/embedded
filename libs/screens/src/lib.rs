//! What the user sees and presses for the logic crates: the scale screen and
//! its button mapping, the level ring, the laser policy. Lives apart from
//! `northbloom-ui` so that `ui` stays free of the logic crates and the logic
//! crates stay free of drawing; any firmware that shows a scale calls these.

#![no_std]

pub mod level;
pub mod scale;
