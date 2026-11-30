<p align="center">
  <a href="https://northbloom.pages.dev/en/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="docs/brand/northbloom-wordmark-mono-dark.svg">
      <source media="(prefers-color-scheme: light)" srcset="docs/brand/northbloom-wordmark-mono-light.svg">
      <img src="docs/brand/northbloom-wordmark-mono-light.svg" alt="Northbloom logo" width="260">
    </picture>
  </a>
</p>

<p align="center"><strong>Grow forward.</strong></p>

# Northbloom embedded

Our base for device firmware in Rust: a driver per chip, the logic and screens
of a device with no hardware in them, a crate per board, and the firmware that
gets flashed. `no_std` throughout; so far on ESP32-S3 with [esp-hal] and
[Embassy].

Built by [Northbloom](https://northbloom.pages.dev/en/) · [Start a project](https://northbloom.pages.dev/en/contact/#contact)

<p align="center">
  <img src="docs/screens/sheet.png" width="820" alt="Four screens of the scale: a reading of 123.4 g with the bubble level above it, a tare in progress, calibration asking for a 77 g mass, and a 250 g target reached">
</p>

These are not photos. They are the scale's screens drawn on a PC, by the same
code that draws them on the device: a settled reading with the bubble level, a
tare under way, the second step of calibration, and a target weight reached.
[The rest](docs/screens) covers what goes wrong too: overload, no calibration,
and an ADC that does not answer.

## Three devices from the same crates

All three are for the LILYGO T-QT Pro (ESP32-S3, 0.85" 128x128 display, two
buttons), with sensor modules wired to its headers.

| Firmware | What it is |
|---|---|
| [`tqt-scale`](firmware/tqt-scale) | digital scale with a bubble level, and a laser that signals "level" and "target weight reached" |
| [`tqt-bench`](firmware/tqt-bench) | light, sound and proximity modules shown live, to check a module and its wiring before building on it |
| [`tqt-lab`](firmware/tqt-lab) | all of the above at once, on pages picked by a button or a knob; what is not shown keeps running |

The scale and the lab share one weighing state machine, one screen and one
settings record, so a calibration made with either is used by both. Each
firmware's README has its wiring and its controls.

## Layout

```
drivers/    one crate per chip, written against embedded-hal, no HAL dependency
libs/       hardware-free logic and screens: no pins, no HAL, host-testable
boards/     one crate per board: pin map and bring-up of what is soldered on
firmware/   one crate per device: the thing that gets flashed
```

The split is so that using one driver pulls in only that driver: each one
depends on `embedded-hal` (and `critical-section` where it needs it) and
nothing else. Only `boards/` and `firmware/` depend on esp-hal. `libs/` holds
what the devices decide and draw, so two firmwares showing a scale share one
state machine and one screen; the logic crates (`weigh`, `level`, `settings`)
don't draw, and `screens` is where they meet `gfx`.

Since `libs/` has no hardware in it, it runs on a PC as well. That is where
its unit tests run and where the pictures above come from.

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

## Building

Needs the Xtensa Rust toolchain from [espup] (`rust-toolchain.toml` selects it)
and `espflash`. With espup's environment loaded (`. ~/export-esp.sh`):

```sh
cargo build --release                 # everything
cargo run --release -p tqt-scale      # build, flash and open the monitor
```

`.cargo/config.toml` sets the target to `xtensa-esp32s3-none-elf` for the whole
workspace. Flashing notes for each device are in its own README.

Formatting and Clippy are kept clean:

```sh
cargo fmt --all --check
cargo clippy --release -- -D warnings
```

## Host tests

The logic crates have unit tests that run on the PC. Run cargo from outside
the workspace, so `.cargo/config.toml` (Xtensa target, `build-std`) isn't
picked up; `--config` can't undo `build-std`, which leaves two `core`s:

```sh
(cd / && cargo +esp test --manifest-path "$OLDPWD/Cargo.toml" --target x86_64-unknown-linux-gnu \
    -p northbloom-weigh -p northbloom-level -p northbloom-settings)
```

## Screens on a PC

[`libs/screens/examples/render.rs`](libs/screens/examples/render.rs) puts the
scale into each of its states by feeding it samples, as the firmware does, and
writes every screen as a PPM image. It runs the same way as the host tests:

```sh
(cd / && cargo +esp run --manifest-path "$OLDPWD/Cargo.toml" --target x86_64-unknown-linux-gnu \
    -p northbloom-screens --example render -- "$OLDPWD/target/screens")
```

The images in [`docs/screens`](docs/screens) are that output, enlarged three
times, with a thin frame around each.

## Adding things

- A chip: new crate in `drivers/`, generic over `embedded-hal` traits. Keep
  pins, bus speed and anything else board-specific out of it.
- A board: new crate in `boards/` that owns the pin map and returns ready-made
  drivers for the on-board parts.
- A device: new crate in `firmware/` with its own `build.rs` (copy
  `firmware/tqt-scale/build.rs`) and README with the wiring.

## Northbloom

We build and improve products and IT for small and mid-sized companies. We
build a new product, or improve the one you already have.

[northbloom.pages.dev](https://northbloom.pages.dev/en/) ·
[Start a project](https://northbloom.pages.dev/en/contact/#contact)

## License

Not chosen yet. Until a license is added, all rights are reserved.

[esp-hal]: https://github.com/esp-rs/esp-hal
[Embassy]: https://embassy.dev
[espup]: https://github.com/esp-rs/espup
