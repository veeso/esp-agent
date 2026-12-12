//! Search over stored texts: an [`Embedder`] paired with an [`Index`].

use alloc::boxed::Box;
use alloc::vec::Vec;

use esp_agent_model::{Embedder, Scratch};

use crate::index::Index;
use crate::query::SearchQuery;

/// A stored text and its associated payload, returned by [`Agent::search`](crate::Agent::search).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextHit<'a, T> {
    /// Cosine similarity between the query and the stored text.
    pub score: f32,
    /// Insertion position of the entry, starting at zero.
    pub index: usize,
    /// The original text supplied on insertion.
    pub text: &'a str,
    /// The payload stored with the text.
    pub payload: &'a T,
}

/// Stores texts with a payload each and returns the ones closest in meaning to a query.
///
/// A retriever embeds every text it is given with its [`Embedder`], keeps the vector in
/// an [`Index`], and embeds each query the same way. A plain search ranks hits by descending cosine similarity, breaking
/// ties by insertion order. A query with no known words scores each eligible entry
/// `0.0`. A filter excludes entries before scoring. A hint puts preferred entries
/// first and preserves the same ranking within each group.
///
/// The embedder is read-only: changing its configuration after inserting texts would mix
/// vectors built with different settings.
#[derive(Debug, Clone)]
pub(crate) struct Retriever<T> {
    embedder: Embedder,
    index: Index<T>,
    texts: Vec<Box<str>>,
}

impl<T> Retriever<T> {
    /// Creates an empty retriever that embeds with `embedder`.
    #[must_use]
    pub(crate) const fn new(embedder: Embedder) -> Self {
        let index = Index::new(embedder.dim());
        Self {
            embedder,
            index,
            texts: Vec::new(),
        }
    }

    /// Creates an empty retriever that can hold `capacity` texts without reallocating.
    #[must_use]
    pub(crate) fn with_capacity(embedder: Embedder, capacity: usize) -> Self {
        let index = Index::with_capacity(embedder.dim(), capacity);
        Self {
            embedder,
            index,
            texts: Vec::with_capacity(capacity),
        }
    }

    /// Returns the embedder that turns texts and queries into vectors.
    #[must_use]
    pub(crate) const fn embedder(&self) -> &Embedder {
        &self.embedder
    }

    /// Returns the index that holds the vectors of the stored texts.
    #[must_use]
    pub(crate) const fn index(&self) -> &Index<T> {
        &self.index
    }

    /// Returns the original text at an insertion index, or `None` if it is out of bounds.
    #[must_use]
    pub(crate) fn text(&self, index: usize) -> Option<&str> {
        self.texts.get(index).map(AsRef::as_ref)
    }

    /// Returns the number of stored texts.
    #[must_use]
    pub(crate) const fn len(&self) -> usize {
        self.index.len()
    }

    /// Returns `true` when no text is stored.
    #[must_use]
    pub(crate) const fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Embeds `text` and stores it with its `payload`.
    pub(crate) fn insert(&mut self, text: &str, payload: T) {
        let vector = self.embedder.embed(text);
        self.index.insert(&vector, payload);
        self.texts.push(text.into());
    }

    /// Returns the stored texts that answer `query`, best first.
    ///
    /// The filter of the query keeps entries out of the result before the best ones are
    /// chosen, and its hint ranks the entries it accepts first. Fewer than `top_k` hits
    /// come back when fewer entries qualify, and none when `top_k` is zero. With
    /// `context_hits` set, the call fills that vector and returns an empty one; with a warm
    /// `scratch` and room for `top_k` hits, it is allocation-free. Pass a hit's
    /// [`index`](crate::Hit::index) to [`text`](Self::text) to borrow the original text.
    pub(crate) fn search<'k, F, H>(
        &'k self,
        query: SearchQuery<'_, 'k, T, F, H>,
    ) -> Vec<TextHit<'k, T>>
    where
        F: Fn(&T) -> bool,
        H: Fn(&T) -> bool,
    {
        let SearchQuery {
            text,
            top_k,
            filter,
            hint,
            context_hits,
            scratch,
        } = query;
        let mut owned_scratch = Scratch::new();
        let scratch = scratch.unwrap_or(&mut owned_scratch);
        let mut owned_hits = Vec::new();
        let buffered = context_hits.is_some();
        let hits = context_hits.unwrap_or(&mut owned_hits);

        if top_k == 0 || self.is_empty() {
            hits.clear();
        } else {
            let vector = self.embedder.embed_scratch(text, scratch);
            self.index.search_filtered_into(
                vector,
                top_k,
                |payload| filter.as_ref().is_none_or(|accepts| accepts(payload)),
                |payload| hint.as_ref().is_some_and(|prefers| prefers(payload)),
                hits,
            );
        }
        if buffered {
            return Vec::new();
        }
        owned_hits
            .into_iter()
            .map(|hit| TextHit {
                score: hit.score,
                index: hit.index,
                text: &self.texts[hit.index],
                payload: hit.payload,
            })
            .collect()
    }
}

impl<T, S> Extend<(S, T)> for Retriever<T>
where
    S: AsRef<str>,
{
    /// Embeds and stores every `(text, payload)` pair.
    fn extend<I: IntoIterator<Item = (S, T)>>(&mut self, iter: I) {
        for (text, payload) in iter {
            self.insert(text.as_ref(), payload);
        }
    }
}
