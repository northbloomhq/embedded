# Northbloom embedded

Rust (`no_std`) drivers, board support and firmware for small microcontroller
boards. So far that means ESP32-S3 with [esp-hal] and [Embassy].

```
drivers/    one crate per chip, written against embedded-hal, no HAL dependency
libs/       hardware-free logic and screens: no pins, no HAL, host-testable
boards/     one crate per board: pin map and bring-up of what is soldered on
firmware/   one crate per device: the thing that gets flashed
```

| Crate | What |
|---|---|
| [`northbloom-hx711`](drivers/hx711) | HX711 load-cell ADC, bit-banged, async wait for data |
| [`northbloom-ads1115`](drivers/ads1115) | ADS1115 16-bit 4-channel I2C ADC, single-shot, blocking or start/poll |
| [`northbloom-gc9107`](drivers/gc9107) | GC9107 SPI LCD controller, RGB565 full-frame flush |
| [`northbloom-mpu6500`](drivers/mpu6500) | MPU-6050/6500/9250 accelerometer over I2C |
| [`northbloom-gfx`](libs/gfx) | rectangles, 5x7 font, 7-segment digits, circles on a `u16` framebuffer; allocation-free string buffer |
| [`northbloom-ui`](libs/ui) | palette, bars, lamps, big numbers; debounced buttons with long press and A+B chord |
| [`northbloom-weigh`](libs/weigh) | scale state machine: filter, tare, two-step calibration, zero tracking, target weight |
| [`northbloom-level`](libs/level) | bubble level: low-passed gravity, tilt against a stored zero, tolerance bands |
| [`northbloom-settings`](libs/settings) | the 24-byte checksummed settings record (calibration, level zero) on any `embedded-storage` flash |
| [`northbloom-screens`](libs/screens) | the scale screen, its button mapping and laser policy, and the level bubble, shared by every firmware that shows them |
| [`northbloom-tqt-pro`](boards/tqt-pro) | LILYGO T-QT Pro: display and buttons |
| [`tqt-scale`](firmware/tqt-scale) | digital scale with bubble level and target laser |
| [`tqt-bench`](firmware/tqt-bench) | light, sound and proximity modules shown live |
| [`tqt-lab`](firmware/tqt-lab) | all of the above at once, on pages picked by a button or a knob |

The split is so that using one driver pulls in only that driver: each one
depends on `embedded-hal` (and `critical-section` where it needs it) and
nothing else. Only `boards/` and `firmware/` depend on esp-hal. `libs/` holds
what the devices decide and draw, so two firmwares showing a scale share one
state machine and one screen; the logic crates (`weigh`, `level`, `settings`)
don't draw, and `screens` is where they meet `gfx`.

## Building

Needs the Xtensa Rust toolchain from [espup] (`rust-toolchain.toml` selects it)
and `espflash`. With espup's environment loaded (`. ~/export-esp.sh`):

```sh
cargo build --release                 # everything
cargo run --release -p tqt-scale      # build, flash and open the monitor
```

`.cargo/config.toml` sets the target to `xtensa-esp32s3-none-elf` for the whole
workspace. Flashing notes for each device are in its own README.

## Host tests

The logic crates have unit tests that run on the PC. Run cargo from outside
the workspace, so `.cargo/config.toml` (Xtensa target, `build-std`) isn't
picked up; `--config` can't undo `build-std`, which leaves two `core`s:

```sh
(cd / && cargo +esp test --manifest-path "$OLDPWD/Cargo.toml" --target x86_64-unknown-linux-gnu \
    -p northbloom-weigh -p northbloom-level -p northbloom-settings)
```

## Adding things

- A chip: new crate in `drivers/`, generic over `embedded-hal` traits. Keep
  pins, bus speed and anything else board-specific out of it.
- A board: new crate in `boards/` that owns the pin map and returns ready-made
  drivers for the on-board parts.
- A device: new crate in `firmware/` with its own `build.rs` (copy
  `firmware/tqt-scale/build.rs`) and README with the wiring.

## License

Not chosen yet. Until a license is added, all rights are reserved.

[esp-hal]: https://github.com/esp-rs/esp-hal
[Embassy]: https://embassy.dev
[espup]: https://github.com/esp-rs/espup
