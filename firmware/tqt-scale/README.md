# tqt-scale

Digital scale: an HX711 load-cell ADC read by a LILYGO T-QT Pro (ESP32-S3,
0.85" 128x128 GC9107), with an optional bubble level (MPU-6500/9250) and a
laser that signals "level" and "target weight reached".

| File | Does |
|---|---|
| `src/main.rs` | pin claims, HX711 task, main loop (buttons, laser, redraw) |
| `src/settings.rs` | finds the `nvs` partition for the settings record |
| `src/config.rs` | pin numbers and tuning constants |

The rest lives in `libs/`, shared with [`tqt-lab`](../tqt-lab):
[`northbloom-weigh`](../../libs/weigh) (filter, tare, calibration, zero
tracking, target), [`northbloom-level`](../../libs/level) (bubble level),
[`northbloom-settings`](../../libs/settings) (the record in flash),
[`northbloom-screens`](../../libs/screens) (screens, button mapping, laser
policy) and [`northbloom-ui`](../../libs/ui) (buttons and widgets).

## Wiring

| HX711 module | T-QT Pro | Notes |
|---|---|---|
| VCC | VDD3V (right header) | 3.3 V, so DOUT is 3.3 V logic; do not use 5 V |
| GND | GND | |
| DT / DOUT | GPIO16 | |
| SCK / PD_SCK | GPIO17 | |

Load cell to HX711: red E+, black E-, white A-, green A+ (the usual colour
code; if the reading goes down under load it still works, the calibration
factor just comes out negative).

Run VCC and GND as direct wires to the board rather than through a breadboard
rail; a flaky rail caused brownouts and failed flashes.

| MPU-9250 / MPU-6500 (optional) | T-QT Pro |
|---|---|
| VCC | VDD3V |
| GND | GND |
| SCL | GPIO48 |
| SDA | GPIO18 |

Leave AD0 open (address 0x68). Without the module the level is not shown.

| KY-008 laser (optional) | T-QT Pro |
|---|---|
| S | GPIO38 (left header) |
| - | GND |
| middle | open |

Driven straight from the pin at 3.3 V, active high.

To move something to other pins, change the pin claims in `src/main.rs` and
the numbers in `src/config.rs`. Pins the board itself uses are listed in
[`boards/tqt-pro`](../../boards/tqt-pro/src/lib.rs).

## Use

The display is oriented for the USB port at the bottom; A is then the left
button (BOOT, GPIO0) and B the right (GPIO47).

- Power-on: the scale tares itself (keep the platform empty).
- **A**: tare. Hold 1.5 s with the platform level to set the bubble level's zero.
- **B**: toggle g / oz. Hold 1.5 s to calibrate.
- **A + B held 1 s**: set the target weight to the current load (needs
  calibration and at least 1 g); again to clear it. The target replaces the
  hint on the bottom line and turns green once reached. It isn't saved.
- Calibration: empty the platform and press B, then place the reference mass
  (`cal_mass_g` in `src/config.rs`, 77 g) and press B. A cancels.
- Until calibrated the screen shows net raw counts.
- The green lamp means the reading is stable. "NO HX711" means DOUT never
  went low: check wiring and power.

Laser, in the weighing view:

- overload, or load at or above the target weight: fast flash (5 Hz)
- otherwise it follows the bubble level: solid under 0.5 deg, 1 Hz blink
  under 2 deg, off beyond
- off during tare and calibration, and without an IMU

The serial console logs raw, net, grams and tilt once a second.

## How it reads

The HX711 runs at 10 SPS (80 SPS if the module's RATE pin is high). Its own
Embassy task waits for DOUT low and clocks out 24 bits plus the gain pulses
with interrupts off, since SCK high for over 60 us powers the chip down.
Samples go through a 3-sample median (spike rejection) and an 8-sample moving
average that resets on a jump of about 2 g, so new loads settle in under a
second. The main loop polls buttons and the IMU every 20 ms and redraws every
100 ms.

The HX711 and load cell warm up for a few minutes after power-on, so the empty
reading creeps. Auto-zero tracking pulls the zero along while the reading is
stable and within 0.5 g of zero (`zero_track_mg`). Loads lighter than that,
placed very gently, are zeroed away as well.

Settings live in the first sector of the `nvs` partition in a format of their
own, not ESP-IDF NVS.

## Build and flash

From the workspace root, with the esp toolchain environment loaded:

```sh
cargo build --release -p tqt-scale
```

Auto-reset into the bootloader is not reliable on this board. Hold the left
button (IO0) while plugging in, then:

```sh
espflash flash --chip esp32s3 -p /dev/ttyACM0 --before no-reset --after no-reset \
    target/xtensa-esp32s3-none-elf/release/tqt-scale
```

Replug without buttons to run. `espflash monitor -p /dev/ttyACM0` shows the log.
