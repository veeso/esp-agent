#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use alloc::string::String;
use alloc::vec::Vec;

use esp_agent::model::{Embedder, Model, Scratch};
use esp_agent::search::{Agent, Hit, Knowledge, SearchQuery};
use esp_agent::turns::Conversation;
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::main;
use esp_hal::time::Instant;
#[cfg(not(feature = "usem-edition"))]
use example_common::baseline::ModelSpec;
use example_common::baseline::{SEARCH_CASES, TURN_CASES, search_passes, turn_passes};
use example_common::corpus::TOP_K;
use example_common::search_workload::SearchWorkload;
use example_common::{board, console, measure, println};

use crate::console::SubmittedLine;
use crate::home::Home;

extern crate alloc;

#[path = "../../home-assistant/src/home.rs"]
mod home;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

/// Rejects a build that enables two of the model features.
macro_rules! at_most_one_model {
    ($first:literal $(, $rest:literal)*) => {
        $(
            #[cfg(all(feature = $first, feature = $rest))]
            compile_error!("enable at most one model feature");
        )*
        at_most_one_model!($($rest),*);
    };
    () => {};
}

at_most_one_model!(
    "potion-2m",
    "potion-4m",
    "pubmedbert-2m",
    "usem-1m-en",
    "usem-500k-en",
    "usem-d64-f16",
    "usem-d64-f32",
    "usem-d64-int8-row",
    "usem-d64-int8-table",
    "usem-edition"
);

/// The static embedding model of this build, embedded in the firmware image and read in
/// place from flash. The path is relative to this crate.
#[cfg(feature = "potion-2m")]
static MODEL: Model = esp_agent::model::model!("../common/models/potion-base-2M");
#[cfg(feature = "potion-4m")]
static MODEL: Model = esp_agent::model::model!("../common/models/potion-base-4M");
#[cfg(feature = "pubmedbert-2m")]
static MODEL: Model = esp_agent::model::model!("../common/models/pubmedbert-base-embeddings-2M");
#[cfg(feature = "usem-1m-en")]
static MODEL: Model =
    esp_agent::model::model!("../common/models/usem-1m-en", encoding = "int8-row");
#[cfg(feature = "usem-d64-f16")]
static MODEL: Model =
    esp_agent::model::model!("../common/models/usem-lab/reference", encoding = "f16");
#[cfg(feature = "usem-d64-f32")]
static MODEL: Model = esp_agent::model::model!("../common/models/usem-lab/reference");
#[cfg(feature = "usem-d64-int8-row")]
static MODEL: Model =
    esp_agent::model::model!("../common/models/usem-lab/reference", encoding = "int8-row");
#[cfg(feature = "usem-d64-int8-table")]
static MODEL: Model = esp_agent::model::model!(
    "../common/models/usem-lab/reference",
    encoding = "int8-table"
);
#[cfg(not(any(
    feature = "potion-2m",
    feature = "potion-4m",
    feature = "pubmedbert-2m",
    feature = "usem-1m-en",
    feature = "usem-d64-f16",
    feature = "usem-d64-f32",
    feature = "usem-d64-int8-row",
    feature = "usem-d64-int8-table",
    feature = "usem-edition"
)))]
static MODEL: Model = esp_agent::model::model!("../common/model", encoding = "int8-row");

/// The name, revision, and checksums of [`MODEL`].
#[cfg(feature = "potion-2m")]
const SPEC: ModelSpec = example_common::baseline::POTION_BASE_2M;
#[cfg(feature = "potion-4m")]
const SPEC: ModelSpec = example_common::baseline::POTION_BASE_4M;
#[cfg(feature = "pubmedbert-2m")]
const SPEC: ModelSpec = example_common::baseline::PUBMEDBERT_BASE_EMBEDDINGS_2M;
#[cfg(feature = "usem-1m-en")]
const SPEC: ModelSpec = example_common::baseline::USEM_1M_EN;
/// The research reference that every µSEM encoding is built from. It is not one of the
/// supported models, so it is described here.
#[cfg(any(
    feature = "usem-d64-f16",
    feature = "usem-d64-f32",
    feature = "usem-d64-int8-row",
    feature = "usem-d64-int8-table"
))]
const SPEC: ModelSpec = ModelSpec {
    name: "usem-lab-potion-2m-embedded-en/c3-embedded-adapted",
    repository: "veeso/usem-lab-potion-2m-embedded-en",
    revision: "24153ed1a280396342271b3163d1174b1764e4cb",
    model_sha256: "6b4ff8a08a4b6d82afc1e641fe4efe0e3f8f478fb69875be49cd60dfe383b383",
    tokenizer_sha256: "eb2851b9eb7b73b2194d5bc2866762a2d8d8b1c745491c5d870cd92b4e5d083c",
};
#[cfg(not(any(
    feature = "potion-2m",
    feature = "potion-4m",
    feature = "pubmedbert-2m",
    feature = "usem-1m-en",
    feature = "usem-d64-f16",
    feature = "usem-d64-f32",
    feature = "usem-d64-int8-row",
    feature = "usem-d64-int8-table",
    feature = "usem-edition"
)))]
const SPEC: ModelSpec = example_common::baseline::USEM_500K_EN;

