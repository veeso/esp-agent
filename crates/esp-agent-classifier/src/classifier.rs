//! The classifier firmware uses to rank labels by meaning.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use esp_agent_model::{Embedder, Scratch, cosine_similarity};
use esp_agent_ranking::_private::{Ranked, Ties, rank_rows, rank_semantic_groups};
use esp_agent_ranking::{
    Component, Index, LexicalConfig, LexicalIndex, LexicalScratch, Predicate, Query, Ranking,
    SearchError,
};

use crate::policy::{Evidence, MatchDecision, MatchPolicy, PolicyError, UnknownReason};

/// The reason a classifier refused an addition.
///
/// A refused addition leaves the classifier unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClassifierError {
    /// A precomputed vector was embedded by another model than the classifier's.
    ModelMismatch,
    /// A precomputed vector does not have as many floats as the model's embeddings.
    DimensionMismatch,
    /// A precomputed vector holds a `NaN` or an infinity.
    NonFiniteVector,
    /// Adding the label would exceed [`ClassifierLimits::max_labels`].
    TooManyLabels,
    /// Adding the examples would exceed [`ClassifierLimits::max_examples`].
    TooManyExamples,
    /// [`SemanticClassifier::with_lexical_index`] came after the first example.
    ///
    /// The postings must see every example text, so they exist before the first one.
    LateLexicalIndex,
    /// A classifier with a lexical index cannot store a vector without its text.
    PrototypeWithoutText,
    /// A reservation for the examples or their postings failed.
    OutOfMemory,
}

impl fmt::Display for ClassifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ModelMismatch => f.write_str("the vector was embedded by another model"),
            Self::DimensionMismatch => {
                f.write_str("the vector does not have as many floats as the model's embeddings")
            }
            Self::NonFiniteVector => f.write_str("the vector holds a NaN or an infinity"),
            Self::TooManyLabels => f.write_str("label limit reached"),
            Self::TooManyExamples => {
                f.write_str("adding these examples would exceed the example limit")
            }
            Self::LateLexicalIndex => {
                f.write_str("the lexical index must be added before the first example")
            }
            Self::PrototypeWithoutText => {
                f.write_str("a classifier with a lexical index needs the text of every example")
            }
            Self::OutOfMemory => f.write_str("out of memory while storing the examples"),
        }
    }
}

impl core::error::Error for ClassifierError {}

/// How much a [`SemanticClassifier`] may hold.
///
/// The defaults allow 16 labels and 64 examples in total. On a 32-bit chip, the payload
/// per example is `dim * 4 + 8` bytes for its vector, label index, and position among the
/// examples of its label. With potion-2M, this is 264 bytes per example or 16,896 bytes
/// for 64. Budget separately for labels, each with a `usize` example count and any
/// alignment padding, as well as spare vector capacity, postings, and allocator overhead.
///
/// A nonempty classification with at least one requested result needs the query embedding
/// and tokenizer workspace, plus working memory. Semantic classification and decisions keep
/// one winning example per eligible label, with working memory proportional to the number of
/// labels. Lexical and hybrid ranking use working memory proportional to the number of
/// examples, including the postings scratch. The returned vector holds up to
/// `min(top_k, label_count)` results with cloned labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassifierLimits {
    /// The most labels.
    pub max_labels: usize,
    /// The most examples in total, counting those added as prototypes.
    pub max_examples: usize,
}

impl ClassifierLimits {
    /// The default limits: 16 labels and 64 examples in total.
    pub const DEFAULT: Self = Self {
        max_labels: 16,
        max_examples: 64,
    };
}

impl Default for ClassifierLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A label with the score of its best example for a query.
///
/// With a semantic ranking, the score is a cosine similarity, so it is at most `1.0`. It says
/// how close the query is to the label's examples, not whether acting on the label is safe.
/// A lexical or hybrid ranking reports the BM25 or fused score of the best example instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RankedLabel<K> {
    /// The label whose examples are closest to the query.
    pub label: K,
    /// The score of the best example of the label.
    pub score: f32,
    /// The position of the best example among the examples of the label, starting at zero, in
    /// the order they were added. Equal scores keep the earliest example.
    pub example_index: usize,
    /// The semantic branch of a hybrid ranking, when the best example was among its
    /// candidates. Its rank counts examples, not labels.
    ///
    /// `None` for a semantic or lexical ranking.
    pub semantic: Option<Component>,
    /// The lexical branch of a lexical or hybrid ranking, when the best example was among its
    /// candidates. Its rank counts examples, not labels.
    ///
    /// `None` for a semantic ranking.
    pub lexical: Option<Component>,
}

