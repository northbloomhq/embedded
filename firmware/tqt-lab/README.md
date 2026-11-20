# tqt-lab

Everything on one LILYGO T-QT Pro at once: the [tqt-scale](../tqt-scale)
scale with its laser, a big bubble level, and the [tqt-bench](../tqt-bench)
light, sound and proximity readings, on three pages. A button or a knob picks
the page; whatever is not shown keeps running.

Status: runs on hardware. Weighing with the saved calibration, the sensors,
the page button and the knob are confirmed; calibrating, the target weight
and hot-plugging the I2C devices have not been tried on this firmware yet.

| File | Does |
|---|---|
| `src/main.rs` | pin claims, I2C bus, task spawns, main loop |
| `src/sensors.rs` | one task per sensor, publishing through embassy-sync |
| `src/shell.rs` | all state: scale, level, settings, buttons, page choice, log |
| `src/pages/` | `scale`, `sensors`, `level`: drawing and A/B per page |
| `src/settings.rs` | finds the `nvs` partition for the settings record |
| `src/config.rs` | pin numbers and tuning constants |

## Wiring

Everything runs from 3.3 V (VDD3V on the right header). Keep every signal at
or below 3.3 V. Every module is optional: what is missing shows on its own
page and the rest carries on.

| Part | Pin | T-QT Pro | Notes |
|---|---|---|---|
| HX711 | VCC | VDD3V | direct wire, not a breadboard rail |
| | GND | GND | |
| | DT / DOUT | GPIO16 | |
| | SCK / PD_SCK | GPIO17 | |
| MPU-6500 / 9250 | VCC, GND | VDD3V, GND | |
| | SDA | GPIO18 | shared I2C bus, 400 kHz |
| | SCL | GPIO48 | |
| | AD0 | open | 0x68 (0x69 also found) |
| ADS1115 | VDD, GND | VDD3V, GND | |
| | SDA, SCL | GPIO18, GPIO48 | same bus as the IMU |
| | ADDR | GND or open | 0x48 |
| | A0 | photoresistor module S | light |
| | A1 | sound module AO | sound level |
| | A2 | potentiometer wiper | page knob; ends to VDD3V and GND |
| Sound (KY-037 style) | DO | GPIO37 (left header) | internal pull-up |
| IR obstacle (FC-51) | OUT | GPIO39 (left header) | low = near; internal pull-up |
| KY-008 laser | S | GPIO38 (left header) | active high; middle pin open |
| Page button | one side | GPIO36 (left header) | internal pull-up |
| | other side | GND | |

GPIO36 and GPIO37 are free on the usual FN4R2 module, not on a variant with
octal PSRAM (see [`boards/tqt-pro`](../../boards/tqt-pro/src/lib.rs)).

Load cell to HX711 as for tqt-scale: red E+, black E-, white A-, green A+.

## Pages and buttons

The display is oriented for the USB port at the bottom; A is the left button
(BOOT, GPIO0), B the right (GPIO47). Three small squares in the top right
corner show which page is up.

Changing page:

- **Page button**: short press, next page (SCALE, SENSORS, LEVEL, around).
- **Knob**: its range is cut in three at `KNOB_EDGES_MV` (measured on the
  bench, see `config.rs`), left to right SCALE, SENSORS, LEVEL. Turning it into
  another third shows that page once it has been there for about 0.2 s and
  100 mV past the edge. At power-on the page follows where the knob sits;
  without a knob the device starts on SCALE.
- The button and the knob are independent: after a button press the page
  shown no longer matches the knob until the knob is moved to another third.

A and B go to the page shown:

- **SCALE**: as tqt-scale. A tare (hold: set level zero, or cancel during
  calibration); B g / oz (hold: calibrate); A + B held 1 s: set or clear the
  target weight. "NO HX711" if the load cell ADC doesn't answer.
- **SENSORS**: as tqt-bench. Light voltage on A0 against 3.3 V; sound
  peak-to-peak on A1 over 32 samples with the bar full at 100 mV and the DO
  lamp; NEAR / CLEAR from the IR module. "NO ADC" if the ADS1115 doesn't
  answer. A and B do nothing.
- **LEVEL**: a large bubble and the tilt in degrees, coloured as the scale's
  ring (green under 0.5, yellow under 2). Hold A to take the current position
  as level; this is the same zero the scale uses. "NO IMU" if none answers.

The scale keeps weighing on every page: tare, calibration, zero tracking and
the target all carry on, and the laser follows the scale's rules (fast flash
on overload or target reached, otherwise the level) whatever is shown.

The IMU is looked for every second and the ADS1115 on every pass, so either
can be plugged in while running. The serial console logs one line a second
with the page, the scale, the tilt and every sensor.

## Settings

The calibration factor and the level zero are the same record, in the same
place, as tqt-scale's. Flashing one over the other keeps the calibration;
calibrating on either is seen by both.

## Build and flash

From the workspace root, with the esp toolchain environment loaded:

```sh
cargo build --release -p tqt-lab
```

Hold the left button (IO0) while plugging in, then:

```sh
espflash flash --chip esp32s3 -p /dev/ttyACM0 --before no-reset --after no-reset \
    target/xtensa-esp32s3-none-elf/release/tqt-lab
```

Replug without buttons to run. `espflash monitor -p /dev/ttyACM0` shows the log.