/// Model name and revision shown in the report.
#[cfg(feature = "usem-edition")]
const MODEL_NAME: &str = env!("ESP_AGENT_EDITION_MODEL");
#[cfg(feature = "usem-edition")]
const MODEL_REVISION: &str = env!("ESP_AGENT_EDITION_REVISION");
#[cfg(not(feature = "usem-edition"))]
const MODEL_NAME: &str = SPEC.name;
#[cfg(not(feature = "usem-edition"))]
const MODEL_REVISION: &str = SPEC.revision;

#[cfg(feature = "usem-edition")]
static SEARCH: SearchWorkload<'static> = SearchWorkload::translated(&include!(concat!(
    env!("OUT_DIR"),
    "/baseline_translations.rs"
)));
#[cfg(not(feature = "usem-edition"))]
static SEARCH: SearchWorkload<'static> = example_common::search_workload::ENGLISH_SEARCH;

/// The model feature of this build, if any.
const MODEL_FEATURE: &str = if cfg!(feature = "potion-2m") {
    ", potion-2m"
} else if cfg!(feature = "potion-4m") {
    ", potion-4m"
} else if cfg!(feature = "pubmedbert-2m") {
    ", pubmedbert-2m"
} else if cfg!(feature = "usem-1m-en") {
    ", usem-1m-en"
} else if cfg!(feature = "usem-500k-en") {
    ", usem-500k-en"
} else if cfg!(feature = "usem-d64-f16") {
    ", usem-d64-f16"
} else if cfg!(feature = "usem-d64-f32") {
    ", usem-d64-f32"
} else if cfg!(feature = "usem-d64-int8-row") {
    ", usem-d64-int8-row"
} else if cfg!(feature = "usem-d64-int8-table") {
    ", usem-d64-int8-table"
} else if cfg!(feature = "usem-edition") {
    ", usem-edition"
} else {
    ""
};

/// How many lamps the conversation remembers or offers in one question.
const CONTEXT_TARGETS: usize = 2;

/// How many warmed passes over a workload the warm latency averages.
const WARM_RUNS: u64 = 16;

/// The chip this build targets.
const CHIP: &str = if cfg!(feature = "esp32s3") {
    "ESP32-S3"
} else if cfg!(feature = "esp32s31") {
    "ESP32-S31"
} else if cfg!(feature = "esp32") {
    "ESP32"
} else if cfg!(feature = "esp32c2") {
    "ESP32-C2"
} else if cfg!(feature = "esp32c3") {
    "ESP32-C3"
} else if cfg!(feature = "esp32c5") {
    "ESP32-C5"
} else if cfg!(feature = "esp32c6") {
    "ESP32-C6"
} else if cfg!(feature = "esp32c61") {
    "ESP32-C61"
} else if cfg!(feature = "esp32h2") {
    "ESP32-H2"
} else if cfg!(feature = "esp32s2") {
    "ESP32-S2"
} else {
    "ESP32-P4"
};

/// What one pass over a workload cost.
#[derive(Debug, Clone, Copy, Default)]
struct Pass {
    /// Time of the first query or line, in microseconds.
    first_us: u64,
    /// Time of every query or line together, in microseconds.
    total_us: u64,
    /// Heap allocations the pass made.
    allocations: usize,
}

/// The measurements of one workload: its first pass, its warmed passes, and its verdicts.
#[derive(Debug, Clone, Copy)]
struct Workload<const N: usize> {
    first: Pass,
    warmed_allocations: usize,
    warm_mean_us: u64,
    verdicts: [bool; N],
}

