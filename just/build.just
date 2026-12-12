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

# Every facade feature the library tests and documentation enable.
library_features := "esp-agent/chunker,esp-agent/classifier,esp-agent/f16,esp-agent/int8,esp-agent/turns"

# Folder the example firmware and the tests embed the model from.
example_model_dir := "examples/common/model"

# Pinned Hugging Face revision of the potion-2M model the example and tests use.
example_model_url := "https://huggingface.co/minishlab/potion-base-2M/resolve/389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da"

# Folder that holds the other supported models, one folder per model, that only the benchmarks embed.
bench_models_dir := "examples/common/models"

# Download the potion-2M model the example firmware and the tests embed.
[group('build')]
download_test_model: (_download_model example_model_dir example_model_url "f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8" "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50")

# Folder that holds the µSEM research fixtures: the F32 reference model and its low-precision variants.
usem_lab_dir := bench_models_dir + "/usem-lab"

# Pinned Hugging Face revisions of the µSEM F32 reference and of its low-precision variants.
usem_reference_url := "https://huggingface.co/veeso/usem-lab-potion-2m-embedded-en/resolve/24153ed1a280396342271b3163d1174b1764e4cb/c3-embedded-adapted"
usem_lab_url := "https://huggingface.co/veeso/usem-lab-embedded-en-precision-width/resolve/5fc34580094be7c7b2da6e43f489a884649d4e46"

# Folder and pinned revision of two µSEM shapes with equal size and width but different rows.
usem_shapes_dir := bench_models_dir + "/usem-shapes"
usem_shapes_url := "https://huggingface.co/veeso/usem-lab-embedded-en-shapes/resolve/19451c248ed74978849663fb57ddebd38309e7f7"

# Download every supported model: the reference potion-2M model and the two models only the benchmarks embed.
# The µSEM fixtures and the two µSEM shapes come with them.
[group('build')]
download_bench_models: download_test_model download_usem_lab download_usem_shapes (_download_model (bench_models_dir + "/pubmedbert-base-embeddings-2M") "https://huggingface.co/NeuML/pubmedbert-base-embeddings-2M/resolve/175c20e200ec8780103bb998e1018df0b704a64b" "0f5f1fd6dbb25e22edc1bd1cf8ffa5089690a33cb29ab49896eed80ef687d110" "9355eae89d401cee6b1f7c9acaf4791191e3b22c918e5f616b6baea13b66e748") (_download_model (bench_models_dir + "/potion-base-4M") "https://huggingface.co/minishlab/potion-base-4M/resolve/9b3cff412d30be9ae8603fe10224c224f3401869" "8a7140edd17ffab30ddcff1135eda127df57abfae856203dbd7b3d061295c31a" "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50")

