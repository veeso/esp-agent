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
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack {{ args }}
  cargo clippy --locked --release --package packed-corpus --features compare {{ args }}

# Run Clippy for the ESP32-S31.
[group('code-check')]
clippy_s31 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ s31_flags }} {{ args }}

# Run Clippy for the ESP32-C5.
[group('code-check')]
clippy_c5 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ c5_flags }} {{ args }}

# Run Clippy for the ESP32-C6.
[group('code-check')]
clippy_c6 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ c6_flags }} {{ args }}

# Run Clippy for the ESP32-P4.
[group('code-check')]
clippy_p4 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ p4_flags }} {{ args }}

# Run Clippy for the ESP32.
[group('code-check')]
clippy_esp32 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ esp32_flags }} {{ args }}

# Run Clippy for the ESP32-S2.
[group('code-check')]
clippy_s2 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ s2_flags }} {{ args }}

# Run Clippy for the ESP32-C2.
[group('code-check')]
clippy_c2 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ c2_flags }} {{ args }}

# Run Clippy for the ESP32-C3.
[group('code-check')]
clippy_c3 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ c3_flags }} {{ args }}

# Run Clippy for the ESP32-C61.
[group('code-check')]
clippy_c61 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ c61_flags }} {{ args }}

# Run Clippy for the ESP32-H2.
[group('code-check')]
clippy_h2 args="": download_test_model
  cargo clippy --locked --workspace --exclude esp-agent-bench --exclude esp-agent-corpus-packer --exclude esp-agent-pack --exclude {{ s3_only_package }} {{ h2_flags }} {{ args }}

# Run Clippy for every supported chip.
[group('code-check')]
clippy args="": (clippy_s3 args) (clippy_s31 args) (clippy_c5 args) (clippy_c6 args) (clippy_p4 args) (clippy_esp32 args) (clippy_s2 args) (clippy_c2 args) (clippy_c3 args) (clippy_c61 args) (clippy_h2 args)

# Facade feature sets the feature checks cover: minimal, default, ranking-only, turns-only, entity-resolution-only, chunker-only, classifier-only, evidence-only, search with turns, all layers, and the table encodings alone and with every layer.
[private]
_clippy_features cargo flags args:
  #!/usr/bin/env bash
  set -euo pipefail
  for features in "--no-default-features" "" "--no-default-features --features ranking" "--no-default-features --features turns" "--no-default-features --features entity-resolution" "--no-default-features --features chunker" "--no-default-features --features classifier" "--no-default-features --features evidence" "--no-default-features --features corpus-packer" "--features turns" "--features chunker,classifier,corpus-packer,evidence,turns" "--no-default-features --features f16" "--no-default-features --features int8" "--no-default-features --features f16,int8" "--features f16,int8,chunker,classifier,corpus-packer,evidence,turns"; do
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

# Run Clippy for each facade feature set for the ESP32.
[group('code-check')]
clippy_features_esp32 args="": (_clippy_features "cargo" ("--lib " + esp32_target) args)

# Run Clippy for each facade feature set for the ESP32-S2.
[group('code-check')]
clippy_features_s2 args="": (_clippy_features "cargo" ("--lib " + s2_target) args)

# Run Clippy for each facade feature set for the ESP32-C2.
[group('code-check')]
clippy_features_c2 args="": (_clippy_features "cargo" ("--lib " + c2_target) args)

# Run Clippy for each facade feature set for the ESP32-C3.
[group('code-check')]
clippy_features_c3 args="": (_clippy_features "cargo" ("--lib " + c3_target) args)

# Run Clippy for each facade feature set for the ESP32-C61.
[group('code-check')]
clippy_features_c61 args="": (_clippy_features "cargo" ("--lib " + c61_target) args)

# Run Clippy for each facade feature set for the ESP32-H2.
[group('code-check')]
clippy_features_h2 args="": (_clippy_features "cargo" ("--lib " + h2_target) args)

# Run Clippy for each facade feature set on this computer and for every supported chip.
[group('code-check')]
clippy_features args="": (clippy_features_host args) (clippy_features_s3 args) (clippy_features_s31 args) (clippy_features_c5 args) (clippy_features_c6 args) (clippy_features_p4 args) (clippy_features_esp32 args) (clippy_features_s2 args) (clippy_features_c2 args) (clippy_features_c3 args) (clippy_features_c61 args) (clippy_features_h2 args)

# Run Clippy for the benchmarks on this computer with the standard Rust toolchain.
[group('code-check')]
clippy_bench args="": download_bench_models
  {{ host_cargo }} clippy --locked --package esp-agent-bench --all-targets --target host-tuple {{ args }}

