# Changelog

All notable changes to this project are documented in this file.

## 0.10.0

Released on 2026-12-26

### Breaking changes

- **entity-resolution:** resolve scoped references against the entity catalog

> The target catalogs moved from esp-agent-turns to esp-agent-entity-resolution
> and are generic over the ID type. Import TargetCatalog, TargetLookup,
> TargetMatch, and CatalogError from esp_agent::entity_resolution instead of
> esp_agent::turns. TargetId is removed: use your own ID type, such as u32 or an
> enum. TargetCatalog takes it as a parameter (`static LAMPS: TargetCatalog<u32>
> = targets! { .. }`), and targets! accepts any constant expression as an ID.
> DynamicTargetCatalog is replaced by `EntityCatalog<T, S>` and DynamicTarget by
> `Entity<T, S>`, whose with_replies is now with_aliases; S is the scope type,
> () when unused. The replies keyword of targets! and the replies key of target!
> are renamed aliases. TurnHandler and TargetLookup have an associated type
> Target that replaces TargetId in resolve_targets, target_available,
> matches_target, and dispatch. `Conversation<A>` is now `Conversation<A, T>`
> and `TurnOutcome<S, E>` is now `TurnOutcome<S, E, T>`, where T is the target
> type. CommandHandler no longer defaults its catalog type to TargetCatalog. A
> previous-target reference to a single remembered target that the handler
> reports unavailable now returns TurnOutcome::NeedTarget instead of
> dispatching.