/// A classifier that ranks firmware-defined labels by the meaning of a query.
///
/// Each label has one or more example phrases. [`add_examples`](Self::add_examples) embeds
/// them once and keeps only their vectors, so [`classify`](Self::classify) embeds just the
/// query and compares it with the stored vectors by cosine similarity.
///
/// A label scores as its best example and appears once in the results. With semantic ranking,
/// adding examples never lowers a label's score. Classification is prototype-based: it has no
/// trained head, so it does not guarantee zero-shot generalization, and a score is a
/// similarity rather than a safety decision.
///
/// A query is a [`Query`]: its [`Ranking`] picks the signals, its filter excludes labels, and
/// its hint ranks preferred labels first. [`with_lexical_index`](Self::with_lexical_index)
/// keeps BM25 postings of the example texts, which the lexical and hybrid rankings read.
///
/// The classifier keeps its own copy of the [`Embedder`], so it outlives the one it was built
/// from and later changes to that embedder do not affect it. The model data stays shared. Its
/// [`ClassifierLimits`] bound the labels and examples it stores, and the results of
/// [`classify`](Self::classify) by the labels.
#[derive(Debug, Clone)]
pub struct SemanticClassifier<K> {
    embedder: Embedder,
    limits: ClassifierLimits,
    /// The labels in the order they were first added.
    labels: Vec<Label<K>>,
    /// The example vectors, each with the position in `labels` of its owner.
    rows: Index<usize>,
    /// The position of each example among the examples of its label.
    ordinals: Vec<usize>,
    /// The postings of the example texts, one row per example, when the classifier has them.
    lexical: Option<LexicalIndex>,
}

/// A stored label and the number of example rows it owns.
#[derive(Debug, Clone)]
struct Label<K> {
    key: K,
    examples: usize,
}

/// A label that has a ranked example.
struct Candidate {
    /// The position of the label in `labels`.
    owner: usize,
    /// Its best example.
    best: Ranked,
}

/// Scores an example vector against an embedded query.
///
/// This is the cosine similarity of the model. Adding `0.0` turns `-0.0` into `0.0`, so
/// `total_cmp` ties the two zeros.
fn example_score(query: &[f32], example: &[f32]) -> f32 {
    cosine_similarity(query, example) + 0.0
}

impl<K: Eq> SemanticClassifier<K> {
    /// Creates a classifier with no labels over `embedder` and the default
    /// [`ClassifierLimits`].
    #[must_use]
    pub const fn new(embedder: &Embedder) -> Self {
        Self::with_limits(embedder, ClassifierLimits::DEFAULT)
    }

    /// Creates a classifier with no labels over `embedder` and the given `limits`.
    #[must_use]
    pub const fn with_limits(embedder: &Embedder, limits: ClassifierLimits) -> Self {
        Self {
            embedder: *embedder,
            limits,
            labels: Vec::new(),
            rows: Index::new(embedder.dim()),
            ordinals: Vec::new(),
            lexical: None,
        }
    }

    /// Keeps BM25 postings of the example texts, so queries can rank lexically or by a hybrid.
    ///
    /// The postings see every text added with [`add_examples`](Self::add_examples), so call
    /// this before the first example. A classifier with postings cannot store a prototype,
    /// because a prototype has no text.
    ///
    /// # Errors
    ///
    /// Returns [`ClassifierError::LateLexicalIndex`] when the classifier already holds an
    /// example.
    pub fn with_lexical_index(mut self, config: LexicalConfig) -> Result<Self, ClassifierError> {
        if !self.rows.is_empty() {
            return Err(ClassifierError::LateLexicalIndex);
        }
        self.lexical = Some(LexicalIndex::new(config));
        Ok(self)
    }

    /// Returns the postings of the example texts, when the classifier keeps them.
    ///
    /// The index holds one row for each example, in the order the examples were added.
    #[must_use]
    pub const fn lexical_index(&self) -> Option<&LexicalIndex> {
        self.lexical.as_ref()
    }

