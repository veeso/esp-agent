//! The `esp-agent-pack` command: packs a model folder into one image for a flash partition.

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs};

use esp_agent_pack::pack;

/// What the command prints for `--help` and for a wrong argument count.
const USAGE: &str = "Usage: esp-agent-pack <MODEL_DIR> <OUTPUT>\n\n\
MODEL_DIR holds tokenizer.json and model.safetensors. OUTPUT is the model image to flash.";

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let [model_dir, output] = args.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(Path::new(model_dir), Path::new(output)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Packs `model_dir` and writes the image to `output`.
fn run(model_dir: &Path, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let image = pack(model_dir)?;
    fs::write(output, &image)
        .map_err(|error| format!("{path}: {error}", path = output.display()))?;
    println!(
        "wrote {bytes} bytes to {path}",
        bytes = image.len(),
        path = output.display()
    );
    Ok(())
}