# Download the µSEM reference model and its low-precision variants, with the host outputs of each.
[group('build')]
download_usem_lab: (_download_files (usem_lab_dir + "/reference") (usem_reference_url) "model.safetensors:6b4ff8a08a4b6d82afc1e641fe4efe0e3f8f478fb69875be49cd60dfe383b383" "tokenizer.json:eb2851b9eb7b73b2194d5bc2866762a2d8d8b1c745491c5d870cd92b4e5d083c") (_download_files (usem_lab_dir + "/d16-f32") (usem_lab_url + "/d16-f32") "model.safetensors:ea1cce3e9886b10e4802b0e85033d460185e69b3cbdcd03247e410dbddcb8d63" "tokenizer.json:eb2851b9eb7b73b2194d5bc2866762a2d8d8b1c745491c5d870cd92b4e5d083c" "reference.json:c21244f0db3d308f07dbcef48ff6d0dbb4d4bf22ca5b89f53cda6e79dbb3fe20") (_download_files (usem_lab_dir + "/d32-f32") (usem_lab_url + "/d32-f32") "model.safetensors:4b0cac5c83020150c4802095a2a45f1246061c2a7ae7c134818589a50da89c94" "tokenizer.json:eb2851b9eb7b73b2194d5bc2866762a2d8d8b1c745491c5d870cd92b4e5d083c" "reference.json:3e81881044ba8503c3e8a09b40767d19011a3915c85e218f0613feda22eadb93") (_download_files (usem_lab_dir + "/d16-f16") (usem_lab_url + "/d16-f16") "packed.bin:983af970bf113891bb83e79dbeea80d5aa69c4fb997e62c554e56b1f3a7a7d23" "reference.json:b8ccf6b469e9e344d0e1f2f84f6089ef4a029df18c168fd6ba9a8475d597b748") (_download_files (usem_lab_dir + "/d16-int8-table") (usem_lab_url + "/d16-int8-table") "packed.bin:a3540abd661ee84189d64a54e9716d15ff38ed6ca14b2ca9c3d909186435f7cb" "reference.json:84dafc365c6f040ade3defc0c7874668c5373acee940c244cebd19ec443e00ee") (_download_files (usem_lab_dir + "/d16-int8-row") (usem_lab_url + "/d16-int8-row") "packed.bin:a4e7f2ebdf05cd19525de001a6c76790fecf0b2576bfb50f7fc68fe13b69c16d" "reference.json:d4d824278e7846db974325945014033e93580664dd46ee48fb2b88a4571b94b6") (_download_files (usem_lab_dir + "/d32-f16") (usem_lab_url + "/d32-f16") "packed.bin:c7306f70931c70eed7509780f38835eccdc068dedea39023b4341c3b753c80f8" "reference.json:52323287806bc1cb41ca8e2a7207121d94e237dfb608d412785351c55da10174") (_download_files (usem_lab_dir + "/d32-int8-table") (usem_lab_url + "/d32-int8-table") "packed.bin:91b66c94e83557293772c273279d8a02d08052b46de3cdb9c5660b398381ef29" "reference.json:e0fcce07262f4e7a9a33c46ee2936d28f9b64e714cea4449471d332742428408") (_download_files (usem_lab_dir + "/d32-int8-row") (usem_lab_url + "/d32-int8-row") "packed.bin:7979ffbf0972be9a4a2e6790ba8b95d0ec57323e66020d6d494486c1d9a07991" "reference.json:b038dca0918de49b4c3452b6b9c7911f19fe9f7f4068325efb9c5a312b64cf2f") (_download_files (usem_lab_dir + "/d64-f16") (usem_lab_url + "/d64-f16") "packed.bin:77261addd391beb8872c0130b66eb602b7ee1cc82adc04af12b3eaad34dca897" "reference.json:1bc6bde8efa87d62ffd217285e1f0c7e514dccd751efbf6af8a090712feadb48") (_download_files (usem_lab_dir + "/d64-int8-table") (usem_lab_url + "/d64-int8-table") "packed.bin:231de599238207c83021c441dc03d2c3c19e7292ae50045826d4add9a89ddd31" "reference.json:33be4994a400ff885674b7ddeaed0cd2c9e3c7fdee117745c37ac99ef69e5b5a") (_download_files (usem_lab_dir + "/d64-int8-row") (usem_lab_url + "/d64-int8-row") "packed.bin:2ab62278384390c94d5c8a9ecd7e5bf48ba48e9e5ce49de20d492ad59457f5aa" "reference.json:a44ad1d281fb88ba0b95b56eba7ab22e587e847f240faea3efb95e34f0223999")

# Download the 8,000 x 64 µSEM shape before and after training, for the model-mismatch tests.
[group('build')]
download_usem_shapes: (_download_model (usem_shapes_dir + "/v8k-d64-copied-start-int8-row") (usem_shapes_url + "/v8k-d64-copied-start-int8-row") "79e843496690c9266f675bdf59809e07b0615fb1fed72c4170a781f52c498312" "8bfe89452fb3571bb8735c1ea2e211e947aa1908c6d28b348d881998a0da40f6") (_download_model (usem_shapes_dir + "/v8k-d64-copied-trained-int8-row") (usem_shapes_url + "/v8k-d64-copied-trained-int8-row") "d21e0e02466b3da23859622585a6498355b482615b780f5dd914f4833eb29ba3" "8bfe89452fb3571bb8735c1ea2e211e947aa1908c6d28b348d881998a0da40f6")

# Download `model.safetensors` and `tokenizer.json` of one model into `dir`, and check their checksums.
[private]
_download_model dir url model_sha256 tokenizer_sha256: (_download_files (dir) (url) ("model.safetensors:" + model_sha256) ("tokenizer.json:" + tokenizer_sha256))

# Download files into `dir` from `url` and check their checksums. Each entry is `name:sha256`.
[private]
_download_files dir url +entries:
  #!/usr/bin/env bash
  set -euo pipefail
  mkdir -p "{{ dir }}"
  for entry in {{ entries }}; do
    name="${entry%%:*}"
    checksum="${entry#*:}"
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
