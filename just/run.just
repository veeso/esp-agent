# Cargo flag that sets the `espflash` runner of a chip whose target has no runner of its own in .cargo/config.toml.
c2_runner := "--config 'target.riscv32imc-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32c2\"'"
c3_runner := "--config 'target.riscv32imc-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32c3\"'"
c61_runner := "--config 'target.riscv32imac-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32c61\"'"
h2_runner := "--config 'target.riscv32imac-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32h2\"'"
c5_runner := "--config 'target.riscv32imac-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32c5\"'"
c6_runner := "--config 'target.riscv32imac-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32c6\"'"
p4_runner := "--config 'target.riscv32imafc-unknown-none-elf.runner=\"espflash flash --monitor --chip esp32p4\"'"

# Flash an example (semantic-search by default) to the ESP32-S3 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_s3 scenario="" args="": download_test_model (_run "" scenario args)

# Flash an example (semantic-search by default) to the ESP32-S31 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_s31 scenario="" args="": download_test_model (_run (s31_target + " --no-default-features --features esp32s31") scenario args)

# Flash an example (semantic-search by default) to the ESP32-C5 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_c5 scenario="" args="": download_test_model (_run (c5_target + " --no-default-features --features esp32c5" + " " + c5_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32-C6 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_c6 scenario="" args="": download_test_model (_run (c6_target + " --no-default-features --features esp32c6" + " " + c6_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32-P4 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_p4 scenario="" args="": download_test_model (_run (p4_target + " --no-default-features --features esp32p4" + " " + p4_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_esp32 scenario="" args="": download_test_model (_run (esp32_target + " --no-default-features --features esp32") scenario args)

# Flash an example (semantic-search by default) to the ESP32-S2 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_s2 scenario="" args="": download_test_model (_run (s2_target + " --no-default-features --features esp32s2") scenario args)

# Flash an example (semantic-search by default) to the ESP32-C2 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_c2 scenario="" args="": download_test_model (_run (c2_target + " --no-default-features --features esp32c2" + " " + c2_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32-C3 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_c3 scenario="" args="": download_test_model (_run (c3_target + " --no-default-features --features esp32c3" + " " + c3_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32-C61 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_c61 scenario="" args="": download_test_model (_run (c61_target + " --no-default-features --features esp32c61" + " " + c61_runner) scenario args)

# Flash an example (semantic-search by default) to the ESP32-H2 and open the serial monitor. Cargo flags are optional.
[group('run')]
run_h2 scenario="" args="": download_test_model (_run (h2_target + " --no-default-features --features esp32h2" + " " + h2_runner) scenario args)

# Flash the technical fault classification console to an ESP32-S3 and open the serial monitor.
[group('run')]
run_classification args="": (run_s3 "classification" args)

# Flash the manual chunking console to an ESP32-S3 and open the serial monitor.
[group('run')]
run_chunker args="": (run_s3 "chunker" args)

# Flash the evidence console to an ESP32-S3 and open the serial monitor.
[group('run')]
run_evidence args="": (run_s3 "evidence" args)

# Flash the matcher console to an ESP32-S3 and open the serial monitor.
[group('run')]
run_matcher args="": (run_s3 "matcher" args)

# Flash the packed-corpus console to an ESP32-S3 and open the serial monitor.
[group('run')]
run_packed_corpus args="": (run_s3 "packed-corpus" args)

# Flash the packed-corpus firmware that compares the packed and the in-memory corpus to an ESP32-S3 and open the serial monitor.
[group('run')]
bench_packed_corpus_s3 args="": download_test_model
  cargo run --locked --release --package packed-corpus --features compare {{ args }}

# Offset of the `model` partition in examples/partition-model/partitions.csv; keep them equal.
s3_model_offset := "0x310000"

# Pack the usem-500k-en model and write it to the model partition of an ESP32-S3 with 16 MB of flash.
[group('run')]
flash_model_s3 args="": pack_model
  espflash write-bin --chip esp32s3 {{ args }} {{ s3_model_offset }} "{{ model_image }}"

