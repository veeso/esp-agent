//! Prints the host baseline: configuration, fixture quality, allocations, and timings.
//!
//! Usage: `baseline_report [DIR]`, where `DIR` defaults to `target/criterion` and holds the
//! results of the last benchmark run.
//! Use `baseline_report --edition MODEL REVISION FIXTURE DIR` for the quality report of a
//! language edition, where `DIR` holds the verified model image and translated workload.

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use esp_agent::model::{Embedder, Model, Scratch};
use esp_agent::search::{Agent, Knowledge, LexicalConfig, SearchQuery};
use esp_agent::turns::Conversation;
use esp_agent_bench::baseline::SEARCH_CASES;
use esp_agent_bench::console::SubmittedLine;
use esp_agent_bench::corpus::{CORPUS, TOP_K};
use esp_agent_bench::exact_terms::{EXACT_CASES, EXACT_CORPUS};
use esp_agent_bench::home::Home;
use esp_agent_bench::search_workload::{SearchWorkload, TRANSLATION_COUNT};
use esp_agent_bench::{BenchModel, MODELS, SENTENCE, corpus, quality, report};

// The counter replaces the global allocator of this binary only, never of the benchmarks.
#[path = "../../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

/// Counts the allocations of the first call and of a second call that reuses its buffers.
fn first_and_warmed(mut call: impl FnMut()) -> (usize, usize) {
    let first = allocation_counter::allocations_during(&mut call);
    let warmed = allocation_counter::allocations_during(&mut call);
    (first, warmed)
}

fn configuration(bench: &BenchModel) -> String {
    let spec = bench.spec;
    let embedder = Embedder::new(bench.model);
    let config = embedder.config();
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let rows = [
        (
            "Target",
            format!(
                "{arch}-{os}",
                arch = std::env::consts::ARCH,
                os = std::env::consts::OS
            ),
        ),
        ("Profile", profile.to_string()),
        ("Model", spec.name.to_string()),
        ("Hugging Face", spec.repository.to_string()),
        ("Model revision", spec.revision.to_string()),
        ("Model encoding", bench.model.encoding().to_string()),
        ("model.safetensors SHA-256", spec.model_sha256.to_string()),
        ("tokenizer.json SHA-256", spec.tokenizer_sha256.to_string()),
        ("max_length", config.max_length.to_string()),
        ("normalize", config.normalize.to_string()),
        ("Dimensions", bench.model.dim().to_string()),
        ("Vocabulary size", bench.model.vocab_size().to_string()),
        ("Corpus size", CORPUS.len().to_string()),
        ("Hits per search", TOP_K.to_string()),
    ];
    let mut table = String::from("### Configuration\n\n| Setting | Value |\n| --- | --- |\n");
    for (name, value) in rows {
        table.push_str(&format!("| {name} | {value} |\n"));
    }
    table
}

fn allocations(bench: &BenchModel) -> String {
    let model = bench.model;
    let embedder = Embedder::new(model);
    let mut scratch = Scratch::new();
    let mut out = vec![0.0; model.dim()];
    let embed = first_and_warmed(|| embedder.embed_with(SENTENCE, &mut scratch, &mut out));

    let mut knowledge = Knowledge::with_capacity(embedder, CORPUS.len());
    knowledge.extend(CORPUS.map(|text| (text, ())));
    let agent = Agent::new(model, &knowledge).expect("the corpus is embedded with the model");
    let mut scratch = Scratch::new();
    let mut hits = Vec::with_capacity(TOP_K);
    let search = first_and_warmed(|| {
        agent
            .search(
                SearchQuery::new(SENTENCE, TOP_K)
                    .scratch(&mut scratch)
                    .context_hits(&mut hits),
            )
            .expect("a semantic search cannot fail");
    });

    let mut conversation = Conversation::builder(embedder).context(2).build();
    let mut home = Home::new();
    let line = SubmittedLine::Complete(String::from("turn on the desk lamp"));
    let turn = first_and_warmed(|| {
        let _ = home.respond(&mut conversation, &line);
    });

    let mut table =
        String::from("### Allocations\n\n| Path | First use | Warmed |\n| --- | ---: | ---: |\n");
    for (path, (first, warmed)) in [
        ("Embedder::embed_with (SENTENCE)", embed),
        ("Agent::search, reused buffers (8 texts, top 3)", search),
        ("Home::respond (\"turn on the desk lamp\")", turn),
    ] {
        table.push_str(&format!("| {path} | {first} | {warmed} |\n"));
    }
    table
}

/// Prints how many cases of the baseline and of the exact-term workload each strategy passes.
fn strategies(bench: &BenchModel) -> String {
    let mut table = String::from(
        "### Search strategies\n\n| Strategy | Baseline passed | Exact terms passed |\n| --- | ---: | ---: |\n",
    );
    for (name, strategy) in quality::STRATEGIES {
        let passed = |results: Vec<quality::CaseResult>| {
            format!(
                "{passed} of {total}",
                passed = results.iter().filter(|case| case.passed).count(),
                total = results.len()
            )
        };
        let baseline = quality::run_search_strategy(bench.model, &CORPUS, &SEARCH_CASES, strategy);
        let exact =
            quality::run_search_strategy(bench.model, &EXACT_CORPUS, &EXACT_CASES, strategy);
        table.push_str(&format!(
            "| {name} | {baseline} | {exact} |\n",
            baseline = passed(baseline),
            exact = passed(exact),
        ));
    }
    table
}

