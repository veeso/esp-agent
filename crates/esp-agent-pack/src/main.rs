//! The `esp-agent-pack` command: packs a model folder into one image for a flash partition.

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs};

use esp_agent_pack::{Encoding, pack_with};

/// What the command prints for `--help` and for a wrong argument count.
const USAGE: &str = "Usage: esp-agent-pack [--encoding <f32|f16|int8-table|int8-row>] <MODEL_DIR> <OUTPUT>\n\n\
MODEL_DIR holds tokenizer.json and model.safetensors. OUTPUT is the model image to flash.\n\
--encoding chooses how the image stores the table; the default is f32.";

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let (encoding, paths) = match args.as_slice() {
        [flag, name, paths @ ..] if flag == "--encoding" => (Some(name), paths),
        paths => (None, paths),
    };
    let [model_dir, output] = paths else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let encoding = match encoding.map(|name| name.to_string_lossy().parse()) {
        Some(Ok(encoding)) => encoding,
        Some(Err(error)) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
        None => Encoding::F32,
    };
    match run(Path::new(model_dir), Path::new(output), encoding) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Packs `model_dir` and writes the image to `output`.
fn run(
    model_dir: &Path,
    output: &Path,
    encoding: Encoding,
) -> Result<(), Box<dyn std::error::Error>> {
    let image = pack_with(model_dir, encoding)?;
    fs::write(output, &image)
        .map_err(|error| format!("{path}: {error}", path = output.display()))?;
    println!(
        "wrote {bytes} bytes to {path}",
        bytes = image.len(),
        path = output.display()
    );
    Ok(())
}