# Flash the partition-model demo to an ESP32-S3 with 16 MB of flash and open the serial monitor.
[group('run')]
run_s3_partition args="":
  cargo run --locked --release --package {{ s3_only_package }} --config 'target.xtensa-esp32s3-none-elf.runner="espflash flash --monitor --chip esp32s3 --flash-size 16mb --partition-table examples/partition-model/partitions.csv"' {{ args }}

# Run one example firmware, defaulting to semantic-search when no target is selected.
[private]
_run chip_flags scenario args:
  #!/usr/bin/env bash
  set -euo pipefail
  set -- {{ chip_flags }} {{ if scenario == "" { "" } else if scenario =~ '^(baseline|chunker|classification|entity-resolution|evidence|matcher|packed-corpus|semantic-search|home-assistant)$' { "--package " + scenario } else if scenario =~ '^-' { scenario } else { error("unknown scenario '" + scenario + "': use semantic-search, home-assistant, classification, matcher, chunker, entity-resolution, evidence, packed-corpus, or baseline") } }} {{ args }}
  just {{ quote("bench_models_dir=" + bench_models_dir) }} _run_example {{ if scenario == "" { "run-default" } else { "run" } }} "$@"

# Provision explicit baseline model features and optionally run the firmware.
[private]
[positional-arguments]
_run_example action *args:
  #!/usr/bin/env bash
  set -euo pipefail
  action="$1"
  shift
  run_args=(--locked --release "$@")
  has_selector=false
  package=
  manifest=
  features=()
  while (($#)); do
    arg="$1"
    shift
    case "$arg" in -- | - | [!-]*) break ;; esac

    # Cargo allows short switches before an option that consumes a value.
    if [[ "$arg" =~ ^-[qrv]*([pFmjZ])(=?)(.*)$ ]]; then
      arg="-${BASH_REMATCH[1]}"
      if [[ -n "${BASH_REMATCH[2]}${BASH_REMATCH[3]}" ]]; then
        arg+="=${BASH_REMATCH[3]}"
      fi
    fi
    case "$arg" in
      --package | --manifest-path | --bin | --example | --features | -p | -m | -F | \
      --config | --target | --target-dir | --profile | --jobs | --color | --message-format | -j | -Z)
        if (($#)) && [[ "$1" != -* ]]; then
          arg+="=$1"
          shift
        fi
        ;;
    esac
    case "${arg%%=*}" in
      --package | -p) has_selector=true; package="${arg#*=}" ;;
      --manifest-path | -m) has_selector=true; manifest="${arg#*=}" ;;
      --bin | --example)
        # With an empty scenario, these flags select a target within the package.
        if [[ "$action" == run ]]; then has_selector=true; fi
        ;;
      --features | -F) features+=("${arg#*=}") ;;
    esac
  done

  baseline=false
  case "$package" in
    baseline | baseline[@:]*) baseline=true ;;
    file://* | path+file://*)
      package_path="${package%%#*}"
      if [[ "${package_path#*://}" -ef examples/baseline ]]; then baseline=true; fi
      ;;
    '')
      if [[ "$manifest" -ef examples/baseline/Cargo.toml ]]; then baseline=true; fi
      ;;
  esac

  if "$baseline"; then
    IFS=$' ,\t\n' read -r -d '' -a features <<< "${features[*]-}" || true
    for feature in "${features[@]-}"; do
      case "${feature#baseline/}" in
        usem-1m-en) download=download_usem_1m_en ;;
        potion-2m) download=download_potion_2m ;;
        potion-4m) download=download_potion_4m ;;
        pubmedbert-2m) download=download_pubmedbert_2m ;;
        usem-d64-f16 | usem-d64-f32 | usem-d64-int8-row | usem-d64-int8-table) download=download_usem_lab ;;
        *) continue ;;
      esac
      just {{ quote("bench_models_dir=" + bench_models_dir) }} "$download"
    done
  fi

  if [[ "$action" == run || "$action" == run-default ]]; then
    if ! "$has_selector"; then
      run_args=(--package semantic-search "${run_args[@]}")
    fi
    cargo run "${run_args[@]}"
  fi

# Open the serial monitor without flashing.
[group('run')]
monitor args="":
  espflash monitor {{ args }}
