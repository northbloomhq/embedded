# tqt-bench

Shows what a few hobby sensor modules report, live, on a LILYGO T-QT Pro:
light, sound and proximity. Useful for checking a module and its wiring
before building something around it.

Status: the ADS1115 and the photoresistor channel have run on hardware. The
sound and IR inputs build but have not been tried with their modules yet.

## Wiring

Everything runs from 3.3 V (VDD3V on the right header).

| ADS1115 | T-QT Pro | Notes |
|---|---|---|
| VDD | VDD3V | |
| GND | GND | |
| SDA | GPIO18 | same bus and pins as the scale's IMU; both can stay connected |
| SCL | GPIO48 | |
| ADDR | GND or open | address 0x48 |
| A0 | photoresistor module S | |
| A1 | sound module AO | |

| Module | Pin | T-QT Pro |
|---|---|---|
| Photoresistor (KY-018 style) | middle / + | VDD3V |
| | - | GND |
| Sound (KY-037 style) | + | VDD3V |
| | G | GND |
| | DO | GPIO37 (left header) |
| IR obstacle (FC-51) | VCC | VDD3V |
| | GND | GND |
| | OUT | GPIO39 (left header) |

Keep every signal at or below 3.3 V: neither the ADS1115 inputs (when it is
powered from 3.3 V) nor the ESP32 pins tolerate 5 V.

## Screen

- **LIGHT**: voltage on A0 and a bar against 3.3 V. Whether more light means
  more or fewer volts depends on which side of the divider the module puts
  the photoresistor.
- **SOUND**: peak-to-peak swing of the analog output over the last 32
  samples (about 45 ms), in millivolts. The lamp lights for 0.3 s whenever
  the module's digital output changes; set its threshold with the trimmer.
- **PROXIMITY**: NEAR while the IR module pulls OUT low. Range is set with
  its trimmer.

"NO ADC" means the ADS1115 did not answer; it is retried continuously, so it
can be plugged in while running. Readings are logged to the serial console
about once a second.

The ADS1115 samples at 860 per second at most, so the sound reading is a
loudness level, not audio.

## Build and flash

From the workspace root, with the esp toolchain environment loaded:

```sh
cargo build --release -p tqt-bench
```

Hold the left button (IO0) while plugging in, then:

```sh
espflash flash --chip esp32s3 -p /dev/ttyACM0 --before no-reset --after no-reset \
    target/xtensa-esp32s3-none-elf/release/tqt-bench
```

Replug without buttons to run.
