//! The classifier firmware uses to rank labels by meaning.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use esp_agent_model::{Embedder, Scratch, cosine_similarity};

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
        }
    }
}

impl core::error::Error for ClassifierError {}

/// How much a [`SemanticClassifier`] may hold.
///
/// The defaults allow 16 labels and 64 examples in total. On a 32-bit chip, the payload
/// per example is `dim * 4 + 4` bytes for its vector and label index. With potion-2M,
/// this is 260 bytes per example or 16,640 bytes for 64. Budget separately for labels,
/// spare vector capacity, and allocator overhead.
///
/// A nonempty classification with at least one requested result needs the query embedding
/// and tokenizer workspace, plus one `f32` score and one `usize` index per stored label,
/// even for a single hit. Stable sorting can require temporary storage. The returned
/// vector holds up to `min(top_k, label_count)` results with cloned labels.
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
/// The score is a cosine similarity, so it is at most `1.0`. It says how close the query is
/// to the label's examples, not whether acting on the label is safe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClassifiedResult<K> {
    /// The label whose examples are closest in meaning to the query.
    pub label: K,
    /// The cosine similarity between the query and the best example of the label.
    pub score: f32,
}

/// A classifier that ranks firmware-defined labels by the meaning of a query.
///
/// Each label has one or more example phrases. [`add_examples`](Self::add_examples) embeds
/// them once and keeps only their vectors, so [`classify`](Self::classify) embeds just the
/// query and compares it with the stored vectors by cosine similarity.
///
/// A label scores as its best example, so adding examples never lowers a label's score, and
/// each label appears once in the results. Classification is prototype-based: it has no
/// trained head, so it does not guarantee zero-shot generalization, and a score is a
/// similarity rather than a safety decision.
///
/// The classifier borrows its [`Embedder`], so it stays valid for as long as the embedder
/// does. Its [`ClassifierLimits`] bound the labels and examples it stores, and the results of
/// [`classify`](Self::classify) by the labels.
#[derive(Debug, Clone)]
pub struct SemanticClassifier<'a, K> {
    embedder: &'a Embedder,
    limits: ClassifierLimits,
    /// The labels in the order they were first added.
    labels: Vec<K>,
    /// The example vectors, `dim` floats each, back to back.
    vectors: Vec<f32>,
    /// The position in `labels` of the owner of each example vector.
    owners: Vec<usize>,
}

impl<'a, K: Eq> SemanticClassifier<'a, K> {
    /// Creates a classifier with no labels over `embedder` and the default
    /// [`ClassifierLimits`].
    #[must_use]
    pub const fn new(embedder: &'a Embedder) -> Self {
        Self::with_limits(embedder, ClassifierLimits::DEFAULT)
    }

