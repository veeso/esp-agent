//! The frozen labeled workload of the quality and resource baseline.
//!
//! The host report and the `baseline` firmware both run these cases against every supported
//! model, so their results compare directly. A label is the human truth: changing a case
//! changes the baseline, so do it only in a release that republishes the results.
//! The search cases are about the embedded areas of the corpus.
//!
//! This file imports nothing from `esp_agent` or `esp_hal`, so the host benchmarks include it
//! by path.

/// The kinds of case the baseline covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseKind {
    /// A query whose best text is known.
    Ranking,
    /// A command line that must run its action.
    Command,
    /// An input that two answers fit, so the library must ask or tie.
    Ambiguous,
    /// An input the corpus or the vocabulary does not support.
    Unsupported,
}

impl CaseKind {
    /// Every kind, in the order of the report.
    pub const ALL: [Self; 4] = [
        Self::Ranking,
        Self::Command,
        Self::Ambiguous,
        Self::Unsupported,
    ];

    /// The name the report prints.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ranking => "ranking",
            Self::Command => "command",
            Self::Ambiguous => "ambiguous",
            Self::Unsupported => "unsupported",
        }
    }
}

/// What a search case expects of the ranked hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchExpect {
    /// The text at this corpus index ranks first.
    Top(usize),
    /// No hit reaches [`MIN_SEARCH_SCORE`].
    NoMatch,
    /// The two corpus indexes rank first and second, in either order.
    Tie(usize, usize),
}

/// One query against the corpus.
#[derive(Debug, Clone, Copy)]
pub struct SearchCase {
    /// Unique name of the case.
    pub label: &'static str,
    /// What the case covers.
    pub kind: CaseKind,
    /// The query text.
    pub query: &'static str,
    /// The expected outcome.
    pub expect: SearchExpect,
}

/// One conversation with the simulated home.
#[derive(Debug, Clone, Copy)]
pub struct TurnCase {
    /// Unique name of the case.
    pub label: &'static str,
    /// What the case covers.
    pub kind: CaseKind,
    /// The lines the user submits, in order.
    pub lines: &'static [&'static str],
    /// The exact reply to the last line.
    pub reply: &'static str,
}

/// The lowest score at which a search hit counts as a match.
pub const MIN_SEARCH_SCORE: f32 = 0.20;

/// A supported embedding model, pinned to one Hugging Face revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    /// Short name of the model, used in reports and benchmark ids.
    pub name: &'static str,
    /// Hugging Face repository the model comes from.
    pub repository: &'static str,
    /// Hugging Face revision of the repository.
    pub revision: &'static str,
    /// SHA-256 of `model.safetensors`.
    pub model_sha256: &'static str,
    /// SHA-256 of `tokenizer.json`.
    pub tokenizer_sha256: &'static str,
}

/// The default model and the reference model: every budget of the baseline qualifies it only.
pub const USEM_500K_EN: ModelSpec = ModelSpec {
    name: "usem-500k-en",
    repository: "veeso/usem-500k-en",
    revision: "5f7084f9c9dbd1a129d7f086108503982c73e395",
    model_sha256: "79e843496690c9266f675bdf59809e07b0615fb1fed72c4170a781f52c498312",
    tokenizer_sha256: "8bfe89452fb3571bb8735c1ea2e211e947aa1908c6d28b348d881998a0da40f6",
};

/// The English µSEM model with 1M parameters.
pub const USEM_1M_EN: ModelSpec = ModelSpec {
    name: "usem-1m-en",
    repository: "veeso/usem-1m-en",
    revision: "ede5906bed07b15e93e86f1744109de7b9b4cb7c",
    model_sha256: "dc4dfcabc402d0170af9f3bee66481e0c39543f922626e96be6f90d57b4bb767",
    tokenizer_sha256: "6c89a74edc7fa1777ca0f839a9531c6442e1c3a5ebe8080b27b9d49d21f31416",
};

/// The potion static embedding model with 2M parameters.
pub const POTION_BASE_2M: ModelSpec = ModelSpec {
    name: "potion-base-2M",
    repository: "minishlab/potion-base-2M",
    revision: "389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da",
    model_sha256: "f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8",
    tokenizer_sha256: "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50",
};

/// The PubMedBERT static embedding model with 2M parameters.
pub const PUBMEDBERT_BASE_EMBEDDINGS_2M: ModelSpec = ModelSpec {
    name: "pubmedbert-base-embeddings-2M",
    repository: "NeuML/pubmedbert-base-embeddings-2M",
    revision: "175c20e200ec8780103bb998e1018df0b704a64b",
    model_sha256: "0f5f1fd6dbb25e22edc1bd1cf8ffa5089690a33cb29ab49896eed80ef687d110",
    tokenizer_sha256: "9355eae89d401cee6b1f7c9acaf4791191e3b22c918e5f616b6baea13b66e748",
};

/// The potion static embedding model with 4M parameters.
pub const POTION_BASE_4M: ModelSpec = ModelSpec {
    name: "potion-base-4M",
    repository: "minishlab/potion-base-4M",
    revision: "9b3cff412d30be9ae8603fe10224c224f3401869",
    model_sha256: "8a7140edd17ffab30ddcff1135eda127df57abfae856203dbd7b3d061295c31a",
    tokenizer_sha256: "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50",
};

/// Every supported model, the default and reference usem-500k-en first.
pub const MODELS: [ModelSpec; 5] = [
    USEM_500K_EN,
    USEM_1M_EN,
    POTION_BASE_2M,
    PUBMEDBERT_BASE_EMBEDDINGS_2M,
    POTION_BASE_4M,
];

const UNKNOWN: &str = "Sorry, I did not understand. Try \"Turn on the lamp\".";
const WHICH: &str = "Which lamp, the desk lamp or the floor lamp?";

