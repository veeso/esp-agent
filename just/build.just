# Example firmware crates that run on every supported chip.
example_packages := "--package baseline --package chunker --package classification --package home-assistant --package matcher --package semantic-search"

# Example firmware crate that only runs on the ESP32-S3.
s3_only_package := "partition-model"

# Cargo flag that selects the target of the ESP32-C5 and the ESP32-C6.
c5_target := "--target riscv32imac-unknown-none-elf"
c6_target := c5_target

# Cargo flag that selects the target of the ESP32-P4 and the ESP32-S31.
s31_target := "--target riscv32imafc-unknown-none-elf"
p4_target := s31_target

# Cargo flags that select each RISC-V chip: its target and the example chip feature.
c5_flags := c5_target + " --no-default-features --features baseline/esp32c5 --features chunker/esp32c5 --features classification/esp32c5 --features home-assistant/esp32c5 --features matcher/esp32c5 --features semantic-search/esp32c5"
c6_flags := c6_target + " --no-default-features --features baseline/esp32c6 --features chunker/esp32c6 --features classification/esp32c6 --features home-assistant/esp32c6 --features matcher/esp32c6 --features semantic-search/esp32c6"
p4_flags := p4_target + " --no-default-features --features baseline/esp32p4 --features chunker/esp32p4 --features classification/esp32p4 --features home-assistant/esp32p4 --features matcher/esp32p4 --features semantic-search/esp32p4"
s31_flags := s31_target + " --no-default-features --features baseline/esp32s31 --features chunker/esp32s31 --features classification/esp32s31 --features home-assistant/esp32s31 --features matcher/esp32s31 --features semantic-search/esp32s31"

# Cargo flag that sets the `espflash` runner of a chip whose target has no runner of its own in .cargo/config.toml.
c5_runner := "--config 'target.riscv32imac-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32c5\"'"
c6_runner := "--config 'target.riscv32imac-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32c6\"'"
p4_runner := "--config 'target.riscv32imafc-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32p4\"'"

# Standard Rust toolchain for regular computers; keep it equal to `workspace.package.rust-version`.
host_toolchain := "1.100"

# Cargo toolchain override for regular computers, which bypasses the ESP toolchain in rust-toolchain.toml.
host_cargo := "cargo +" + host_toolchain

# Library packages that build and test on regular computers.
host_packages := "--package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-model --package esp-agent-model-macros --package esp-agent-pack --package esp-agent-patterns --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros"

# Folder the example firmware and the tests embed the model from.
example_model_dir := "examples/common/model"

# Pinned Hugging Face revision of the potion-2M model the example and tests use.
example_model_url := "https://huggingface.co/minishlab/potion-base-2M/resolve/389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da"

# Folder that holds the other supported models, one folder per model, that only the benchmarks embed.
bench_models_dir := "examples/common/models"

# Download the potion-2M model the example firmware and the tests embed.
[group('build')]
download_test_model: (_download_model example_model_dir example_model_url "f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8" "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50")

# Download every supported model: the reference potion-2M model and the two models only the benchmarks embed.
[group('build')]
download_bench_models: download_test_model (_download_model (bench_models_dir + "/pubmedbert-base-embeddings-2M") "https://huggingface.co/NeuML/pubmedbert-base-embeddings-2M/resolve/175c20e200ec8780103bb998e1018df0b704a64b" "0f5f1fd6dbb25e22edc1bd1cf8ffa5089690a33cb29ab49896eed80ef687d110" "9355eae89d401cee6b1f7c9acaf4791191e3b22c918e5f616b6baea13b66e748") (_download_model (bench_models_dir + "/potion-base-4M") "https://huggingface.co/minishlab/potion-base-4M/resolve/9b3cff412d30be9ae8603fe10224c224f3401869" "8a7140edd17ffab30ddcff1135eda127df57abfae856203dbd7b3d061295c31a" "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50")

# Download `model.safetensors` and `tokenizer.json` of one model into `dir`, and check their checksums.
[private]
_download_model dir url model_sha256 tokenizer_sha256:
  #!/usr/bin/env bash
  set -euo pipefail
  mkdir -p "{{ dir }}"
  for entry in \
    "model.safetensors {{ model_sha256 }}" \
    "tokenizer.json {{ tokenizer_sha256 }}"
  do
    read -r name checksum <<< "$entry"
    path="{{ dir }}/$name"
    if [ -f "$path" ] && echo "$checksum  $path" | shasum -a 256 -c --status; then
      continue
    fi
    echo "downloading $name" >&2
    curl --fail --location --silent --show-error --output "$path.part" "{{ url }}/$name"
    if ! echo "$checksum  $path.part" | shasum -a 256 -c --status; then
      rm -f "$path.part"
      echo "checksum mismatch for $name from {{ url }}" >&2
      exit 1
    fi
    mv "$path.part" "$path"
  done

# Model image that `pack_model` writes and `flash_model_s3` flashes.
model_image := "target/potion-2M.bin"

# Pack the potion-2M example model into one image for a flash partition.
[group('build')]
pack_model: download_test_model
  {{ host_cargo }} run --locked --package esp-agent-pack --target host-tuple -- "{{ example_model_dir }}" "{{ model_image }}"

# Build the library for this computer with the standard Rust toolchain.
[group('build')]
build_host args="":
  {{ host_cargo }} build --locked {{ host_packages }} --target host-tuple {{ args }}

