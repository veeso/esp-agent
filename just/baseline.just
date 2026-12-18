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
baseline_models := "usem-500k-en usem-1m-en potion-base-2M pubmedbert-base-embeddings-2M potion-base-4M"

# Language editions have translated search fixtures and are selected separately.
usem_editions := "usem-500k-de usem-500k-es usem-500k-fr usem-500k-it usem-500k-zh usem-1m-de usem-1m-es usem-1m-fr usem-1m-it usem-1m-zh"

# The µSEM research reference at each table encoding. These are not supported models.
usem_variants := "usem-d64-f32 usem-d64-f16 usem-d64-int8-table usem-d64-int8-row"

# Destination for saved images. The board recipe test uses its temporary directory.
baseline_image_dir := "target"

# Build the baseline firmware of one model for the ESP32-S3, print its flash image size, then flash it and open the monitor.
[group('baseline')]
baseline_s3 model="usem-500k-en" args="":
  #!/usr/bin/env bash
  set -euo pipefail
  rustc --version --verbose
  espflash --version
  model={{ quote(model) }}
  features="$(just _baseline_features "$model")"
  read -r -a feature_flags <<< "$features"
  if [[ "$features" == "--features usem-edition" ]]; then
    edition="$(just {{ quote("bench_models_dir=" + bench_models_dir) }} _download_usem_edition "$model")"
    read -r ESP_AGENT_EDITION_REVISION ESP_AGENT_EDITION_FIXTURE <<< "$edition"
    ESP_AGENT_EDITION_DIR="$(cd {{ quote(bench_models_dir) }}/"$model" && pwd -P)"
    export ESP_AGENT_EDITION_MODEL="$model"
    export ESP_AGENT_EDITION_DIR ESP_AGENT_EDITION_REVISION ESP_AGENT_EDITION_FIXTURE
  else
    just download_test_model
    just {{ quote("bench_models_dir=" + bench_models_dir) }} _run_example provision --package baseline "${feature_flags[@]}"
  fi
  image={{ quote(baseline_image_dir) }}/baseline-s3-"$model".bin
  just _baseline_image_s3 "$model" "$image" {{ args }}
  echo "Flash image: $(wc -c < "$image") bytes"
  cargo run --locked --release --package baseline "${feature_flags[@]}" {{ args }}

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