// ANCHOR: search_cases
/// The search cases. Indexes refer to `CORPUS` of the `corpus` module.
pub const SEARCH_CASES: [SearchCase; 12] = [
    SearchCase {
        label: "motor-overheat",
        kind: CaseKind::Ranking,
        query: "Why does the motor shut down when it gets hot?",
        expect: SearchExpect::Top(0),
    },
    SearchCase {
        label: "bearing-replace",
        kind: CaseKind::Ranking,
        query: "When should I change the bearing?",
        expect: SearchExpect::Top(1),
    },
    SearchCase {
        label: "night-heating",
        kind: CaseKind::Ranking,
        query: "How warm is the house kept at night?",
        expect: SearchExpect::Top(2),
    },
    SearchCase {
        label: "wire-display",
        kind: CaseKind::Ranking,
        query: "Which pins does the screen use?",
        expect: SearchExpect::Top(3),
    },
    SearchCase {
        label: "wifi-password",
        kind: CaseKind::Ranking,
        query: "Where do I type the Wi-Fi password?",
        expect: SearchExpect::Top(4),
    },
    SearchCase {
        label: "arm-after-stop",
        kind: CaseKind::Ranking,
        query: "What does the arm do after an emergency stop?",
        expect: SearchExpect::Top(5),
    },
    SearchCase {
        label: "watchdog-meaning",
        kind: CaseKind::Ranking,
        query: "What does a watchdog reset mean?",
        expect: SearchExpect::Top(6),
    },
    SearchCase {
        label: "empty",
        kind: CaseKind::Unsupported,
        query: "",
        expect: SearchExpect::NoMatch,
    },
    SearchCase {
        label: "unknown-runes",
        kind: CaseKind::Unsupported,
        query: "ᚠᚢᚦ ᚨᚱᚲ",
        expect: SearchExpect::NoMatch,
    },
    SearchCase {
        label: "off-topic",
        kind: CaseKind::Unsupported,
        query: "best chocolate cake recipe",
        expect: SearchExpect::NoMatch,
    },
    SearchCase {
        label: "pump-bearing",
        kind: CaseKind::Ambiguous,
        query: "pump bearing",
        expect: SearchExpect::Tie(0, 1),
    },
    SearchCase {
        label: "crash-diagnosis",
        kind: CaseKind::Ambiguous,
        query: "find out why the device crashed",
        expect: SearchExpect::Tie(6, 7),
    },
];
// ANCHOR_END: search_cases

// ANCHOR: turn_cases
/// The turn cases, run against the simulated home of the `home-assistant` example.
pub const TURN_CASES: [TurnCase; 12] = [
    TurnCase {
        label: "typo-turn-on-desk",
        kind: CaseKind::Command,
        lines: &["tuna on the desk lamp"],
        reply: "The desk lamp is on.",
    },
    TurnCase {
        label: "paraphrase-put-on",
        kind: CaseKind::Command,
        lines: &["put the desk lamp on"],
        reply: "The desk lamp is on.",
    },
    TurnCase {
        label: "typo-turn-off-floor",
        kind: CaseKind::Command,
        lines: &["trun off the flor lamp"],
        reply: "The floor lamp is off.",
    },
    TurnCase {
        label: "dim-desk-30",
        kind: CaseKind::Command,
        lines: &["dim the desk lamb to 30%"],
        reply: "The desk lamp is at 30 percent.",
    },
    TurnCase {
        label: "set-floor-40",
        kind: CaseKind::Command,
        lines: &["set the floor lamp to 40 percent"],
        reply: "The floor lamp is at 40 percent.",
    },
    TurnCase {
        label: "group-on",
        kind: CaseKind::Command,
        lines: &["Turn on the living room lights"],
        reply: "The living room lights are on.",
    },
    TurnCase {
        label: "which-lamp",
        kind: CaseKind::Ambiguous,
        lines: &["Turn on the lamb"],
        reply: WHICH,
    },
    TurnCase {
        label: "on-or-off",
        kind: CaseKind::Ambiguous,
        lines: &["turn of the desk lamp"],
        reply: UNKNOWN,
    },
    TurnCase {
        label: "clarified-dim",
        kind: CaseKind::Ambiguous,
        lines: &["Dim the lamp to 37%", "The desk one"],
        reply: "The desk lamp is at 37 percent.",
    },
    TurnCase {
        label: "weather",
        kind: CaseKind::Unsupported,
        lines: &["what is the weather"],
        reply: UNKNOWN,
    },
    TurnCase {
        label: "unknown-lamp",
        kind: CaseKind::Unsupported,
        lines: &["turn on the attic lamp"],
        reply: "Please give the full command and name a lamp.",
    },
    TurnCase {
        label: "out-of-range",
        kind: CaseKind::Unsupported,
        lines: &["dim desk lamp to 150%"],
        reply: UNKNOWN,
    },
];
// ANCHOR_END: turn_cases

/// Tells whether the ranked `(corpus index, score)` hits meet `expect`.
pub fn search_passes(expect: SearchExpect, ranked: &[(usize, f32)]) -> bool {
    match expect {
        SearchExpect::Top(index) => ranked.first().is_some_and(|hit| hit.0 == index),
        SearchExpect::NoMatch => ranked.first().is_none_or(|hit| hit.1 < MIN_SEARCH_SCORE),
        SearchExpect::Tie(first, second) => match ranked {
            [a, b, ..] => (a.0 == first && b.0 == second) || (a.0 == second && b.0 == first),
            _ => false,
        },
    }
}

/// Tells whether the last reply of a conversation is the one the case expects.
pub fn turn_passes(case: &TurnCase, last_reply: Option<&str>) -> bool {
    last_reply == Some(case.reply)
}
