mod linker {
    include!("../common/linker/build.rs");

    pub fn configure() {
        main();
    }
}

fn main() {
    linker::configure();
    #[cfg(feature = "usem-edition")]
    write_translated_workload();
}

#[cfg(feature = "usem-edition")]
fn write_translated_workload() {
    use std::path::PathBuf;
    use std::{env, fs};

    println!("cargo:rerun-if-env-changed=ESP_AGENT_EDITION_DIR");
    let edition = env::var_os("ESP_AGENT_EDITION_DIR")
        .expect("select a language edition with just baseline_s3 <model>");
    let fixture = PathBuf::from(edition).join("baseline.json");
    println!("cargo:rerun-if-changed={path}", path = fixture.display());
    let bytes = fs::read(&fixture)
        .unwrap_or_else(|error| panic!("cannot read {path}: {error}", path = fixture.display()));
    let translations: Vec<String> = serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("cannot parse {path}: {error}", path = fixture.display()));

    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    fs::write(
        output.join("baseline_translations.rs"),
        format!("{translations:?}"),
    )
    .expect("write baseline translations to Cargo's output directory");
}