impl<const N: usize> Workload<N> {
    /// Runs `pass` once cold, once more for the warmed allocations, then [`WARM_RUNS`] times
    /// for the mean latency of one of its `steps` queries or lines.
    fn measure(steps: u64, mut pass: impl FnMut(&mut [bool; N]) -> Pass) -> Self {
        let mut verdicts = [false; N];
        let first = pass(&mut verdicts);
        let warmed_allocations = pass(&mut verdicts).allocations;
        let mut total_us = 0;
        for _ in 0..WARM_RUNS {
            total_us += pass(&mut verdicts).total_us;
        }
        Self {
            first,
            warmed_allocations,
            warm_mean_us: total_us / (WARM_RUNS * steps),
            verdicts,
        }
    }

    fn passed(&self) -> usize {
        self.verdicts.iter().filter(|passed| **passed).count()
    }
}

/// Runs every search case once and times only the searches.
#[expect(
    clippy::large_stack_frames,
    reason = "the search query carries its strategy and lexical scratch, which adds a few dozen bytes"
)]
fn search_pass<'a>(
    agent: &Agent<'a, ()>,
    scratch: &mut Scratch,
    hits: &mut Vec<Hit<'a, ()>>,
    verdicts: &mut [bool; SEARCH_CASES.len()],
) -> Pass {
    let mut pass = Pass::default();
    let allocations = measure::allocations();
    for (position, case) in SEARCH_CASES.iter().enumerate() {
        let query = SEARCH.queries[position];
        let start = Instant::now();
        agent
            .search(
                SearchQuery::new(query, TOP_K)
                    .scratch(scratch)
                    .context_hits(hits),
            )
            .expect("a semantic search cannot fail");
        let us = start.elapsed().as_micros();
        if position == 0 {
            pass.first_us = us;
        }
        pass.total_us += us;
        let mut ranked = [(0, 0.0); TOP_K];
        for (slot, hit) in ranked.iter_mut().zip(hits.iter()) {
            *slot = (hit.index, hit.score);
        }
        verdicts[position] = search_passes(case.expect, &ranked[..hits.len()]);
    }
    pass.allocations = measure::allocations() - allocations;
    pass
}

/// Runs every turn case in a fresh conversation and times and counts only the replies.
#[allow(
    clippy::large_stack_frames,
    reason = "each case builds its own conversation, and the board report measures the stack used"
)]
fn turn_pass(model: Model, verdicts: &mut [bool; TURN_CASES.len()]) -> Pass {
    let mut pass = Pass::default();
    let mut first_line = true;
    for (position, case) in TURN_CASES.iter().enumerate() {
        let mut conversation = Conversation::builder(Embedder::new(model))
            .context(CONTEXT_TARGETS)
            .build();
        let mut home = Home::new();
        let mut last = None;
        for text in case.lines {
            let line = SubmittedLine::Complete(String::from(*text));
            let allocations = measure::allocations();
            let start = Instant::now();
            last = home.respond(&mut conversation, &line);
            let us = start.elapsed().as_micros();
            pass.allocations += measure::allocations() - allocations;
            if first_line {
                pass.first_us = us;
                first_line = false;
            }
            pass.total_us += us;
        }
        verdicts[position] = turn_passes(case, last.as_deref());
    }
    pass
}

