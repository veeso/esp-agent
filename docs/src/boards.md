# Supported Boards

`esp-agent` does not depend on a HAL, so the library itself compiles for every
Espressif target. What decides whether a chip can run an agent is flash: the
firmware reads the embedding model in place from flash, so the chip must both
have enough flash and map enough of it into its address space at once.

The examples that embed `usem-500k-en` produce application images of about
0.9 MB. 4 MB of flash is sufficient when the application partition can hold the
image. The `partition-model` example and the general-purpose and medical models
need a board with 16 MB of flash. CI builds and lints the example firmware for
every supported chip on each pull request. The measurements in the
[baseline](baseline.md) come from an ESP32-S3.

## Supported chips

| Chip      | Architecture | Rust target                     | Example feature | Recipes                    |
| --------- | ------------ | ------------------------------- | --------------- | -------------------------- |
| ESP32-S3  | Xtensa       | `xtensa-esp32s3-none-elf`       | `esp32s3`       | `build_s3`, `run_s3`       |
| ESP32-S31 | RISC-V       | `riscv32imafc-unknown-none-elf` | `esp32s31`      | `build_s31`, `run_s31`     |
| ESP32-C5  | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32c5`       | `build_c5`, `run_c5`       |
| ESP32-C6  | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32c6`       | `build_c6`, `run_c6`       |
| ESP32-P4  | RISC-V       | `riscv32imafc-unknown-none-elf` | `esp32p4`       | `build_p4`, `run_p4`       |
| ESP32     | Xtensa       | `xtensa-esp32-none-elf`         | `esp32`         | `build_esp32`, `run_esp32` |
| ESP32-S2  | Xtensa       | `xtensa-esp32s2-none-elf`       | `esp32s2`       | `build_s2`, `run_s2`       |
| ESP32-C2  | RISC-V       | `riscv32imc-unknown-none-elf`   | `esp32c2`       | `build_c2`, `run_c2`       |
| ESP32-C3  | RISC-V       | `riscv32imc-unknown-none-elf`   | `esp32c3`       | `build_c3`, `run_c3`       |
| ESP32-C61 | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32c61`      | `build_c61`, `run_c61`     |
| ESP32-H2  | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32h2`       | `build_h2`, `run_h2`       |

For a board with at least 4 MB of flash, consider the
ESP32-S3-WROOM-1-N16R8, ESP32-C5-WROOM-1-N16R4, ESP32-C6-WROOM-1-N16, the
ESP32-P4-Function-EV-Board, or the ESP32-S31-Korvo-1. `esp-hal` supports the
ESP32-P4 from chip revision v3.0 and the ESP32-S31 is still at an early stage
there.

The default semantic-search firmware also fits on the 2 MB ESP32-H2 with its
default application partition. See the [ESP32-H2 series datasheet][h2-datasheet].

Only the ESP32-S3, ESP32-S31, ESP32-P4, and ESP32 have a floating-point unit. The
other chips compute embeddings with software floats and run slower.

The ESP32, ESP32-S2, and ESP32-C2 have no USB Serial/JTAG port, so their
examples use UART0 only. The other chips accept input on UART0 and on the USB
Serial/JTAG port.

Build and flash the example for one of them:

```sh
just build_c6
just run_c6
just run_c6 home-assistant
just run_h2
```

## What limits a larger model

The default model fits every supported chip. A larger model needs more flash and
more of it mapped at once, and these limits decide which chips can hold it:

| Chip      | Limit                                           |
| --------- | ----------------------------------------------- |
| ESP32     | Maps at most 4 MB of flash for read-only data.  |
| ESP32-S2  | Maps at most 4 MB of flash for read-only data.  |
| ESP32-C2  | Maps at most 4 MB of flash for read-only data.  |
| ESP32-C3  | Maps at most 8 MB of flash.                     |
| ESP32-C61 | Modules ship with 8 MB of flash at most.        |
| ESP32-H2  | Variants have 2 MB or 4 MB of in-package flash. |

None of the ESP32, ESP32-S2, ESP32-C2, and ESP32-C3 holds Potion 2M, whose image
is about 8.2 MB. `usem-1m-multilingual` needs almost all of a 4 MB flash, so
use it on larger boards.

## Port your own firmware

The library leaves the chip setup to your firmware. To run on a supported chip:

1. Enable the chip feature of `esp-hal`, `esp-alloc`, `esp-backtrace`, and
   `esp-bootloader-esp-idf`, and install a logger such as `esp-log`.
2. Build for the Rust target in the table.
3. Link with `-Tlinkall.x` from `esp-bootloader-esp-idf`. Check the
   [chip-specific flash limits](#what-limits-a-larger-model) when choosing a model.
4. Flash with a partition table whose application partition fits the image.

[h2-datasheet]: https://documentation.espressif.com/esp32-h2_datasheet_en.pdf#page=11