# Build the example firmware for the ESP32-S3 in release mode.
[group('build')]
build_s3 args="": download_test_model
  cargo build --locked --release {{ example_packages }} --package {{ s3_only_package }} {{ args }}

# Build the example firmware for the ESP32-S31 in release mode.
[group('build')]
build_s31 args="": download_test_model
  cargo build --locked --release {{ example_packages }} {{ s31_flags }} {{ args }}

# Build the example firmware for the ESP32-C5 in release mode.
[group('build')]
build_c5 args="": download_test_model
  cargo build --locked --release {{ example_packages }} {{ c5_flags }} {{ args }}

# Build the example firmware for the ESP32-C6 in release mode.
[group('build')]
build_c6 args="": download_test_model
  cargo build --locked --release {{ example_packages }} {{ c6_flags }} {{ args }}

# Build the example firmware for the ESP32-P4 in release mode.
[group('build')]
build_p4 args="": download_test_model
  cargo build --locked --release {{ example_packages }} {{ p4_flags }} {{ args }}

# Build the example firmware for every supported chip in release mode.
[group('build')]
build args="": (build_s3 args) (build_s31 args) (build_c5 args) (build_c6 args) (build_p4 args)

# Flash an example (semantic-search by default) to the ESP32-S3 and open the serial monitor. Cargo flags are optional.
[group('build')]
run_s3 scenario="" args="": download_test_model (_run "" scenario args)

# Flash an example (semantic-search by default) to the ESP32-S31 and open the serial monitor. Cargo flags are optional.
[group('build')]
run_s31 scenario="" args="": download_test_model (_run (s31_target + " --no-default-features --features esp32s31") scenario args)

# Flash an example (semantic-search by default) to the ESP32-C5 and open the serial monitor. Cargo flags are optional.
[group('build')]
run_c5 scenario="" args="": download_test_model (_run (c5_target + " --no-default-features --features esp32c5" + " " + c5_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32-C6 and open the serial monitor. Cargo flags are optional.
[group('build')]
run_c6 scenario="" args="": download_test_model (_run (c6_target + " --no-default-features --features esp32c6" + " " + c6_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32-P4 and open the serial monitor. Cargo flags are optional.
[group('build')]
run_p4 scenario="" args="": download_test_model (_run (p4_target + " --no-default-features --features esp32p4" + " " + p4_runner) scenario args)

# Flash the technical fault classification console to an ESP32-S3 and open the serial monitor.
[group('build')]
run_classification args="": (run_s3 "classification" args)

# Flash the manual chunking console to an ESP32-S3 and open the serial monitor.
[group('build')]
run_chunker args="": (run_s3 "chunker" args)

# Flash the matcher console to an ESP32-S3 and open the serial monitor.
[group('build')]
run_matcher args="": (run_s3 "matcher" args)

# Offset of the `model` partition in examples/partition-model/partitions.csv; keep them equal.
s3_model_offset := "0x310000"

# Pack the potion-2M model and write it to the model partition of an ESP32-S3 with 16 MB of flash.
[group('build')]
flash_model_s3 args="": pack_model
  espflash write-bin --chip esp32s3 {{ args }} {{ s3_model_offset }} "{{ model_image }}"

# Flash the partition-model demo to an ESP32-S3 with 16 MB of flash and open the serial monitor.
[group('build')]
run_s3_partition args="":
  cargo run --locked --release --package {{ s3_only_package }} --config 'target.xtensa-esp32s3-none-elf.runner="espflash flash --monitor --chip esp32s3 --flash-size 16mb --partition-table examples/partition-model/partitions.csv"' {{ args }}

# Compare the ESP32-S3 home-assistant image without and with the facade's `search` feature.
[group('build')]
size_s3: download_test_model
  #!/usr/bin/env bash
  set -euo pipefail
  elf="target/xtensa-esp32s3-none-elf/release/home-assistant"
  out="target/size"
  mkdir -p "$out"
  cargo build --locked --release --package home-assistant
  espflash save-image --chip esp32s3 --flash-size 16mb "$elf" "$out/turns.bin"
  cargo build --locked --release --package home-assistant --features esp-agent/search
  espflash save-image --chip esp32s3 --flash-size 16mb "$elf" "$out/turns-search.bin"
  without=$(wc -c < "$out/turns.bin" | tr -d ' ')
  with=$(wc -c < "$out/turns-search.bin" | tr -d ' ')
  echo "home-assistant without search: ${without} bytes"
  echo "home-assistant with search:    ${with} bytes"
  echo "difference:                    $((with - without)) bytes"

# Run one example firmware: a known scenario selects its package, Cargo flags are passed through.
[private]
_run chip_flags scenario args:
  cargo run --locked --release {{ chip_flags }} {{ if scenario == "" { "--package semantic-search" } else if scenario =~ '^(baseline|chunker|classification|matcher|semantic-search|home-assistant)$' { "--package " + scenario } else if scenario =~ '^-' { scenario } else { error("unknown scenario '" + scenario + "': use semantic-search, home-assistant, classification, matcher, chunker, or baseline") } }} {{ args }}

# Open the serial monitor without flashing.
[group('build')]
monitor args="":
  espflash monitor {{ args }}

# Remove Cargo build artifacts.
[group('build')]
[confirm("Are you sure you want to clean the build artifacts?")]
clean:
  cargo clean

# Refresh the workspace entries in Cargo.lock without upgrading dependencies.
[group('build')]
lock:
  cargo update --workspace