    /// Adds example phrases for `label`, embedding each one once.
    ///
    /// A label that is already known keeps its position and gains the examples. An empty
    /// `examples` slice adds nothing, so it never creates a label.
    ///
    /// # Errors
    ///
    /// Returns [`ClassifierError::TooManyLabels`] when `label` is new and the classifier
    /// holds [`max_labels`](ClassifierLimits::max_labels) labels, and
    /// [`ClassifierError::TooManyExamples`] when the batch would take the total past
    /// [`max_examples`](ClassifierLimits::max_examples). It returns
    /// [`ClassifierError::OutOfMemory`] when a reservation fails. A refused batch leaves
    /// the labels, vectors, and postings unchanged.
    pub fn add_examples(&mut self, label: K, examples: &[&str]) -> Result<(), ClassifierError> {
        if examples.is_empty() {
            return Ok(());
        }
        let owner = self.reserve_examples(&label, examples.len())?;
        let dim = self.embedder.dim();
        let mut vectors: Vec<f32> = Vec::new();
        vectors
            .try_reserve_exact(dim.saturating_mul(examples.len()))
            .map_err(|_| ClassifierError::OutOfMemory)?;
        let mut scratch = Scratch::new();
        for example in examples {
            let start = vectors.len();
            vectors.resize(start + dim, 0.0);
            self.embedder
                .try_embed_with(example, &mut scratch, &mut vectors[start..])
                .map_err(|_| ClassifierError::OutOfMemory)?;
        }
        if let Some(postings) = &mut self.lexical {
            postings
                .try_insert_batch(examples)
                .map_err(|_| ClassifierError::OutOfMemory)?;
        }
        let rows = (0..examples.len()).map(|index| {
            let start = index * dim;
            &vectors[start..start + dim]
        });
        self.commit_examples(label, owner, rows);
        Ok(())
    }

    /// Adds a vector computed elsewhere as one example of `label`.
    ///
    /// Pass the [`fingerprint`](esp_agent_model::Model::fingerprint) of the model that
    /// embedded the vector, which you stored next to it. The classifier refuses a differing
    /// fingerprint even when the vector has the expected length. The fingerprint covers the
    /// model, not the [`EmbedderConfig`](esp_agent_model::EmbedderConfig), which must match that
    /// of the classifier too. The classifier also checks the length and finiteness of the
    /// components. A refused vector leaves the classifier unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`ClassifierError::PrototypeWithoutText`] when the classifier has a
    /// [lexical index](Self::with_lexical_index), because the postings need the text of every
    /// example. Otherwise it returns [`ClassifierError::ModelMismatch`] when `fingerprint` is
    /// not the fingerprint of the classifier's model, [`ClassifierError::DimensionMismatch`]
    /// when `vector` does not have [`dim`](Embedder::dim) floats, and
    /// [`ClassifierError::NonFiniteVector`] when it holds a `NaN` or an infinity. It returns
    /// the limit and reservation errors of [`add_examples`](Self::add_examples).
    pub fn add_prototype(
        &mut self,
        label: K,
        fingerprint: u64,
        vector: &[f32],
    ) -> Result<(), ClassifierError> {
        if self.lexical.is_some() {
            return Err(ClassifierError::PrototypeWithoutText);
        }
        if fingerprint != self.embedder.model().fingerprint() {
            return Err(ClassifierError::ModelMismatch);
        }
        if vector.len() != self.embedder.dim() {
            return Err(ClassifierError::DimensionMismatch);
        }
        if vector.iter().any(|x| !x.is_finite()) {
            return Err(ClassifierError::NonFiniteVector);
        }
        let owner = self.reserve_examples(&label, 1)?;
        self.commit_examples(label, owner, core::iter::once(vector));
        Ok(())
    }

    /// Returns the cosine similarity of two texts embedded by the classifier's [`Embedder`].
    ///
    /// The result is `0.0` when either text has no known words. The classifier's labels play
    /// no part, so any classifier over the embedder compares texts the same way.
    #[must_use]
    pub fn similarity(&self, a: &str, b: &str) -> f32 {
        self.embedder.similarity(a, b)
    }

