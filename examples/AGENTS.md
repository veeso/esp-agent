# AGENTS.md: examples

Guidance for coding agents working in `examples/`. The root `AGENTS.md` still applies; this
file says how to write an example.

## What an example is

An example is a `#![no_std]`, `#![no_main]` firmware crate that shows one capability of the
`esp-agent` facade to a person holding a board. The person talks to it on the serial
console, so an example is also the demo that the documentation links to.

- There is one example per facade capability: `semantic-search` for `search` and `ranking`,
  `chunker`, `classification` and `matcher` for `classifier`, `entity-resolution`, and
  `home-assistant` for `turns`. A new capability module, and therefore every new
  layer crate behind one, ships with a new example in the change that introduces it. A
  capability without an example is not finished.
- `baseline` and `partition-model` are the only exceptions to the console loop below.
  `baseline` runs a frozen workload once at boot and prints its measurements.
  `partition-model` is the S3-only search console that loads its model from a flash
  partition.
- Add an example as a new folder with its own `Cargo.toml` and `src/main.rs`. Never add a
  second binary to an existing example.

## Console contract

Every interactive example follows the same shape, so a reader who knows one knows them all.

1. Initialize the board with `board::init_serial()` as the first statement of `main`.
2. Build the components once, before the first prompt, from the `Embedder`. A setup that cannot
   fail with the example data uses `.expect("<why it fits>")`, such as
   `.expect("route examples fit the default limits")`.
3. Print a banner that says what the example does and what to type. Do not wait for the
   user to guess:
   - one or two sentences naming the domain, such as "Describe a technical fault";
   - a `Try:` list with one prompt per line, indented by two spaces, in an order that tells
     a story;
   - the listed prompts must be real: each one produces the result the banner promises.
     Include at least one prompt that reaches the unhappy path of the capability (no match,
     ambiguous, rejected, or a clarifying question), so the reader sees it.
   - if the example holds data the user needs to refer to, such as the indexed sentences or
     the devices of each room, print it before the prompts.
4. Loop forever (`fn main() -> !`). The loop prints `PROMPT`, reads one line with
   `board::read_line`, handles it, prints the answer, and goes back to the prompt.
5. Handle `SubmittedLine::Truncated` with a one-line message that asks for a shorter input,
   then `continue`. Never process a truncated line.
6. Ignore a blank line with `continue`, unless the blank line has a documented meaning,
   such as cancelling a question in `home-assistant`. Say so in the banner.
7. Never panic on user input. Print a recoverable error with `println!` and keep looping. The
   `expect` calls belong to the setup and to the calls that cannot fail with the example
   data.

Output rules:

- Console text goes through `print!` and `println!` of `example-common`, so it reaches both
  UART0 and USB Serial/JTAG. Diagnostics for the developer, such as the model size or the
  number of indexed items, go through `log::info!`.
- Print a result in one or two lines that carry the evidence: the label with its score, the
  IDs that resolved, or the source range of a passage. Format scores with `{:.3}`.
- Use named format placeholders.
- Do not echo the input back and do not print decorative output. The terminal already
  shows what was typed.

## Source layout

- `src/main.rs` holds the I/O: the model and `Embedder` statics, the banner, and the loop. It
  stays short enough to read in one screen or two.
- The domain data and the setup of the components live in their own module files, named after
  the domain: `faults.rs`, `routes.rs`, `catalog.rs`, `manual.rs`, `home.rs`. These modules
  use only `esp-agent` and `core`/`alloc`. They never use `esp-hal` or `example-common`, so
  `crates/esp-agent/tests` can include them with `#[path = "..."]` and test the example data
  on the host. Add or extend that test when you add such a module.
- Shared board code belongs in `examples/common`, never copied into an example. Do not
  write your own serial reading, line editing, or output macros.
- Embed the model with `model!("../common/model", encoding = "int8-row")` into
  `static USEM: Model`, pair it with `static EMBEDDER: Embedder = Embedder::new(USEM)`, and
  create the components with the constructor of the capability, such as
  `Corpus::with_capacity(EMBEDDER, n)`. An example holds the components it needs for the
  duration of its loop and never rebuilds a store between requests.
- Call `esp_bootloader_esp_idf::esp_app_desc!()` and link `esp_backtrace as _`. Keep the
  `generator parameters:` comment of the examples that have one, and check it before changing
  code that depends on the generation options.
- Keep the code minimal. The examples are excerpted into the documentation, so prefer a
  few clear lines over a general helper.

## Cargo and chips

- Copy the `Cargo.toml` of the closest example. Package metadata is inherited from the
  workspace, `publish = false`, `build = "../common/linker/build.rs"`, and the
  `description` starts with "Example firmware:".
- Define one feature per chip that forwards to `esp-backtrace`, `esp-bootloader-esp-idf`,
  `esp-hal`, and `example-common`, with `esp32s3` as the default. Keep the features and the
  dependencies sorted alphabetically.
- Enable only the facade features the example needs, such as
  `esp-agent = { workspace = true, features = ["entity-resolution", "int8"] }`.
- The example must build for every supported chip, with exactly one chip feature per build.
  Do not use anything that is specific to one chip, except in `partition-model`.

## Documentation and registration

An example is not finished until it is wired into the rest of the repository. In the same
change:

- Add the example to the `examples/` list of the root `AGENTS.md` and to the layout in
  `README.md`.
- Add the package to `example_packages` and to the flags of every chip in `just/build.just`,
  to the scenario pattern and its error message in `just/run.just`, and to the example loop of
  `just/baseline.just`. Add a `run_<name>` recipe when the example deserves a shortcut, as
  `run_matcher` does.
- Write or extend the page of the capability in `docs/src/`, and include the code of the
  example through `ANCHOR` comments. Preserve existing `ANCHOR` comments when editing an
  example. Run `just book` afterward.
- Describe how to run the example with `just run_s3 <name>` in that page.
- Do not mention earlier versions of an example in the documentation or the code.

## Checks

- `just check` is the gate. It lints every example for every chip and runs the host tests
  that include the example data modules.
- Run the example on a board when you change its behavior (`just run_s3 <name>`), and type
  every prompt of the `Try:` list. The monitor needs a pseudo-terminal. If no board is
  available, say so explicitly: a green build does not prove that the prompts work.