- **esp-agent:** remove the Agent factory (#135)

> esp_agent::Agent was removed. Use Embedder::new or Embedder::with_config and construct components directly. Keep the same Corpus value across requests to retain entries.

### Added

- Breaking: **entity-resolution:** resolve scoped references against the entity catalog

> Add esp-agent-entity-resolution, exposed by the facade as the entity_resolution
> module behind the entity-resolution feature, which turns enables. An
> EntityResolver owns an EntityCatalog of firmware entities with names, aliases,
> descriptions, and scopes. It resolves an informal reference to the canonical ID
> by exact name, group, choice, and alias in the requested scope, then by meaning,
> and reports ambiguity instead of guessing. It caches the embedded prototypes of
> every entry and refreshes them on insert, update, remove, and clear, so a stale
> ID is never returned. A group phrase keeps its whole membership in any scope.
> The resolver implements TargetLookup, so conversations can resolve descriptions
> by meaning, and a follow-up such as "turn it off" no longer dispatches a target
> that the catalog has removed. TurnHandler gains names_target, which tells a turn
> whether a selector names a target exactly, so a misspelled name is corrected
> before the meaning decides.

- **evidence:** return verbatim manual evidence with source ranges (#133)

> Add esp-agent-evidence, exposed by the facade as the evidence module behind the
> evidence feature, which enables search. An
> EvidenceExtractor takes the hits of a semantic or hybrid search, splits them
> into sentences, scores each sentence against the query with the static model, and
> returns verbatim spans with their hit, corpus index, payload, byte range, and
> score. Spans keep the prerequisites, negations, and references they depend on,
> fall back to the whole passage when the context is too large, and are dropped
> when their context lies outside the passage.
>
> An optional boost ranks sentences that repeat the query's identifiers first. It
> is off by default, because it passes the same cases as plain sentence similarity
> with every supported model on the pump manual fixture. The similarity threshold
> defaults to 0.64, the middle of the range where both usem models pass the most
> cases.
>
> Candidate, sentence, span, and byte limits are enforced without cutting a span,
> and Evidence reports what was omitted and whether the extractor abstained. A pump
> manual fixture compares extraction with search-only results, and the baseline
> page records quality, latency, and peak heap. With usem-500k-en, extraction
> passes 8 of 9 cases and returns 47% of the bytes of search alone, which passes
> 5 of 9. No threshold passes all nine: the warranty question scores 0.47 and the
> unanswerable price question 0.61.

- **retrieval:** search knowledge packed on the host from flash (#136)

> Firmware can now pack documents on the build machine with pack_corpus! or the
> esp-agent-corpus-packer library and load the result with PackedCorpus::from_bytes. The artifact
> holds the source text, the passage ranges, the precomputed vectors, and optional BM25 postings,
> and the device searches it in place: no chunking, passage embedding, or index building at boot,
> and neither the vectors nor the text are copied into RAM. PackedCorpus searches like Corpus,
> with the same rankings, filters, hints, and hit types, and rejects artifacts built for another
> model or embedder configuration, truncated or corrupted bytes, and non-finite vectors.
>
> The packed-corpus example answers questions about two manuals and, with its compare feature,
> measures boot time, heap, flash, and query latency against an in-memory corpus.

- **turns:** complete typed commands across conversation turns (#137)

> Derive typed drafts from command patterns and retain validated replies per session. Dispatch only complete requests against available targets.

### Changed

- Breaking: **esp-agent:** remove the Agent factory (#135)

> Let firmware own each component and keep its state across requests. Show direct construction in the guides and examples.

## 0.9.0

Released on 2026-12-15

### Breaking changes

- **search:** combine exact technical terms with semantic search (#126)

> Agent::search returns Result<Vec<TextHit>, SearchError>. Hit and TextHit gain the semantic and lexical component fields.

- **ranking:** share one ranking query across search, classification, and turns (#129)

> Knowledge<T> is renamed Corpus<T>, which searches its own
> texts with Corpus::search(query, top_k) and Corpus::search_into; Agent,
> AgentError, and SearchQuery are removed, and context_hits is replaced by
> search_into. Index, Hit, Component, LexicalIndex, LexicalConfig,
> LexicalScratch, SearchStrategy, FusionConfig, and SearchError move to
> esp-agent-ranking (esp-agent-retrieval and esp_agent::search still re-export
> them); SearchError gains UnsupportedRanking and MismatchedLexicalIndex.

- **esp-agent:** add the Agent factory for independent components (#130)

> SemanticClassifier no longer has a lifetime parameter. Write
> SemanticClassifier<K> instead of SemanticClassifier<'_, K>.

### Added

- Breaking: **search:** combine exact technical terms with semantic search (#126)

> A knowledge store can now keep an optional BM25 lexical index that keeps error codes, numbers, and units whole. Search queries choose a semantic, lexical, or hybrid strategy; hybrid search fuses bounded candidate pools by weighted score or reciprocal rank, applies strict filters to both branches, breaks ties by insertion order, and reports each branch's rank and score on every hit. Semantic search stays the default, and the baseline report compares quality, heap, flash, and latency of every strategy.

- Breaking: **ranking:** share one ranking query across search, classification, and turns (#129)

> A new esp-agent-ranking crate holds the vector and BM25 indexes, candidate
> selection, fusion, filters, and hints. Corpus search, label classification,
> and command turns each take the same Query, which borrows the input, ranks by
> meaning unless firmware picks another Ranking, excludes candidates with a
> strict filter, and orders equal evidence with a soft hint. Configuration
> errors are reported before any scoring or state change. Classifiers and
> command handlers can keep optional BM25 postings, and indexed handlers swap
> vocabulary and postings together or keep the previous pair. The facade exposes
> the crate as esp_agent::ranking behind a ranking feature that search,
> classifier, and turns enable. The baseline report compares accuracy, wrong
> actions against abstentions, memory, latency, and flash for each ranking.

- Breaking: **esp-agent:** add the Agent factory for independent components (#130)

> Agent holds one configured model and creates corpora, classifiers,
> conversations, and chunkers through the constructors of their layers. Each
> method exists only with the feature of its capability, and embedding needs no
> feature. Direct constructors stay public and return the same types.
>
> The crate root now exports Agent, Model, EmbedderConfig, and model!, plus Query
> and Ranking with the ranking feature. Embedder gains similarity, which the
> classifier delegates to.
>
> A classifier now owns a copy of its embedder. An empty one takes 184 bytes on
> 32-bit chips instead of 120. The model data stays shared.

## 0.8.0

Released on 2026-12-14

### Breaking changes

- **model:** load and pool f16 and int8 embedding tables (#115)

> model images use format version 2 with a 64-byte header, and version 1 images are rejected with ModelError::UnsupportedVersion. Repack them with esp-agent-pack.

- **search:** filter and hint searches with SearchQuery (#118)

> Agent::search now takes a SearchQuery instead of a text and a hit count, and Agent::search_with is removed. Write agent.search(SearchQuery::new(text, k)), and pass reusable buffers with .scratch(&mut scratch).context_hits(&mut hits).

- **model:** fingerprint models and refuse prototypes of another model (#120)

> model images use format version 3; repack them with esp-agent-pack, since version 2 images fail with ModelError::UnsupportedVersion. SemanticClassifier::add_prototype takes the model fingerprint as its second argument.

### Added

- **classifier:** explain, reject or clarify weak semantic matches (#107)
- **chunker:** split documents into traceable passages (#108)

> Preserve source ranges and token budgets with recursive and semantic chunking.

- Breaking: **model:** load and pool f16 and int8 embedding tables (#115)

> Model images use format version 2, which names the table's data type and scale layout. The loader checks scales, shapes, lengths and data types, and the embedder pools F16, INT8 per table and INT8 per row tables behind the new default-off f16 and int8 features. esp-agent-pack --encoding and model!(..., encoding = "...") quantize an F32 folder the same way, byte for byte with the usem fixtures. The baseline firmware measures the usem reference at each encoding on the ESP32-S3.

- Breaking: **search:** filter and hint searches with SearchQuery (#118)

> Firmware can now restrict a search to the passages that fit the device, such as its revision or active error code. A strict filter runs before the best hits are chosen, so a closer passage for the wrong device never appears, and an empty result stays empty. A hint ranks matching eligible passages first without widening the filter.

- Breaking: **model:** fingerprint models and refuse prototypes of another model (#120)

> esp-agent-pack and model! now compute a 64-bit FNV-1a fingerprint of a model's vocabulary, tokenizer settings, encoding, scales, and table. Model images move to format version 3 with a 72-byte header that stores it, and Model::from_bytes recomputes it and returns ModelError::FingerprintMismatch when the image is damaged. Model::fingerprint exposes the value.

- **examples:** use usem-500k-en by default and support six more chips (#123)

> The examples, run recipes and baseline budgets now use usem-500k-en with int8 weights, so the firmware image is about 0.9 MB. The examples also build for the ESP32, ESP32-S2, C2, C3, C61 and H2. The documentation lists every released usem model next to the general-purpose and medical models.

## 0.7.0

Released on 2026-12-09

### Breaking changes

- **retrieval:** rename the agent methods from prompt to search (#78)

> Agent::prompt and Agent::prompt_with are renamed to Agent::search and Agent::search_with.

- **esp-agent:** make search a default facade feature (#79)

> `default-features = false` on esp-agent now leaves out
> `Agent`, `Knowledge`, `Index`, and the other search items. Add
> `features = ["search"]` to keep them.

- **esp-agent:** group the facade exports into capability modules (#104)

> esp_agent no longer exports items at its crate root. Import them from esp_agent::model, esp_agent::classifier, esp_agent::search, or esp_agent::turns, and use #[commands(crate = ::esp_agent::turns)] to point the derive at the facade.

### Added

- Breaking: **esp-agent:** make search a default facade feature (#79)

> Stored-text search now sits behind the search feature of esp-agent, which is
> on by default. Firmware that only embeds text or recognizes commands can turn
> default features off and leave the retrieval crate out. A downstream test pins
> the crates each feature set compiles, new recipes lint every set on the host
> and on each chip, and just size_s3 measures the firmware image with and
> without search. The book, READMEs, and crate guide show the Cargo settings of
> each configuration.

- **classifier:** classify text and route it to firmware-defined labels (#102)

> Add the no_std esp-agent-classifier crate, re-exported by esp-agent behind the opt-in classifier feature. SemanticClassifier embeds the examples of each label once, ranks labels by their best example with ties in first-insertion order, compares two texts, accepts precomputed prototypes, and bounds labels and examples with typed errors. It depends only on esp-agent-model, so classification builds without search or turns. The README, the crate guide, and a new book page show classification-only routing and the memory cost of cached examples.

### Changed

- Breaking: **retrieval:** rename the agent methods from prompt to search (#78)
- Breaking: **esp-agent:** group the facade exports into capability modules (#104)

> The facade exported every item at its crate root. Each capability now lives in a module named after it: model, classifier, search, and turns. The crate root holds only these modules. The macros follow their capability: model! is in model, and targets!, target!, vocabulary!, and the TurnCommands derive are in turns. The derive names esp_agent::turns when firmware depends only on the facade. Samples in the book, the READMEs, and the rustdoc use the new paths, and the agent guides forbid top-level exports.

## 0.6.0

Released on 2026-12-08

### Breaking changes

- split esp-agent into model, retrieval, and turns crates (#53)

> Agent is retrieval-only. AgentBuilder and the conversation
> methods on Agent are removed. Conversation configures and handles turns.
> The esp-agent-macros crate is replaced by esp-agent-model-macros and
> esp-agent-turns-macros. Conversation, the catalogs, the vocabularies, and the
> turn macros are re-exported by esp-agent only with the `turns` feature.

- upgrade the esp crates to esp-hal 1.3 and Rust 1.100 (#56)

> the minimum supported Rust version of every crate is now 1.100.

### Changed

- Breaking: split esp-agent into model, retrieval, and turns crates (#53)

> Keep esp-agent as the firmware facade. Give each layer its own
> documentation and let Conversation handle commands with only an embedder.
> The facade re-exports esp-agent-turns only with the `turns` feature, off by
> default, so firmware that only embeds and searches text does not compile the
> turn crates. docs.rs builds with every feature and labels the gated items.

### Build

- Breaking: upgrade the esp crates to esp-hal 1.3 and Rust 1.100 (#56)

> Bump esp-hal to 1.3, esp-alloc to 0.12, esp-backtrace to 0.21, and
> esp-bootloader-esp-idf to 0.7. They need Rust 1.100, so the esp toolchain,
> the host toolchain, and the workspace rust-version move to 1.100.
>
> Replace the deprecated esp-println with esp-log. The new output module of
> example-common owns the transmit side of UART0 and USB Serial/JTAG and backs
> both the print! and println! macros and the logger. esp-backtrace reports
> panics through log. Replace the deprecated esp-storage with
> esp_hal::flash::Flash in the partition example.
>
> esp-bootloader-esp-idf now renders linkall.x with a ROM region that covers
> the whole flash window, so the local RISC-V linker script copies are gone.
> The reclaimed RAM of the ESP32-S3 shrank to 65552 bytes, so the heap adds
> a small region in main RAM to keep its size.
>
> Allow the 0BSD license of xarxa-driver, a new esp-hal dependency, drop the
> unused workspace readme field, and bump the stale dprint/check and
> taiki-e/install-action pins.

## 0.5.0

Released on 2026-12-04

### Breaking changes

- **turns:** match conversational turns by meaning

> turn takes a minimum similarity as its second argument and handlers receive the embedder and threshold.

### Added

- Breaking: **turns:** match conversational turns by meaning

> Rank the active command phrases and parse the winning command from the user's input.

### Changed

- **examples:** split the example firmware into one crate per folder

> The semantic-search, home-assistant, and partition-model binaries each get
> their own crate. The board setup, serial console, sample corpus, linker
> scripts, and potion-2M model they share move to examples/common.

## 0.4.0

Released on 2026-12-02

### Added

- **model:** load the model from a separate flash partition (#48)

> Firmware larger than the 16 MB app partition can now keep the model in its own flash partition. The new esp-agent-pack command packs a model folder into one image, and Model::from_bytes loads that image at run time from any byte slice, aligned or not, and reports damaged or mismatched images as a ModelError. The model compiler moved from esp-agent-macros into esp-agent-pack so the command and model! share it. The example firmware gains a partition-model demo for the ESP32-S3 with 16 MB of flash, and the book gains a guide page.

### Fixed

- **publish:** verify crates on the host target (#49)

> The workspace defaults to the ESP32-S3 target without std, so verifying the std esp-agent-pack crate failed during cargo publish.

## 0.3.0

Released on 2026-11-30

### Breaking changes

- **turns:** let users cancel a pending question with a cancel phrase (#45)

> TurnOutcome has a new Cancelled variant and VocabularyError a new CaptureInCancel variant, so exhaustive matches must handle them. RuntimeVocabulary::len and bytes also count cancel phrases.

### Added

- **agent:** let firmware cancel a question and forget the conversation (#44)
- Breaking: **turns:** let users cancel a pending question with a cancel phrase (#45)

> Handlers can recognize cancel phrases declared on the derive, in vocabulary!, or in a run-time vocabulary, so they switch with the command language. A cancel phrase drops the pending clarification, keeps the remembered targets, calls the handler's on_cancel hook with the dropped action, and returns TurnOutcome::Cancelled. CommandHandler::with_cancel takes a closure hook. The home assistant uses the hook to drop its brightness question.

## 0.2.0

Released on 2026-11-26

### Added

- build target catalogs from devices discovered at runtime (#39)

> Firmware that learns its devices after startup, from a scan or a coordinator, can now build a DynamicTargetCatalog and use it with TurnCommands::handler like a targets! catalog. The target! macro builds each entry from runtime IDs, names, and reply aliases, with positional or named arguments. insert_choice and insert_group keep the distinction between choosing one device and acting on a whole group, and remove and clear refresh the catalog between turns. Every insertion is checked with the rules targets! applies at build time and returns a CatalogError without changing the catalog. The handler now accepts any TargetLookup, which both catalogs implement.

- **commands:** switch command languages at run time (#38)

> Firmware can replace the phrases its command handler understands while a
> conversation is running. The agent keeps its remembered targets and any
> pending question across the switch.
>
> A language is either compiled into the firmware or received while it runs:
>
> - vocabulary! declares the phrases of one language for an action enum. A
>   previous phrase such as "spegnila" refers to the remembered target
>   without naming it.
> - RuntimeVocabulary builds a language from strings, such as those a
>   coordinator sends. Each phrase is checked with the rules of vocabulary!
>   within VocabularyLimits, and a bad or oversized phrase returns a
>   VocabularyError instead of aborting. It matches input like a compiled
>   vocabulary and matching allocates nothing.
>
> Build a switchable handler with CommandHandler::new, select a language with
> set_vocabulary, and restore the derived patterns with Vocabulary::derived.
> Both methods accept either kind of vocabulary. The TurnCommands derive also
> implements NamedActions, so run-time phrases name the variants directly.
>
> The pattern rules move to the new esp-agent-patterns crate, which the
> macros and the library share. It must be published before them.

## 0.1.0

Released on 2026-11-25

### Added

- support the ESP32-C5, ESP32-C6, and ESP32-P4 (#33)

> - feat: support the ESP32-C5, ESP32-C6, and ESP32-P4
>
> The example firmware now builds for every Espressif chip that can hold and
> map the 8.2 MB potion-2M image: ESP32-S3, ESP32-S31, ESP32-C5, ESP32-C6, and
> ESP32-P4. The RISC-V chips link with local copies of the esp-hal linker
> scripts whose ROM region is 16 MB, and build.rs picks them by chip feature
> because two chips share each RISC-V target.
>
> CI builds and lints every supported chip. The README and the new Supported
> Boards page list the supported chips and explain why the ESP32, ESP32-S2,
> ESP32-C2, ESP32-C3, ESP32-C61, and ESP32-H2 cannot hold the example model.
>
> - chore: point the PR template at the supported boards page

## 0.1.0-rc.1

Released on 2026-11-25

### Breaking changes

- turn the project into a library with an example firmware

> the crate no longer has the esp32s3 and esp32s31 features or a binary target; build the firmware from examples/semantic-search instead.

- load models with the model! macro (#10)

> VOCAB_SIZE, DIM, embedding_table, tokenizer, embedder, StaticEmbedder, EmbedderError, Vocab, and the console module are removed. Use model! and Embedder instead.

- rename the crate suite and repository to esp-agent (#13)

> the crate is now named esp-agent and is imported as
> esp_agent. Update the dependency name and the use paths in firmware.

- query stored texts through an agent (#23)

> Retriever is no longer public. Fill a Knowledge store and query it with Agent::prompt.

- refactor: use the agent in the example, benchmarks, and readme

* **agent:** add optional conversation context (#25)

> Agent owns its conversation memory, so it is no longer Copy and is Clone only when its payload is Clone.

### Added

- add interactive serial console for semantic search

> Replace the fixed demo in main with a prompt over the serial port. The
> firmware indexes a small set of sentences at boot, then embeds each typed
> line and prints the closest matches with cosine scores and timings.
>
> Input is read from both USB Serial/JTAG and UART0, since esp-println
> sends output to whichever one is active. Line editing lives in the new
> sans-IO console module.

- add ESP32-S31 firmware support

> Select the chip with Cargo features and link the full model on S31.

- add retrieval over stored texts (#14)

> Adds Index, an in-memory vector index with a payload per entry, and Retriever, which pairs it with an Embedder to search stored texts. Hits come back by descending cosine similarity, with ties in insertion order. The example firmware now searches with the retriever.

- Breaking: query stored texts through an agent (#23)

> - feat: add a shareable knowledge store
> - feat!: query stored texts through an agent

- Breaking: **agent:** add optional conversation context (#25)

> Resolve follow-up commands and demonstrate the flow on ESP32.

- declare device catalogs and turn commands

> Add typed command patterns, target lookup, and a firmware-owned brightness follow-up.

### Changed

- Breaking: turn the project into a library with an example firmware

> The firmware moves to the examples/semantic-search workspace crate, which owns the chip features, the heap, and the linker configuration. The root crate is now a chip-agnostic library that other ESP projects can depend on without inheriting linker settings.

- Breaking: load models with the model! macro (#10)

> Adds the esp-local-agent-macros crate. Its model! macro compiles any WordPiece model folder at build time into a Model value, so firmware can embed as many models as it needs. Embedder replaces StaticEmbedder and carries an EmbedderConfig that can be changed at run time. The potion-2M model and the serial console move into the example firmware.

- Breaking: rename the crate suite and repository to esp-agent (#13)

> Rename esp-local-agent to esp-agent and esp-local-agent-macros to
> esp-agent-macros, including the crate directories, the workspace
> manifests, the import path, the just recipes, the README, and the
> repository URLs.

### Performance

- add host benchmarks for tokenizing, embedding, and search (#21)

> Add the unpublished esp-agent-bench crate with criterion benchmarks in three groups: tokenize (normalization and WordPiece encoding), embed (embedding text and pooling), and search (storing texts and searching them with the Retriever and Index over 8 to 4096 texts). just bench_all runs every group and just bench <group> runs one. The Benchmark workflow runs them on every pull request, on every push to main, and on manual start, uploads target/criterion as the criterion-report artifact for 30 days, writes a table of the results with the new bench_report binary to the job summary, and posts it as a single updated comment on pull requests from this repository. The bench crate is excluded from the chip Clippy runs and linted on the host instead.

- reuse buffers when embedding and searching (#19)

> Adds Scratch and the encode_with, embed_with, search_into, and search_with methods. With warm buffers they allocate nothing, which a counting allocator in the tests checks. Normalization now runs in one pass, vocabulary lookups no longer build a key string, and search keeps only the top k hits. The existing methods keep their signatures and results.
