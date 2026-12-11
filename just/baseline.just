# Print the host baseline: configuration, fixture quality, allocations, and the last criterion timings.
[group('baseline')]
baseline_report dir="target/criterion": download_bench_models
  {{ host_cargo }} run --locked --quiet --release --package esp-agent-bench --bin baseline_report --target host-tuple -- "{{ dir }}"

# Run every benchmark, then print the host baseline with the machine and compiler it ran on.
[group('baseline')]
baseline_host args="": (bench_all args)
  @echo "Machine: $(uname -srm)"
  @echo "Compiler: $(rustc +{{ host_toolchain }} --version)"
  @just baseline_report

# Every supported model, in the order of `MODELS` in examples/common/src/baseline.rs.
baseline_models := "potion-base-2M pubmedbert-base-embeddings-2M potion-base-4M"

# The µSEM research reference at each table encoding. These are not supported models.
usem_variants := "usem-d64-f32 usem-d64-f16 usem-d64-int8-table usem-d64-int8-row"

# Destination for saved images. The board recipe test uses its temporary directory.
baseline_image_dir := "target"

# Build the baseline firmware of one model for the ESP32-S3, print its flash image size, then flash it and open the monitor.
[group('baseline')]
baseline_s3 model="potion-base-2M" args="": download_bench_models
  #!/usr/bin/env bash
  set -euo pipefail
  rustc --version --verbose
  espflash --version
  features="$(just _baseline_features "{{ model }}")"
  image={{ quote(baseline_image_dir) }}/baseline-s3-{{ model }}.bin
  just _baseline_image_s3 "{{ model }}" "$image" {{ args }}
  echo "Flash image: $(wc -c < "$image") bytes"
  cargo run --locked --release --package baseline $features {{ args }}

# Build the baseline firmware of every model for the ESP32-S3 and print the flash image sizes as a Markdown table.
[group('baseline')]
baseline_sizes_s3: download_bench_models (_baseline_sizes_s3 baseline_models)

# Build the baseline firmware of the µSEM reference at each encoding for the ESP32-S3 and print the flash image sizes as a Markdown table.
[group('baseline')]
baseline_sizes_usem_s3: download_bench_models (_baseline_sizes_s3 usem_variants)

[private]
_baseline_sizes_s3 models:
  #!/usr/bin/env bash
  set -euo pipefail
  echo "| Model | Flash image |"
  echo "| --- | ---: |"
  for model in {{ models }}; do
    image={{ quote(baseline_image_dir) }}/baseline-s3-"$model".bin
    just _baseline_image_s3 "$model" "$image" >&2
    echo "| $model | $(wc -c < "$image") bytes |"
  done

# Verify that custom Cargo options size the image handed to the runner and cannot change the named model.
[group('baseline')]
test_baseline_s3:
  #!/usr/bin/env bash
  set -euo pipefail
  out="$(mktemp -d)"
  trap 'rm -rf "$out"' EXIT
  export CARGO_TARGET_XTENSA_ESP32S3_NONE_ELF_RUNNER="espflash save-image --chip esp32s3 --flash-size 16mb"
  just baseline_image_dir="$out" baseline_s3 potion-base-2M "--config 'profile.release.package.baseline.opt-level=0' -- '$out/runner.bin'"
  cmp "$out/baseline-s3-potion-base-2M.bin" "$out/runner.bin"
  if just baseline_image_dir="$out" baseline_s3 potion-base-2M "--features potion-4m -- '$out/runner.bin'" >"$out/conflict.log" 2>&1; then
    echo "expected conflicting model features to fail" >&2
    exit 1
  fi
  grep -F 'enable at most one model feature' "$out/conflict.log"

# Print the Cargo flags that select one model in the baseline firmware.
[private]
_baseline_features model:
  #!/usr/bin/env bash
  set -euo pipefail
  case "{{ model }}" in
    potion-base-2M) echo "--features potion-2m" ;;
    pubmedbert-base-embeddings-2M) echo "--features pubmedbert-2m" ;;
    potion-base-4M) echo "--features potion-4m" ;;
    usem-d64-f16 | usem-d64-f32 | usem-d64-int8-row | usem-d64-int8-table) echo "--features {{ model }}" ;;
    *)
      echo "unknown model '{{ model }}', use one of: {{ baseline_models }} {{ usem_variants }}" >&2
      exit 1
      ;;
  esac

# Build the release baseline firmware of one model for the ESP32-S3 and save its flash image.
[private]
[positional-arguments]
_baseline_image_s3 model image *args:
  #!/usr/bin/env bash
  set -euo pipefail
  features="$(just _baseline_features "{{ model }}")"
  image="$2"
  shift 2
  # Only arguments before Cargo's delimiter affect the build.
  build_arg_count=0
  for arg in "$@"; do
    [[ "$arg" != -- ]] || break
    ((build_arg_count += 1))
  done
  artifacts="$(mktemp -d)"
  trap 'rm -rf "$artifacts"' EXIT
  cargo build --locked --release --package baseline $features -Z unstable-options --artifact-dir "$artifacts" \
    "${@:1:build_arg_count}"
  mkdir -p "$(dirname "$image")"
  espflash save-image --chip esp32s3 --flash-size 16mb "$artifacts/baseline" "$image"