# Verify model provisioning and the default firmware images handed to the runner.
[group('baseline')]
test_baseline_s3:
  #!/usr/bin/env bash
  set -euo pipefail
  out="$(mktemp -d)"
  trap 'rm -rf "$out"' EXIT

  just bench_models_dir="$out/models" _run_example provision --package baseline -- --features potion-2m
  test ! -e "$out/models"
  just bench_models_dir="$out/models" _run_example provision -pbaseline -F baseline/usem-1m-en,esp32s3
  test -s "$out/models/usem-1m-en/model.safetensors"
  test ! -e "$out/models/potion-base-2M"
  just bench_models_dir="$out/equals-models" _run_example provision -p=baseline -F=usem-1m-en
  test -s "$out/equals-models/usem-1m-en/model.safetensors"

  for flags in \
    '-vpbaseline --features usem-1m-en' \
    '--package baseline -vFusem-1m-en' \
    '-vp baseline -vF baseline/usem-1m-en,esp32s3' \
    '--package=baseline@0 --features=usem-1m-en' \
    '--manifest-path examples/baseline/Cargo.toml --features usem-1m-en' \
    '-vm=./examples/baseline/Cargo.toml -F usem-1m-en'; do
    cache="$(mktemp -d "$out/run-models.XXXXXX")"
    read -r -a cargo_args <<< "$flags"
    just bench_models_dir="$cache" _run_example provision "${cargo_args[@]}"
    cmp "$out/models/usem-1m-en/model.safetensors" "$cache/usem-1m-en/model.safetensors"
  done
  just bench_models_dir="$out/path-models" _run_example provision \
    --package "path+file://$(pwd -P)/examples/baseline#0" --features usem-1m-en
  cmp "$out/models/usem-1m-en/model.safetensors" "$out/path-models/usem-1m-en/model.safetensors"

  export CARGO_TARGET_XTENSA_ESP32S3_NONE_ELF_RUNNER="espflash save-image --chip esp32s3 --flash-size 16mb"
  just baseline_image_dir="$out" baseline_s3 potion-base-2M "--config 'profile.release.package.baseline.opt-level=0' -- '$out/runner.bin'"
  cmp "$out/baseline-s3-potion-base-2M.bin" "$out/runner.bin"
  if just baseline_image_dir="$out" baseline_s3 potion-base-2M "--features potion-4m -- '$out/runner.bin'" >"$out/conflict.log" 2>&1; then
    echo "expected conflicting model features to fail" >&2
    exit 1
  fi
  grep -F 'enable at most one model feature' "$out/conflict.log"

  cat >"$out/save-default-image" <<'RUNNER'
  #!/usr/bin/env bash
  exec espflash save-image --chip esp32s3 --flash-size 16mb "$1" "$(dirname "$0")/${1##*/}-default.bin"
  RUNNER
  chmod +x "$out/save-default-image"
  CARGO_TARGET_XTENSA_ESP32S3_NONE_ELF_RUNNER="$out/save-default-image" \
    just baseline_image_dir="$out" baseline_s3
  cmp "$out/baseline-s3-usem-500k-en.bin" "$out/baseline-default.bin"

  just run_s3 baseline "-- '$out/run-default.bin'"
  for firmware in "$out/baseline-default.bin" "$out/run-default.bin"; do
    LC_ALL=C grep -aFq 'Why does the motor shut down when it gets hot?' "$firmware"
  done
  CARGO_TARGET_XTENSA_ESP32S3_NONE_ELF_RUNNER="$out/save-default-image" just run_s3
  if [[ ! -s "$out/semantic-search-default.bin" ]]; then
    echo "expected bare just run_s3 to select semantic-search" >&2
    exit 1
  fi
  default_images=("$out/baseline-default.bin" "$out/run-default.bin" "$out/semantic-search-default.bin")
  for example in chunker classification entity-resolution evidence home-assistant matcher packed-corpus; do
    CARGO_TARGET_XTENSA_ESP32S3_NONE_ELF_RUNNER="$out/save-default-image" just run_s3 "$example"
    default_images+=("$out/$example-default.bin")
  done
  # Match the vocabulary, row scales, and INT8 weights in the pinned model image format.
  perl -e '
    use autodie;
    local $/;
    open my $model_file, "<:raw", shift;
    my $model = <$model_file>;
    for my $path (@ARGV) {
      open my $firmware_file, "<:raw", $path;
      my $firmware = <$firmware_file>;
      die "$path exceeds the 1 MiB flash image budget\n" if length($firmware) > 1024 * 1024;
      for my $section ([28, "vocabulary"], [44, "row scales"], [52, "INT8 weights"]) {
        my ($field, $name) = @$section;
        my ($offset, $length) = unpack("V2", substr($model, $field, 8));
        die "$path is missing the pinned model $name\n"
          unless $length && index($firmware, substr($model, $offset, $length)) >= 0;
      }
    }
  ' {{ quote(example_model_dir + "/packed.bin") }} "${default_images[@]}"

  # Intercept both hardware commands, including the partition runner set on Cargo's command line.
  cat >"$out/espflash" <<'ESPFLASH'
  #!/usr/bin/env bash
  set -euo pipefail
  out="$(dirname "$0")"
  unexpected_args() {
    echo "unexpected partition espflash arguments: $*" >&2
    exit 1
  }
  case "$1" in
    write-bin)
      [[ $# == 5 && $2 == --chip && $3 == esp32s3 && $4 == 0x310000 && $5 == "$out/partition-model.bin" ]] || unexpected_args "$@"
      ;;
    flash)
      [[ $# == 9 && $2 == --monitor && $3 == --chip && $4 == esp32s3 && $5 == --flash-size && $6 == 16mb ]] || unexpected_args "$@"
      [[ $7 == --partition-table && $8 == examples/partition-model/partitions.csv ]] || unexpected_args "$@"
      [[ ${9##*/} == partition-model && -s $9 ]] || unexpected_args "$@"
      awk -F '[[:space:]]*,[[:space:]]*' '$1 == "model" && $4 == "0x310000" { found = 1 } END { exit !found }' "$8"
      ;;
    *) unexpected_args "$@" ;;
  esac
  printf '%s\n' "$1" >> "$out/partition-run.log"
  ESPFLASH
  chmod +x "$out/espflash"
  test "$(PATH="$out:$PATH" command -v espflash)" = "$out/espflash"
  PATH="$out:$PATH" just model_image="$out/partition-model.bin" flash_model_s3
  cmp {{ quote(example_model_dir + "/packed.bin") }} "$out/partition-model.bin"
  PATH="$out:$PATH" just run_s3_partition --message-format=json >"$out/partition-build.jsonl"
  printf '%s\n' write-bin flash | cmp - "$out/partition-run.log"
  # Cargo reports the resolved features even when the artifact is fresh.
  perl -MJSON::PP -ne '
    my $message = decode_json($_);
    if ($message->{reason} eq "compiler-artifact" && $message->{target}{name} eq "esp_agent_model") {
      $int8 = grep { $_ eq "int8" } @{$message->{features}};
    }
    END { die "partition firmware must enable esp-agent-model/int8\n" unless $int8 }
  ' "$out/partition-build.jsonl"

  cat >"$out/record-firmware" <<'RUNNER'
  #!/usr/bin/env bash
  set -euo pipefail
  test -s "$1"
  printf '%s\n' "${1##*/}" >> "$(dirname "$0")/run-flags.log"
  RUNNER
  chmod +x "$out/record-firmware"
  (
    export CARGO_TARGET_XTENSA_ESP32S3_NONE_ELF_RUNNER="$out/record-firmware"
    just run_s3 '--verbose'
    just run_s3 '-- --package matcher'
    just run_s3 '' '--bin semantic-search'
    just run_s3 '-vpmatcher'
    just run_s3 '-vpbaseline --features usem-1m-en'
    just run_s3 '--manifest-path examples/baseline/Cargo.toml -vF baseline/usem-1m-en'
  )
  printf '%s\n' semantic-search semantic-search semantic-search matcher baseline baseline | cmp - "$out/run-flags.log"

  mkdir "$out/models/usem-500k-it"
  cp {{ quote(example_model_dir + "/packed.bin") }} "$out/models/usem-500k-it/packed.bin"
  just bench_models_dir="$out/models" baseline_image_dir="$out" baseline_s3 usem-500k-it "-- '$out/italian.bin'"
  echo "63a87d6795eb5871df86293f70d70396e862923af5f33637caf5d27f48c9abf7  $out/models/usem-500k-it/packed.bin" | shasum -a 256 -c
  cmp "$out/baseline-s3-usem-500k-it.bin" "$out/italian.bin"
  LC_ALL=C grep -aFq 'Perché il motore si spegne quando si scalda?' "$out/italian.bin"

  # Hold each transfer until both callers have written it to their staging paths.
  cat >"$out/curl" <<'CURL'
  #!/usr/bin/env bash
  set -euo pipefail
  out="$(dirname "$0")"
  while [[ "$1" != --output ]]; do shift; done
  name="${3##*/}"
  cp "$out/models/usem-500k-it/$name" "$2"
  touch "$out/$name.$DOWNLOAD_CALLER"
  for _ in {1..100}; do
    if [[ -f "$out/$name.1" && -f "$out/$name.2" ]]; then
      exit 0
    fi
    sleep 0.1
  done
  echo "timed out waiting for concurrent transfer of $name" >&2
  exit 1
  CURL
  chmod +x "$out/curl"
  DOWNLOAD_CALLER=1 PATH="$out:$PATH" just bench_models_dir="$out/shared" _download_usem_edition usem-500k-it >"$out/edition-1" &
  first=$!
  DOWNLOAD_CALLER=2 PATH="$out:$PATH" just bench_models_dir="$out/shared" _download_usem_edition usem-500k-it >"$out/edition-2" &
  second=$!
  status=0
  wait "$first" || status=$?
  wait "$second" || status=$?
  test "$status" -eq 0
  cmp "$out/edition-1" "$out/edition-2"
  for name in packed.bin baseline.json; do
    cmp "$out/models/usem-500k-it/$name" "$out/shared/usem-500k-it/$name"
  done

# Print the Cargo flags that select one model in the baseline firmware.
[private]
_baseline_features model:
  #!/usr/bin/env bash
  set -euo pipefail
  case {{ quote(model) }} in
    usem-500k-en) echo "--features usem-500k-en" ;;
    usem-1m-en) echo "--features usem-1m-en" ;;
    potion-base-2M) echo "--features potion-2m" ;;
    pubmedbert-base-embeddings-2M) echo "--features pubmedbert-2m" ;;
    potion-base-4M) echo "--features potion-4m" ;;
    usem-d64-f16 | usem-d64-f32 | usem-d64-int8-row | usem-d64-int8-table) echo "--features {{ model }}" ;;
    usem-500k-de | usem-500k-es | usem-500k-fr | usem-500k-it | usem-500k-zh | \
    usem-1m-de | usem-1m-es | usem-1m-fr | usem-1m-it | usem-1m-zh) echo "--features usem-edition" ;;
    *)
      echo "unknown model, use one of: {{ baseline_models }} {{ usem_variants }} {{ usem_editions }}" >&2
      exit 1
      ;;
  esac