# Run Clippy for the model packer on this computer with the standard Rust toolchain.
[group('code-check')]
clippy_pack args="":
  {{ host_cargo }} clippy --locked --package esp-agent-corpus-packer --package esp-agent-corpus-packer-macros --package esp-agent-pack --all-targets --target host-tuple {{ args }}

# Build the library documentation for the ESP32-S3 and deny warnings.
[group('code-check')]
doc_s3 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ args }}

# Build the library documentation for the ESP32-S31 and deny warnings.
[group('code-check')]
doc_s31 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ s31_target }} {{ args }}

# Build the library documentation for the ESP32-C5 and deny warnings.
[group('code-check')]
doc_c5 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ c5_target }} {{ args }}

# Build the library documentation for the ESP32-C6 and deny warnings.
[group('code-check')]
doc_c6 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ c6_target }} {{ args }}

# Build the library documentation for the ESP32-P4 and deny warnings.
[group('code-check')]
doc_p4 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ p4_target }} {{ args }}

# Build the library documentation for the ESP32 and deny warnings.
[group('code-check')]
doc_esp32 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ esp32_target }} {{ args }}

# Build the library documentation for the ESP32-S2 and deny warnings.
[group('code-check')]
doc_s2 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ s2_target }} {{ args }}

# Build the library documentation for the ESP32-C2 and deny warnings.
[group('code-check')]
doc_c2 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ c2_target }} {{ args }}

# Build the library documentation for the ESP32-C3 and deny warnings.
[group('code-check')]
doc_c3 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ c3_target }} {{ args }}

# Build the library documentation for the ESP32-C61 and deny warnings.
[group('code-check')]
doc_c61 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ c61_target }} {{ args }}

# Build the library documentation for the ESP32-H2 and deny warnings.
[group('code-check')]
doc_h2 args="":
  RUSTDOCFLAGS="-D warnings" cargo doc --locked --release --no-deps --package esp-agent --package esp-agent-chunker --package esp-agent-classifier --package esp-agent-corpus-packer-macros --package esp-agent-entity-resolution --package esp-agent-evidence --package esp-agent-model --package esp-agent-model-macros --package esp-agent-patterns --package esp-agent-ranking --package esp-agent-retrieval --package esp-agent-turns --package esp-agent-turns-macros --features {{ library_features }} {{ h2_target }} {{ args }}

# Build the library documentation for every supported chip and deny warnings.
[group('code-check')]
doc args="": (doc_s3 args) (doc_s31 args) (doc_c5 args) (doc_c6 args) (doc_p4 args) (doc_esp32 args) (doc_s2 args) (doc_c2 args) (doc_c3 args) (doc_c61 args) (doc_h2 args)

# Build the facade documentation as docs.rs does, with the feature that each item needs.
[group('code-check')]
doc_docsrs args="":
  RUSTDOCFLAGS="--cfg docsrs -D warnings" cargo doc --locked --no-deps --package esp-agent --all-features --target-dir target/docsrs {{ args }}

# Run the model tests without the `f16` and `int8` features, which cover the rejection of those tables.
[group('code-check')]
test_minimal args="":
  {{ host_cargo }} test --locked --package esp-agent-model --target host-tuple {{ args }}

# Run the library tests on this computer with the standard Rust toolchain.
[group('code-check')]
test args="": download_test_model test_minimal
  {{ host_cargo }} test --locked {{ host_packages }} --features {{ library_features }} --target host-tuple {{ args }}

# Run the tests of one library package on this computer, such as `just test_crate esp-agent-turns "--test conversation"`.
[group('code-check')]
test_crate package args="": download_test_model
  {{ host_cargo }} test --locked --package {{ package }} --target host-tuple {{ args }}

# Run the library tests on this computer with coverage and write an LCOV report.
# cargo-llvm-cov does not accept `host-tuple`, so pass the host triple explicitly.
[group('code-check')]
coverage output="lcov.info" args="": download_test_model test_minimal
  {{ host_cargo }} llvm-cov test --locked {{ host_packages }} --features {{ library_features }} --target "$(rustc +{{ host_toolchain }} --print host-tuple)" --lcov --output-path {{ output }} {{ args }}

# Run the benchmark report tests and the model fixture checks on this computer with the standard Rust toolchain.
[group('code-check')]
test_bench args="": download_bench_models
  {{ host_cargo }} test --locked --package esp-agent-bench --lib --bins --tests --target host-tuple {{ args }}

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
