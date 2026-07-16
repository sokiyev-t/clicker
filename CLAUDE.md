# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Repository contents

This repository currently contains a single Arduino sketch:

- [Esp32S3Mini/esp32s3_supermini/esp32s3_supermini.ino](Esp32S3Mini/esp32s3_supermini/esp32s3_supermini.ino) — a board-bring-up/test sketch for an ESP32-S3 Super Mini dev board.

There is no build system, package manifest, or test suite — this is raw Arduino (.ino) firmware meant to be compiled and flashed via the Arduino IDE (or arduino-cli).

## What the sketch does

On boot it: prints chip info (model, cores, flash, free heap) over Serial, scans and prints nearby WiFi networks, then loops blinking the onboard WS2812 RGB LED and polling the BOOT button (GPIO0) to cycle the LED through a fixed color list. It exists to verify that a given board's Serial/USB, RGB LED, button, and WiFi radio all work.

## Building / flashing

Requires the Arduino IDE (or arduino-cli) with:
- Board package: ESP32 (board: "ESP32S3 Dev Module")
- Library: Adafruit NeoPixel (Library Manager)

Required board settings (see comments at the top of the .ino file):
- USB CDC On Boot: **Enabled** (otherwise Serial output won't appear over USB)
- Upload Mode: UART0 / Hardware CDC
- Flash Size: match the physical module (commonly 4MB)
- PSRAM: OPI PSRAM only if the specific module has it (the Super Mini often doesn't)

There is no CLI build/lint/test command in this repo — verification is done by flashing to real hardware and reading Serial output at 115200 baud.

## Hardware notes worth knowing before editing

- Onboard WS2812 LED data pin is `GPIO48` on most Super Mini revisions, but some PCB revisions wire it to `GPIO38` or `GPIO21` instead — if LED behavior looks wrong after a change, this is the first thing to check, not necessarily a code bug.
- BOOT button is `GPIO0`, active-low, with a simple 20ms poll-based debounce in `loop()`.