/// Prints the heap that a lexical index holds next to the vectors of the first model.
fn lexical_index() -> String {
    let bench = &MODELS[0];
    let mut table = format!(
        "### Lexical index\n\n| Texts | Terms | Lexical index (bytes) | Vectors of {name} (bytes) |\n| ---: | ---: | ---: | ---: |\n",
        name = bench.spec.name
    );
    let small: Vec<String> = CORPUS.iter().map(|text| (*text).to_string()).collect();
    for texts in [small, corpus(1024), corpus(4096)] {
        let mut knowledge = Knowledge::with_capacity(Embedder::new(bench.model), texts.len())
            .with_lexical_index(LexicalConfig::default());
        knowledge.extend(texts.iter().map(|text| (text.as_str(), ())));
        let lexical = knowledge
            .lexical_index()
            .expect("the store has a lexical index");
        table.push_str(&format!(
            "| {texts} | {terms} | {heap} | {vectors} |\n",
            texts = texts.len(),
            terms = lexical.terms(),
            heap = lexical.heap_size(),
            vectors = texts.len() * bench.model.dim() * size_of::<f32>(),
        ));
    }
    table
}

/// Prints the table of every model with its shape and how many cases it passed.
fn models(results: &[Vec<quality::CaseResult>]) -> String {
    let mut table = String::from(
        "### Models\n\n| Model | Revision | Dimensions | Vocabulary size | Search passed | Turns passed |\n| --- | --- | ---: | ---: | ---: | ---: |\n",
    );
    for (bench, (search, turns)) in MODELS
        .iter()
        .zip(results.iter().map(|r| r.split_at(SEARCH_CASES.len())))
    {
        let passed = |cases: &[quality::CaseResult]| {
            format!(
                "{passed} of {total}",
                passed = cases.iter().filter(|case| case.passed).count(),
                total = cases.len()
            )
        };
        table.push_str(&format!(
            "| {name} | {revision} | {dim} | {vocab} | {search} | {turns} |\n",
            name = bench.spec.name,
            revision = bench.spec.revision,
            dim = bench.model.dim(),
            vocab = bench.model.vocab_size(),
            search = passed(search),
            turns = passed(turns),
        ));
    }
    table
}

fn print_report() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|argument| argument == "--edition") {
        let [_, name, revision, fixture, dir] = args.as_slice() else {
            return Err(io::Error::other(
                "expected --edition MODEL REVISION FIXTURE DIR",
            ));
        };
        return print_edition(name, revision, fixture, Path::new(dir));
    }

    let dir = args
        .first()
        .map_or_else(|| PathBuf::from("target/criterion"), PathBuf::from);
    let benchmarks = report::Results::read(&dir)?;
    let timings = MODELS
        .iter()
        .map(|bench| benchmarks.markdown(bench.spec.name))
        .collect::<std::io::Result<Vec<_>>>()?;
    let results: Vec<_> = MODELS
        .iter()
        .map(|bench| {
            let mut results = quality::run_search(bench.model);
            results.extend(quality::run_turns(bench.model));
            results
        })
        .collect();
    println!("## Host baseline\n");
    println!("{summary}", summary = models(&results));
    println!("{lexical}", lexical = lexical_index());
    for ((bench, results), timing) in MODELS.iter().zip(&results).zip(&timings) {
        println!("## {name}\n", name = bench.spec.name);
        println!("{configuration}", configuration = configuration(bench));
        println!("{quality}", quality = quality::markdown(results));
        println!("{strategies}", strategies = strategies(bench));
        println!("{allocations}", allocations = allocations(bench));
        println!("### Timing\n\n{timing}");
    }
    Ok(())
}

fn print_edition(name: &str, revision: &str, fixture: &str, dir: &Path) -> io::Result<()> {
    let image = std::fs::read(dir.join("packed.bin"))?;
    let model = Model::from_bytes(image.leak()).map_err(io::Error::other)?;
    let texts = std::fs::read(dir.join("baseline.json"))?;
    let texts: Vec<String> = serde_json::from_slice(&texts)?;
    let texts: [String; TRANSLATION_COUNT] = texts.try_into().map_err(|texts: Vec<_>| {
        io::Error::other(format!(
            "expected {TRANSLATION_COUNT} translations, got {count}",
            count = texts.len()
        ))
    })?;
    let texts = texts.each_ref().map(String::as_str);
    let searches = SearchWorkload::translated(&texts);
    let mut results = quality::run_search_workload(model, &searches);
    results.extend(quality::run_turns(model));
    println!("## Host baseline for {name}\n");
    println!("Model revision: `{revision}`\n");
    println!("Search fixture: <{fixture}>\n");
    println!("{report}", report = quality::markdown(&results));
    Ok(())
}

fn main() -> ExitCode {
    if let Err(error) = print_report() {
        eprintln!("baseline_report: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