# Print host search and turn quality for one dedicated µSEM language edition.
[group('baseline')]
baseline_report_edition model:
  #!/usr/bin/env bash
  set -euo pipefail
  model={{ quote(model) }}
  edition="$(just {{ quote("bench_models_dir=" + bench_models_dir) }} _download_usem_edition "$model")"
  read -r revision fixture <<< "$edition"
  just download_bench_models
  {{ host_cargo }} run --locked --quiet --release --package esp-agent-bench --bin baseline_report --target host-tuple -- \
    --edition "$model" "$revision" "$fixture" {{ quote(bench_models_dir) }}/"$model"

# Download an edition's published INT8 image and its dataset's translated baseline.
[private]
[positional-arguments]
_download_usem_edition model:
  #!/usr/bin/env bash
  set -euo pipefail
  model="$1"
  case "$model" in
    usem-1m-de) revision=9f65fea82b2f28d0bc937fd6b8071d752a007695; packed_sha=03c20c724b10167cba1353b3cfe515bd2f04ea41f28ec0d1b7e5a169987042e9 ;;
    usem-1m-es) revision=1b42605855d74c4a40c1b000a6c2e4ab16d1fe97; packed_sha=6ee7e115f696fa1e894f12b1a24e20e99e76136bbfd729e772cad89f537e8be9 ;;
    usem-1m-fr) revision=15c1dde63a3dcd68dc4d724d2203d5bd20b50066; packed_sha=7b1a8d5108061c7ccb1626bd77c797a37cae16322b2dad19c2f322e813e93772 ;;
    usem-1m-it) revision=03c0b949b27e065cb1da2ea64ddaa22d420ded0d; packed_sha=6a22c436ce595057a080195a7ff09ec34519520af030c6c9b5a657c3d470b162 ;;
    usem-1m-zh) revision=70d8ec805814f0a79316fde08193d93baff03fbb; packed_sha=bba8dbb889a1f75f33d8902bbd8ad17defb1fe23d2696c5d842d5df786900425 ;;
    usem-500k-de) revision=13a0b2c47dd9840a7c31fe009dbc55d0e7593f57; packed_sha=d5721f3d8ac0599f5d2c17a49b791c24806350fd09bc126ffec4046fb09e7db2 ;;
    usem-500k-es) revision=af6a9a7b281cf22932f74c2cfae96c9937f0b7cf; packed_sha=aa702e652db69110499271e6206fa1e89e7d1cccd790b9c13598fcda57bc2a9a ;;
    usem-500k-fr) revision=fc8c9be18230ccdaf944838768f6c4fedd87f822; packed_sha=a662f0e2a9ebe7de72d9781c6e75d951eee63249ff8b6f018d29cd85e446091f ;;
    usem-500k-it) revision=4531df291d0086798bb67e57a77db23eaefa7a76; packed_sha=63a87d6795eb5871df86293f70d70396e862923af5f33637caf5d27f48c9abf7 ;;
    usem-500k-zh) revision=60834acb0996d7ea76da9593a7c9941871b9cd80; packed_sha=0af3e4badb3fb4f404bd4c254539447c3218afd75a0f669af2ca8413a243369d ;;
    *) echo "unknown language edition '$model', use one of: {{ usem_editions }}" >&2; exit 1 ;;
  esac

  language="${model##*-}"
  case "$language" in
    de) fixture_revision=6c186d49536b6c1967b6be13bafd93f0feecc18d; fixture_sha=6d94806c2d33427d6f510173b3ca2bc90f7b25ab9d8abb4355aee11cb7c7cafb ;;
    es) fixture_revision=e7daa785c14f9881f56d3b2aac56ca71a521d371; fixture_sha=5e29bff21758b9e011167169e7136b321c615bfe44e68c3111fc6bdd7114a405 ;;
    fr) fixture_revision=ce6e2644aa834e2171701168fc75bffc5752e06e; fixture_sha=9213f86c213952ee2964cea17fb6f87c266b69871b6111280fabdfbcf40079dd ;;
    it) fixture_revision=27899ca861e6ece19755c3d38782ac394366e410; fixture_sha=10807fc4a03c70c84a4019a6d0e360102bbc163e3422d7c37dcf9da23c2014c0 ;;
    zh) fixture_revision=84c2799c43e523c135af1ea2e8769eeb27ca1cf8; fixture_sha=97c055151f2df701635d3ba66afbdc64cefd6a7f284f8ec71f2da692bbe57fec ;;
  esac

  dir={{ quote(bench_models_dir) }}/"$model"
  model_url="https://huggingface.co/veeso/$model/resolve/$revision"
  fixture_url="https://huggingface.co/datasets/veeso/usem-corpus-$language/resolve/$fixture_revision"
  just _download_files "$dir" "$model_url" "packed.bin:$packed_sha"
  just _download_files "$dir" "$fixture_url" "baseline.json:$fixture_sha"
  printf '%s %s/baseline.json\n' "$revision" "$fixture_url"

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