fn row(name: &str, value: impl core::fmt::Display) {
    println!("| {name} | {value} |");
}

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    // generator version: 1.4.0
    // generator parameters: -o esp32s3 -o esp32s3-wroom-2 -o alloc -o log -o esp-backtrace -o ci -o agents -o zed -o esp

    let _input = board::init_serial();
    measure::paint_stack();

    #[cfg(feature = "usem-edition")]
    let model = Model::from_bytes(include_bytes!(concat!(
        env!("ESP_AGENT_EDITION_DIR"),
        "/packed.bin"
    )))
    .expect("load the verified edition image");
    #[cfg(not(feature = "usem-edition"))]
    let model = MODEL;

    let embedder = Embedder::new(model);
    let heap_before = measure::heap_used();
    let mut knowledge = Knowledge::with_capacity(embedder, SEARCH.corpus.len());
    knowledge.extend(SEARCH.corpus.map(|text| (text, ())));
    let index_bytes = measure::heap_used() - heap_before;
    let agent = Agent::new(model, &knowledge).expect("the corpus is embedded with the model");

    // The scratch buffers and the hit vector are created before the first pass, which warms them.
    let heap_before = measure::heap_used();
    let mut scratch = Scratch::new();
    let mut hits = Vec::with_capacity(TOP_K);
    let mut first_search_pass = true;
    let mut scratch_bytes = 0;
    let search =
        Workload::<{ SEARCH_CASES.len() }>::measure(SEARCH_CASES.len() as u64, |verdicts| {
            let pass = search_pass(&agent, &mut scratch, &mut hits, verdicts);
            if core::mem::take(&mut first_search_pass) {
                scratch_bytes = measure::heap_used() - heap_before;
            }
            pass
        });

    let turn_lines = TURN_CASES.iter().map(|case| case.lines.len() as u64).sum();
    let turns = Workload::<{ TURN_CASES.len() }>::measure(turn_lines, |verdicts| {
        turn_pass(model, verdicts)
    });

    let config = embedder.config();
    println!();
    println!("### Board configuration");
    println!();
    println!("| Setting | Value |");
    println!("| --- | --- |");
    row("Chip", CHIP);
    row("CPU clock", format_args!("{:?}", CpuClock::max()));
    row("PSRAM", "not enabled");
    row(
        "Profile",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
    );
    row(
        "Features",
        format_args!("{CHIP}, esp-agent/turns, example-common/measure{MODEL_FEATURE}"),
    );
    row("Model", MODEL_NAME);
    row("Model revision", MODEL_REVISION);
    row("Model encoding", model.encoding());
    #[cfg(feature = "usem-edition")]
    row("Search fixture", env!("ESP_AGENT_EDITION_FIXTURE"));
    row("max_length", config.max_length);
    row("normalize", config.normalize);

    println!();
    println!("### Board measurements");
    println!();
    println!("| Measure | Value |");
    println!("| --- | --- |");
    row("Heap size", format_args!("{} bytes", measure::heap_size()));
    row("Peak heap", format_args!("{} bytes", measure::heap_peak()));
    row("Index bytes", format_args!("{index_bytes} bytes"));
    row("Scratch bytes", format_args!("{scratch_bytes} bytes"));
    row(
        "Stack used",
        format_args!(
            "{} of {} bytes",
            measure::stack_used(),
            measure::stack_size()
        ),
    );
    row(
        "Search cold latency",
        format_args!("{} us", search.first.first_us),
    );
    row(
        "Search warm latency",
        format_args!("{} us per query", search.warm_mean_us),
    );
    row(
        "Turn cold latency",
        format_args!("{} us", turns.first.first_us),
    );
    row(
        "Turn warm latency",
        format_args!("{} us per line", turns.warm_mean_us),
    );
    row("Search allocations, first use", search.first.allocations);
    row("Search allocations, warmed", search.warmed_allocations);
    row("Turn allocations, first use", turns.first.allocations);
    row("Turn allocations, warmed", turns.warmed_allocations);
    row(
        "Search quality",
        format_args!("{} of {} passed", search.passed(), SEARCH_CASES.len()),
    );
    row(
        "Turn quality",
        format_args!("{} of {} passed", turns.passed(), TURN_CASES.len()),
    );
    row("Energy", "unmeasured");

    println!();
    println!("### Failing cases");
    println!();
    let mut none = true;
    for (case, passed) in SEARCH_CASES.iter().zip(search.verdicts) {
        if !passed {
            none = false;
            println!(
                "- {label} ({kind})",
                label = case.label,
                kind = case.kind.name()
            );
        }
    }
    for (case, passed) in TURN_CASES.iter().zip(turns.verdicts) {
        if !passed {
            none = false;
            println!(
                "- {label} ({kind})",
                label = case.label,
                kind = case.kind.name()
            );
        }
    }
    if none {
        println!("none");
    }

    #[cfg(any(
        feature = "usem-d64-f16",
        feature = "usem-d64-f32",
        feature = "usem-d64-int8-row",
        feature = "usem-d64-int8-table"
    ))]
    {
        // Eight fixed token IDs spread over the reference model's 16,000 rows.
        let ids = [42, 2095, 4079, 6037, 8081, 10039, 12049, 15999];
        let mut pooler = embedder;
        pooler.config_mut().normalize = false;
        let mut out = alloc::vec![0.0; pooler.dim()];
        pooler.pool(&ids, &mut out);
        core::hint::black_box(&out[..]);
        for batch in 1..=3 {
            let start = Instant::now();
            for _ in 0..256 {
                pooler.pool(core::hint::black_box(&ids), &mut out);
                core::hint::black_box(&out[..]);
            }
            let us = start.elapsed().as_micros();
            println!("Pooling batch {batch}: {us} us for 256 pools of 8 rows");
        }
    }

    let delay = Delay::new();
    loop {
        delay.delay_millis(1000);
    }
}
