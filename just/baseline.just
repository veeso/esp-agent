# Print the host baseline: configuration, fixture quality, allocations, and the last criterion timings.
[group('baseline')]
baseline_report dir="target/criterion": download_test_model
  {{ host_cargo }} run --locked --quiet --release --package esp-agent-bench --bin baseline_report --target host-tuple -- "{{ dir }}"

# Run every benchmark, then print the host baseline with the machine and compiler it ran on.
[group('baseline')]
baseline_host args="": (bench_all args)
  @echo "Machine: $(uname -srm)"
  @echo "Compiler: $(rustc +{{ host_toolchain }} --version)"
  @just baseline_report

# Build the baseline firmware for the ESP32-S3, print its flash image size, then flash it and open the monitor.
[group('baseline')]
baseline_s3 args="": download_test_model
  #!/usr/bin/env bash
  set -euo pipefail
  rustc --version --verbose
  espflash --version
  cargo build --locked --release --package baseline {{ args }}
  espflash save-image --chip esp32s3 --flash-size 16mb target/xtensa-esp32s3-none-elf/release/baseline target/baseline-s3.bin
  echo "Flash image: $(wc -c < target/baseline-s3.bin) bytes"
  cargo run --locked --release --package baseline {{ args }}