    /// Checks limits, reserves storage, and returns the position of the existing or new label.
    fn reserve_examples(&mut self, label: &K, added: usize) -> Result<usize, ClassifierError> {
        let owner = self
            .labels
            .iter()
            .position(|known| &known.key == label)
            .unwrap_or(self.labels.len());
        let is_new = owner == self.labels.len();
        if is_new && self.labels.len() >= self.limits.max_labels {
            return Err(ClassifierError::TooManyLabels);
        }
        if self.rows.len().saturating_add(added) > self.limits.max_examples {
            return Err(ClassifierError::TooManyExamples);
        }
        self.labels
            .try_reserve(usize::from(is_new))
            .map_err(|_| ClassifierError::OutOfMemory)?;
        self.rows
            .try_reserve(added)
            .map_err(|_| ClassifierError::OutOfMemory)?;
        self.ordinals
            .try_reserve(added)
            .map_err(|_| ClassifierError::OutOfMemory)?;
        Ok(owner)
    }

    /// Appends reserved rows and advances the owning label's example count.
    fn commit_examples<'v>(
        &mut self,
        label: K,
        owner: usize,
        vectors: impl ExactSizeIterator<Item = &'v [f32]>,
    ) {
        let added = vectors.len();
        let first = if let Some(known) = self.labels.get_mut(owner) {
            let first = known.examples;
            known.examples += added;
            first
        } else {
            self.labels.push(Label {
                key: label,
                examples: added,
            });
            0
        };
        for (index, vector) in vectors.enumerate() {
            self.rows.insert(vector, owner);
            self.ordinals.push(first + index);
        }
    }

    /// Checks the configuration of `ranking` before anything is embedded or scored.
    fn check_ranking(&self, ranking: Ranking) -> Result<(), SearchError> {
        ranking.validate()?;
        if ranking.strategy().is_none() {
            return Err(SearchError::UnsupportedRanking);
        }
        if ranking.needs_lexical_index() && self.lexical.is_none() {
            return Err(SearchError::MissingLexicalIndex);
        }
        Ok(())
    }

    /// Returns up to `top_k` labels ranked by how close their best example is to `query`.
    ///
    /// The query ranks every example the filter accepts, and each label keeps its best one.
    /// With the default semantic ranking the query is embedded through the classifier's
    /// [`Embedder`] and compared by cosine similarity. A lexical ranking skips the embedding
    /// and scores the example texts by BM25, and a hybrid ranking fuses both. The hint is
    /// evaluated once per ranked label after its best example is chosen. Preferred labels rank
    /// first. Within each group results come back by
    /// descending score, and labels with equal scores keep the order in which they were first
    /// added. There are fewer than `top_k` results when there are fewer eligible labels, and
    /// none when `top_k` is zero or no label has examples. A semantic query with no known
    /// words scores every label `0.0`, so insertion order breaks ties within each hint group.
    /// Lexical ranking returns only labels with a positive BM25 score, so a query with no
    /// matching terms returns none. Hybrid ranking admits an example with a positive score
    /// in either branch. Its final score can be zero when only a zero-weight branch admits it.
    ///
    /// This is the raw ranking: it applies no threshold. Use [`decide`](Self::decide) to
    /// apply a [`MatchPolicy`].
    ///
    /// # Errors
    ///
    /// Returns a [`SearchError`] when the ranking cannot run: a weight that is not a finite
    /// number between 0 and 1, word overlap, or a lexical or hybrid ranking on a classifier
    /// without a [lexical index](Self::with_lexical_index). The check runs before the limit
    /// and the labels are looked at, so a configuration error is never an empty result.
    pub fn classify<F, H>(
        &self,
        query: Query<'_, K, F, H>,
        top_k: usize,
    ) -> Result<Vec<RankedLabel<K>>, SearchError>
    where
        K: Clone,
        F: Predicate<K>,
        H: Predicate<K>,
    {
        self.check_ranking(query.ranking())?;
        if top_k == 0 || self.labels.is_empty() {
            return Ok(Vec::new());
        }
        let embedding = (!query
            .ranking()
            .strategy()
            .is_some_and(|s| s == esp_agent_ranking::SearchStrategy::Lexical))
        .then(|| self.embedder.embed(query.text()));
        let mut candidates = self.candidates(&query, embedding.as_deref(), true)?;
        candidates.sort_unstable_by(|a, b| {
            b.best
                .hinted
                .cmp(&a.best.hinted)
                .then_with(|| b.best.score.total_cmp(&a.best.score))
                .then_with(|| a.owner.cmp(&b.owner))
        });
        candidates.truncate(top_k);
        Ok(candidates
            .into_iter()
            .map(|candidate| self.ranked_label(&candidate))
            .collect())
    }

    /// Decides whether `query` matches one label, is ambiguous, or is unknown under `policy`.
    ///
    /// It ranks like [`classify`](Self::classify) with every eligible label, then applies
    /// `policy`. Only a semantic ranking is calibrated by a [`MatchPolicy`], so any other
    /// ranking is refused. The filter excludes labels, and the hint is ignored: a hint never
    /// decides a match, an ambiguity, or the evidence. The steps run in this order, and the
    /// first that applies decides:
    ///
    /// 1. The policy is validated, so a bad configuration is never hidden by the query, and
    ///    the ranking must be [`Ranking::semantic`].
    /// 2. A query with no tokens is [`UnknownReason::EmptyInput`]. One with no known token
    ///    is [`UnknownReason::NoKnownTokens`] whatever the policy. A share of known tokens
    ///    below [`min_known_token_ratio`](MatchPolicy::min_known_token_ratio) is
    ///    [`UnknownReason::TooFewKnownTokens`]. The ratio counts word pieces within the
    ///    model's maximum length, so it mainly rejects empty text, unknown scripts, and
    ///    over-long words.
    /// 3. A classifier with no label the filter accepts is [`UnknownReason::NoCandidates`].
    /// 4. Labels are ranked by score, best first, with ties in first-insertion order. When no
    ///    label scores at least [`min_similarity`](MatchPolicy::min_similarity), or the query
    ///    embeds to the zero vector, the query is [`UnknownReason::BelowMinSimilarity`].
    /// 5. With one viable label, that label is matched.
    /// 6. With several, a gap between the best two smaller than
    ///    [`min_margin`](MatchPolicy::min_margin), or equal scores, is
    ///    [`Ambiguous`](MatchDecision::Ambiguous). It holds the best label and every viable
    ///    label within the margin of it, in rank order, so at most as many results as
    ///    there are labels. Otherwise the best label is matched.
    ///
    /// Every decision carries its [`Evidence`].
    ///
    /// # Errors
    ///
    /// Returns a [`PolicyError`] when a threshold of `policy` is not finite or lies outside
    /// `0.0..=1.0`, and [`PolicyError::IncompatibleRanking`] when the ranking of `query` is
    /// not [`Ranking::semantic`].
    pub fn decide<F, H>(
        &self,
        query: Query<'_, K, F, H>,
        policy: &MatchPolicy,
    ) -> Result<MatchDecision<K>, PolicyError>
    where
        K: Clone,
        F: Predicate<K>,
        H: Predicate<K>,
    {
        policy.validate()?;
        if query.ranking() != Ranking::semantic() {
            return Err(PolicyError::IncompatibleRanking);
        }
        let tokenizer = self.embedder.tokenizer();
        let mut ids = tokenizer.encode_with_unk(query.text());
        let mut evidence = Evidence {
            best_score: None,
            runner_up_margin: None,
            known_token_ratio: 0.0,
        };
        if ids.is_empty() {
            return Ok(MatchDecision::Unknown(UnknownReason::EmptyInput, evidence));
        }
        let token_count = ids.len();
        ids.retain(|&id| id != tokenizer.unk_id());
        evidence.known_token_ratio = ids.len() as f32 / token_count as f32;
        if ids.is_empty() {
            return Ok(MatchDecision::Unknown(
                UnknownReason::NoKnownTokens,
                evidence,
            ));
        }
        if evidence.known_token_ratio < policy.known_token_ratio() {
            return Ok(MatchDecision::Unknown(
                UnknownReason::TooFewKnownTokens,
                evidence,
            ));
        }
        if self.labels.is_empty() {
            return Ok(MatchDecision::Unknown(
                UnknownReason::NoCandidates,
                evidence,
            ));
        }
        let mut embedding = vec![0.0; self.embedder.dim()];
        self.embedder.pool(&ids, &mut embedding);
        drop(ids);
        let Ok(mut candidates) = self.candidates(&query, Some(&embedding), false) else {
            // A semantic ranking has no configuration to refuse.
            return Err(PolicyError::IncompatibleRanking);
        };
        if candidates.is_empty() {
            return Ok(MatchDecision::Unknown(
                UnknownReason::NoCandidates,
                evidence,
            ));
        }
        // The hint is ignored on purpose: it orders results and never decides.
        candidates.sort_unstable_by(|a, b| {
            b.best
                .score
                .total_cmp(&a.best.score)
                .then_with(|| a.owner.cmp(&b.owner))
        });
        let best = candidates[0].best.score;
        evidence.best_score = Some(best);
        evidence.runner_up_margin = candidates
            .get(1)
            .map(|runner_up| best - runner_up.best.score);
        // Every score of a zero vector is 0.0, which a minimum of 0.0 would accept.
        if embedding.iter().all(|&x| x == 0.0) || best < policy.similarity() {
            return Ok(MatchDecision::Unknown(
                UnknownReason::BelowMinSimilarity,
                evidence,
            ));
        }
        let contenders = candidates.partition_point(|candidate| {
            let score = candidate.best.score;
            score >= policy.similarity() && (score == best || best - score < policy.margin())
        });
        if contenders == 1 {
            Ok(MatchDecision::Matched(
                self.ranked_label(&candidates[0]),
                evidence,
            ))
        } else {
            let results = candidates[..contenders]
                .iter()
                .map(|candidate| self.ranked_label(candidate))
                .collect();
            Ok(MatchDecision::Ambiguous(results, evidence))
        }
    }

    /// Ranks every example the filter accepts and keeps the best one of each label.
    ///
    /// `embedding` is the embedded query, or `None` for a lexical ranking. The shared ranking
    /// selects each label's best example by score and row order before any label preference.
    fn candidates<F, H>(
        &self,
        query: &Query<'_, K, F, H>,
        embedding: Option<&[f32]>,
        use_hint: bool,
    ) -> Result<Vec<Candidate>, SearchError>
    where
        F: Predicate<K>,
        H: Predicate<K>,
    {
        let owner = |row: usize| self.rows.get(row).map(|(_, owner)| *owner);
        let mut eligible: Vec<bool> = self
            .labels
            .iter()
            .map(|label| query.accepts(&label.key))
            .collect();
        // Preserve the label reduction from negative infinity when a cosine is NaN.
        let score = |query, vector| f32::NEG_INFINITY.max(example_score(query, vector));
        let semantic = query.ranking() == Ranking::semantic();
        let ranked = if semantic {
            let embedding = embedding.expect("semantic ranking needs an embedded query");
            let scores = self
                .rows
                .iter()
                .map(|(vector, &owner)| (owner, eligible[owner].then(|| score(embedding, vector))));
            rank_semantic_groups(eligible.len(), scores)
        } else {
            let mut ranked = Vec::new();
            rank_rows(
                self.rows.len(),
                self.lexical
                    .as_ref()
                    .map(|postings| (postings, query.text())),
                query.ranking(),
                |row| {
                    let (vector, _) = self.rows.get(row)?;
                    embedding.map(|query| score(query, vector))
                },
                |row| owner(row).is_some_and(|owner| eligible[owner]),
                |_| false,
                Ties::Ordinal,
                &mut LexicalScratch::new(),
                &mut ranked,
            )?;
            ranked
        };
        // The first row of an eligible label is its best. Mark each label after seeing it.
        let mut candidates = Vec::with_capacity(if semantic { ranked.len() } else { 0 });
        for mut best in ranked {
            let Some(owner) = owner(best.row) else {
                continue;
            };
            if core::mem::replace(&mut eligible[owner], false) {
                best.hinted = use_hint && query.prefers(&self.labels[owner].key);
                candidates.push(Candidate { owner, best });
            }
        }
        Ok(candidates)
    }

    /// Builds the result of a candidate, cloning its label.
    fn ranked_label(&self, candidate: &Candidate) -> RankedLabel<K>
    where
        K: Clone,
    {
        RankedLabel {
            label: self.labels[candidate.owner].key.clone(),
            score: candidate.best.score,
            example_index: self.ordinals[candidate.best.row],
            semantic: candidate.best.semantic,
            lexical: candidate.best.lexical,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::example_score;

    #[test]
    fn example_scores_use_the_model_cosine() {
        // The model's cosine treats a tiny norm as a zero vector, so a vector of 1e-7 is not
        // close to itself. A search engine's normalized cosine would score it about 1.0.
        let score = example_score(&[1e-7, 0.0], &[1e-7, 0.0]);
        assert!((score - 0.01).abs() < 1e-3, "{score}");
    }
}
