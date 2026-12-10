alias lint := clippy

# Format Markdown, Rust, TOML, and YAML files.
[group('code-check')]
fmt args="":
  dprint fmt {{ args }}

# Check formatting without changing files.
[group('code-check')]
fmt_check args="":
  dprint check {{ args }}

# Run Clippy for the ESP32-S3.
[group('code-check')]
clippy_s3 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-pack {{ args }}

# Run Clippy for the ESP32-S31.
[group('code-check')]
clippy_s31 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ s31_flags }} {{ args }}

# Run Clippy for the ESP32-C5.
[group('code-check')]
clippy_c5 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ c5_flags }} {{ args }}

# Run Clippy for the ESP32-C6.
[group('code-check')]
clippy_c6 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ c6_flags }} {{ args }}

# Run Clippy for the ESP32-P4.
[group('code-check')]
clippy_p4 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ p4_flags }} {{ args }}

# Run Clippy for every supported chip.
[group('code-check')]
clippy args="": (clippy_s3 args) (clippy_s31 args) (clippy_c5 args) (clippy_c6 args) (clippy_p4 args)

# Facade feature sets the feature checks cover: minimal, default, turns-only, chunker-only, classifier-only, search with turns, and all features.
[private]
_clippy_features cargo flags args:
  #!/usr/bin/env bash
  set -euo pipefail
  for features in "--no-default-features" "" "--no-default-features --features turns" "--no-default-features --features chunker" "--no-default-features --features classifier" "--features turns" "--features chunker,classifier,turns"; do
    echo "esp-agent: ${features:-default features}"
    {{ cargo }} clippy --locked --package esp-agent {{ flags }} $features {{ args }}
  done

# Run Clippy for each facade feature set and its tests on this computer with the standard Rust toolchain.
[group('code-check')]
clippy_features_host args="": download_test_model (_clippy_features host_cargo "--all-targets --target host-tuple" args)

# Run Clippy for each facade feature set for the ESP32-S3.
[group('code-check')]
clippy_features_s3 args="": (_clippy_features "cargo" "--lib" args)

# Run Clippy for each facade feature set for the ESP32-S31.
[group('code-check')]
clippy_features_s31 args="": (_clippy_features "cargo" ("--lib " + s31_target) args)

# Run Clippy for each facade feature set for the ESP32-C5.
[group('code-check')]
clippy_features_c5 args="": (_clippy_features "cargo" ("--lib " + c5_target) args)

# Run Clippy for each facade feature set for the ESP32-C6.
[group('code-check')]
clippy_features_c6 args="": (_clippy_features "cargo" ("--lib " + c6_target) args)

# Run Clippy for each facade feature set for the ESP32-P4.
[group('code-check')]
clippy_features_p4 args="": (_clippy_features "cargo" ("--lib " + p4_target) args)

# Run Clippy for each facade feature set on this computer and for every supported chip.
[group('code-check')]
clippy_features args="": (clippy_features_host args) (clippy_features_s3 args) (clippy_features_s31 args) (clippy_features_c5 args) (clippy_features_c6 args) (clippy_features_p4 args)

# Run Clippy for the benchmarks on this computer with the standard Rust toolchain.
[group('code-check')]
clippy_bench args="": download_bench_models
  {{ host_cargo }} clippy --locked --package esp-agent-bench --all-targets --target host-tuple {{ args }}

# Run Clippy for the model packer on this computer with the standard Rust toolchain.
[group('code-check')]
clippy_pack args="":
  {{ host_cargo }} clippy --locked --package esp-agent-pack --all-targets --target host-tuple {{ args }}

# Build the library documentation for the ESP32-S3 and deny warnings.
[group('code-check')]
doc_s3 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features esp-agent/chunker,esp-agent/classifier,esp-agent/turns {{ args }}

# Build the library documentation for the ESP32-S31 and deny warnings.
[group('code-check')]
doc_s31 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features esp-agent/chunker,esp-agent/classifier,esp-agent/turns {{ s31_target }} {{ args }}

# Build the library documentation for the ESP32-C5 and deny warnings.
[group('code-check')]
doc_c5 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features esp-agent/chunker,esp-agent/classifier,esp-agent/turns {{ c5_target }} {{ args }}

# Build the library documentation for the ESP32-C6 and deny warnings.
[group('code-check')]
doc_c6 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features esp-agent/chunker,esp-agent/classifier,esp-agent/turns {{ c6_target }} {{ args }}

# Build the library documentation for the ESP32-P4 and deny warnings.
[group('code-check')]
doc_p4 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features esp-agent/chunker,esp-agent/classifier,esp-agent/turns {{ p4_target }} {{ args }}

# Build the library documentation for every supported chip and deny warnings.
[group('code-check')]
doc args="": (doc_s3 args) (doc_s31 args) (doc_c5 args) (doc_c6 args) (doc_p4 args)

# Run the library tests on this computer with the standard Rust toolchain.
[group('code-check')]
test args="": download_test_model
  {{ host_cargo }} test --locked {{ host_packages }} --features esp-agent/chunker,esp-agent/classifier,esp-agent/turns --target host-tuple {{ args }}

# Run the library tests on this computer with coverage and write an LCOV report.
# cargo-llvm-cov does not accept `host-tuple`, so pass the host triple explicitly.
[group('code-check')]
coverage output="lcov.info" args="": download_test_model
  {{ host_cargo }} llvm-cov test --locked {{ host_packages }} --features esp-agent/chunker,esp-agent/classifier,esp-agent/turns --target "$(rustc +{{ host_toolchain }} --print host-tuple)" --lcov --output-path {{ output }} {{ args }}

# Run the benchmark report tests on this computer with the standard Rust toolchain.
[group('code-check')]
test_bench args="": download_bench_models
  {{ host_cargo }} test --locked --package esp-agent-bench --lib --bins --target host-tuple {{ args }}

# Check advisories, licenses, bans, and dependency sources.
[group('code-check')]
deny args="":
  cargo deny --workspace check {{ args }}

# Scan paths for verified or unknown secrets.
[group('code-check')]
scan_secrets *args=".":
  trufflehog filesystem {{ args }} --results=verified,unknown --fail --fail-on-scan-errors --no-update

# Point Git at the tracked hook directory.
[group('code-check')]
setup_githooks:
  git config core.hooksPath .githooks
  @echo "git hooks installed: core.hooksPath = .githooks"

# Run the complete local quality gate.
[group('code-check')]
check:
  just fmt_check
  just clippy "-- -D warnings"
  just clippy_features "-- -D warnings"
  just doc
  just build_host
  just clippy_bench "-- -D warnings"
  just clippy_pack "-- -D warnings"
  just test
  just test_bench
  just deny
