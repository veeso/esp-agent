//! The classifier firmware uses to rank labels by meaning.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use esp_agent_model::{Embedder, Scratch, cosine_similarity};

/// The reason a classifier refused an addition.
///
/// A refused addition leaves the classifier unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClassifierError {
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
    /// Compute the vector with the same model and [`EmbedderConfig`](esp_agent_model::EmbedderConfig)
    /// as the classifier. The classifier checks the length and finiteness of the components.
    /// A refused vector leaves the classifier unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`ClassifierError::DimensionMismatch`] when `vector` does not have
    /// [`dim`](Embedder::dim) floats, and [`ClassifierError::NonFiniteVector`] when it holds
    /// a `NaN` or an infinity. It returns the limit errors of
    /// [`add_examples`](Self::add_examples) for a vector that would not fit.
    pub fn add_prototype(&mut self, label: K, vector: &[f32]) -> Result<(), ClassifierError> {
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
    #[must_use]
    pub fn classify(&self, query: &str, top_k: usize) -> Vec<ClassifiedResult<K>>
    where
        K: Clone,
    {
        if top_k == 0 || self.labels.is_empty() {
            return Vec::new();
        }
        let query = self.embedder.embed(query);
        // Every stored label owns an example, so each score is replaced by a similarity.
        let mut scores = vec![f32::NEG_INFINITY; self.labels.len()];
        for (vector, &owner) in self
            .vectors
            .chunks_exact(self.embedder.dim())
            .zip(&self.owners)
        {
            scores[owner] = scores[owner].max(cosine_similarity(&query, vector));
        }
        // Adding 0.0 turns -0.0 into 0.0, so `total_cmp` ties the two zeros.
        for score in &mut scores {
            *score += 0.0;
        }
        let mut order: Vec<usize> = (0..self.labels.len()).collect();
        // The sort is stable, so equal scores keep the first-insertion order.
        order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
        order.truncate(top_k);
        order
            .into_iter()
            .map(|position| ClassifiedResult {
                label: self.labels[position].clone(),
                score: scores[position],
            })
            .collect()
    }
}