    /// Creates a classifier with no labels over `embedder` and the given `limits`.
    #[must_use]
    pub const fn with_limits(embedder: &'a Embedder, limits: ClassifierLimits) -> Self {
        Self {
            embedder,
            limits,
            labels: Vec::new(),
            vectors: Vec::new(),
            owners: Vec::new(),
        }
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
    /// [`max_examples`](ClassifierLimits::max_examples). The batch is refused whole: none of
    /// its examples are stored, not even those that would have fit.
    pub fn add_examples(&mut self, label: K, examples: &[&str]) -> Result<(), ClassifierError> {
        if examples.is_empty() {
            return Ok(());
        }
        self.check_room(&label, examples.len())?;
        let owner = self.owner_of(label);
        let dim = self.embedder.dim();
        let mut scratch = Scratch::new();
        for example in examples {
            let start = self.vectors.len();
            self.vectors.resize(start + dim, 0.0);
            self.embedder
                .embed_with(example, &mut scratch, &mut self.vectors[start..]);
            self.owners.push(owner);
        }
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
    /// Returns [`ClassifierError::ModelMismatch`] when `fingerprint` is not the fingerprint
    /// of the classifier's model, [`ClassifierError::DimensionMismatch`] when `vector` does
    /// not have [`dim`](Embedder::dim) floats, and [`ClassifierError::NonFiniteVector`] when
    /// it holds a `NaN` or an infinity. It returns the limit errors of
    /// [`add_examples`](Self::add_examples) for a vector that would not fit.
    pub fn add_prototype(
        &mut self,
        label: K,
        fingerprint: u64,
        vector: &[f32],
    ) -> Result<(), ClassifierError> {
        if fingerprint != self.embedder.model().fingerprint() {
            return Err(ClassifierError::ModelMismatch);
        }
        if vector.len() != self.embedder.dim() {
            return Err(ClassifierError::DimensionMismatch);
        }
        if vector.iter().any(|x| !x.is_finite()) {
            return Err(ClassifierError::NonFiniteVector);
        }
        self.check_room(&label, 1)?;
        let owner = self.owner_of(label);
        self.vectors.extend_from_slice(vector);
        self.owners.push(owner);
        Ok(())
    }

    /// Returns the cosine similarity of two texts embedded by the classifier's [`Embedder`].
    ///
    /// The result is `0.0` when either text has no known words. The classifier's labels play
    /// no part, so any classifier over the embedder compares texts the same way.
    #[must_use]
    pub fn similarity(&self, a: &str, b: &str) -> f32 {
        cosine_similarity(&self.embedder.embed(a), &self.embedder.embed(b))
    }

    /// Checks that `added` examples of `label` fit in the limits, reporting the label limit
    /// before the example limit.
    fn check_room(&self, label: &K, added: usize) -> Result<(), ClassifierError> {
        if self.labels.len() >= self.limits.max_labels && !self.labels.contains(label) {
            return Err(ClassifierError::TooManyLabels);
        }
        if self.owners.len().saturating_add(added) > self.limits.max_examples {
            return Err(ClassifierError::TooManyExamples);
        }
        Ok(())
    }

    /// Returns the position of `label`, adding it after the known labels when it is new.
    fn owner_of(&mut self, label: K) -> usize {
        match self.labels.iter().position(|known| *known == label) {
            Some(owner) => owner,
            None => {
                self.labels.push(label);
                self.labels.len() - 1
            }
        }
    }

    /// Returns up to `top_k` labels ranked by how close their best example is to `query`.
    ///
    /// The query is embedded through the classifier's [`Embedder`]. Results come back by
    /// descending score, and labels with equal scores keep the order in which they were
    /// first added. There are fewer than `top_k` results when there are fewer labels, and
    /// none when `top_k` is zero or no label has examples. A query with no known words
    /// scores every label `0.0`, so the labels come back in the order they were added.
    ///
    /// This is the raw ranking: it applies no threshold. Use [`decide`](Self::decide) to
    /// apply a [`MatchPolicy`].
    #[must_use]
    pub fn classify(&self, query: &str, top_k: usize) -> Vec<ClassifiedResult<K>>
    where
        K: Clone,
    {
        if top_k == 0 || self.labels.is_empty() {
            return Vec::new();
        }
        let (scores, mut order) = self.ranking(&self.embedder.embed(query));
        order.truncate(top_k);
        order
            .into_iter()
            .map(|position| ClassifiedResult {
                label: self.labels[position].clone(),
                score: scores[position],
            })
            .collect()
    }

    /// Decides whether `query` matches one label, is ambiguous, or is unknown under `policy`.
    ///
    /// It ranks like [`classify`](Self::classify) with every label, then applies `policy`.
    /// The steps run in this order, and the first that applies decides:
    ///
    /// 1. The policy is validated, so a bad configuration is never hidden by the query.
    /// 2. A query with no tokens is [`UnknownReason::EmptyInput`]. One with no known token
    ///    is [`UnknownReason::NoKnownTokens`] whatever the policy. A share of known tokens
    ///    below [`min_known_token_ratio`](MatchPolicy::min_known_token_ratio) is
    ///    [`UnknownReason::TooFewKnownTokens`]. The ratio counts word pieces within the
    ///    model's maximum length, so it mainly rejects empty text, unknown scripts, and
    ///    over-long words.
    /// 3. A classifier with no labels is [`UnknownReason::NoCandidates`].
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
    /// `0.0..=1.0`.
    pub fn decide(&self, query: &str, policy: &MatchPolicy) -> Result<MatchDecision<K>, PolicyError>
    where
        K: Clone,
    {
        policy.validate()?;
        let tokenizer = self.embedder.tokenizer();
        let mut ids = tokenizer.encode_with_unk(query);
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
        let (scores, order) = self.ranking(&embedding);
        let best = scores[order[0]];
        evidence.best_score = Some(best);
        evidence.runner_up_margin = order.get(1).map(|&runner_up| best - scores[runner_up]);
        // Every score of a zero vector is 0.0, which a minimum of 0.0 would accept.
        if embedding.iter().all(|&x| x == 0.0) || best < policy.similarity() {
            return Ok(MatchDecision::Unknown(
                UnknownReason::BelowMinSimilarity,
                evidence,
            ));
        }
        let contenders = order.partition_point(|&position| {
            let score = scores[position];
            score >= policy.similarity() && (score == best || best - score < policy.margin())
        });
        let result = |&position: &usize| ClassifiedResult {
            label: self.labels[position].clone(),
            score: scores[position],
        };
        if contenders == 1 {
            Ok(MatchDecision::Matched(result(&order[0]), evidence))
        } else {
            let results = order[..contenders].iter().map(result).collect();
            Ok(MatchDecision::Ambiguous(results, evidence))
        }
    }

    /// Scores every label against an embedded `query` and returns the scores, indexed by
    /// label position, with the label positions best first.
    ///
    /// The stable sort may allocate a temporary buffer for larger label sets. Callers
    /// clone only the labels they return.
    fn ranking(&self, query: &[f32]) -> (Vec<f32>, Vec<usize>) {
        // Every stored label owns an example, so each score is replaced by a similarity.
        let mut scores = vec![f32::NEG_INFINITY; self.labels.len()];
        for (vector, &owner) in self
            .vectors
            .chunks_exact(self.embedder.dim())
            .zip(&self.owners)
        {
            scores[owner] = scores[owner].max(cosine_similarity(query, vector));
        }
        // Adding 0.0 turns -0.0 into 0.0, so `total_cmp` ties the two zeros.
        for score in &mut scores {
            *score += 0.0;
        }
        let mut order: Vec<usize> = (0..self.labels.len()).collect();
        // The sort is stable, so equal scores keep the first-insertion order.
        order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
        (scores, order)
    }
}
