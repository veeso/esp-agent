//! A corpus of texts that answers queries by meaning, exact terms, or both.

use alloc::boxed::Box;
use alloc::vec::Vec;

use esp_agent_model::{Embedder, Scratch};
use esp_agent_ranking::_private::search_into;
use esp_agent_ranking::{
    Component, Hit, Index, LexicalConfig, LexicalIndex, LexicalScratch, Predicate, Query,
    SearchError, SearchStrategy,
};

/// A stored text and its associated payload, returned by [`Corpus::search`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextHit<'a, T> {
    /// Cosine similarity between the query and the stored text.
    ///
    /// A hybrid search reports the fused score and a lexical search the BM25 score.
    pub score: f32,
    /// Insertion position of the entry, starting at zero.
    pub index: usize,
    /// The original text supplied on insertion.
    pub text: &'a str,
    /// The payload stored with the text.
    pub payload: &'a T,
    /// The semantic branch of a hybrid search, when the entry was among its candidates.
    ///
    /// `None` for semantic and lexical queries.
    pub semantic: Option<Component>,
    /// The lexical branch of a lexical or hybrid search, when the entry was among its
    /// candidates.
    ///
    /// `None` for semantic queries.
    pub lexical: Option<Component>,
}

/// Stores texts with a payload each and searches them with a [`Query`].
///
/// A corpus holds arbitrary texts: examples, logs, manuals, or any passages firmware wants
/// to look up. It embeds every text it is given with its [`Embedder`], keeps the vector in
/// an [`Index`] next to the original text, and embeds each query with the same embedder, so
/// firmware supplies the model once. The embedder is read-only: changing its configuration
/// after inserting texts would mix vectors built with different settings.
///
/// A plain search ranks hits by descending cosine similarity and breaks ties by insertion
/// order. A query with no known words scores each eligible entry `0.0`. The filter of the
/// query excludes entries before scoring, and its hint puts preferred entries first.
///
/// A corpus can also keep a [`LexicalIndex`], enabled with
/// [`with_lexical_index`](Self::with_lexical_index), so queries can match exact terms such as
/// error codes. The index is optional because it costs heap: it grows with the corpus and
/// [`LexicalIndex::heap_size`] reports how much it holds.
#[derive(Debug, Clone)]
pub struct Corpus<T> {
    embedder: Embedder,
    index: Index<T>,
    texts: Vec<Box<str>>,
    lexical: Option<LexicalIndex>,
}

impl<T> Corpus<T> {
    /// Creates an empty corpus that embeds with `embedder`.
    #[must_use]
    pub const fn new(embedder: Embedder) -> Self {
        let index = Index::new(embedder.dim());
        Self {
            embedder,
            index,
            texts: Vec::new(),
            lexical: None,
        }
    }

    /// Creates an empty corpus that can hold `capacity` texts without reallocating.
    #[must_use]
    pub fn with_capacity(embedder: Embedder, capacity: usize) -> Self {
        let index = Index::with_capacity(embedder.dim(), capacity);
        Self {
            embedder,
            index,
            texts: Vec::with_capacity(capacity),
            lexical: None,
        }
    }

    /// Keeps a lexical index next to the vectors, so lexical and hybrid searches work.
    ///
    /// The index covers the texts already stored, in insertion order, and every text
    /// inserted later.
    #[must_use]
    pub fn with_lexical_index(mut self, config: LexicalConfig) -> Self {
        let mut lexical = LexicalIndex::new(config);
        for text in &self.texts {
            lexical.insert(text);
        }
        self.lexical = Some(lexical);
        self
    }

    /// Returns the lexical index, or `None` when the corpus was built without one.
    #[must_use]
    pub const fn lexical_index(&self) -> Option<&LexicalIndex> {
        self.lexical.as_ref()
    }

    /// Returns the embedder that turns texts and queries into vectors.
    #[must_use]
    pub const fn embedder(&self) -> &Embedder {
        &self.embedder
    }

    /// Returns the index that holds the vectors of the stored texts.
    #[must_use]
    pub const fn index(&self) -> &Index<T> {
        &self.index
    }

    /// Returns the original text at an insertion position, or `None` if it is out of bounds.
    #[must_use]
    pub fn text(&self, index: usize) -> Option<&str> {
        self.texts.get(index).map(AsRef::as_ref)
    }

    /// Returns the number of stored texts.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.index.len()
    }

    /// Returns `true` when no text is stored.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Embeds `text` and stores it with its `payload`.
    pub fn insert(&mut self, text: &str, payload: T) {
        let vector = self.embedder.embed(text);
        self.index.insert(&vector, payload);
        self.texts.push(text.into());
        if let Some(lexical) = &mut self.lexical {
            lexical.insert(text);
        }
    }

    /// Returns the `top_k` stored texts that answer `query`, best first.
    ///
    /// The ranking of the query is validated first, so a configuration error is returned
    /// even for an empty corpus, an empty query, and a `top_k` of zero. Semantic and hybrid
    /// rankings embed the query with the embedder of the corpus. A lexical ranking skips
    /// the embedding.
    ///
    /// The filter keeps entries out of the result before the best ones are chosen, and the
    /// hint ranks the entries it accepts first without widening the filter. Fewer than
    /// `top_k` hits come back when fewer entries qualify, and none when `top_k` is zero.
    /// Hits borrow the corpus, never the query. Pass a hit's [`index`](TextHit::index) to
    /// [`text`](Self::text), or read [`TextHit::text`], for the original text.
    ///
    /// Use [`search_into`](Self::search_into) to search without allocating.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::InvalidWeight`] when a weighted fusion has a weight that is not
    /// a finite number between 0 and 1, [`SearchError::UnsupportedRanking`] for
    /// [`Ranking::word_overlap`](esp_agent_ranking::Ranking::word_overlap), and
    /// [`SearchError::MissingLexicalIndex`] when the ranking needs a lexical index that the
    /// corpus lacks. A semantic search cannot fail.
    pub fn search<F, H>(
        &self,
        query: Query<'_, T, F, H>,
        top_k: usize,
    ) -> Result<Vec<TextHit<'_, T>>, SearchError>
    where
        F: Predicate<T>,
        H: Predicate<T>,
    {
        let mut hits = Vec::new();
        self.search_into(
            query,
            top_k,
            &mut Scratch::new(),
            &mut LexicalScratch::new(),
            &mut hits,
        )?;
        Ok(hits
            .into_iter()
            .map(|hit| TextHit {
                score: hit.score,
                index: hit.index,
                text: &self.texts[hit.index],
                payload: hit.payload,
                semantic: hit.semantic,
                lexical: hit.lexical,
            })
            .collect())
    }

    /// Replaces the contents of `hits` with the `top_k` entries that answer `query`, best first.
    ///
    /// It ranks like [`search`](Self::search), but works in buffers you keep: `scratch`
    /// embeds the query, `lexical_scratch` holds the BM25 scores and candidates of a lexical
    /// or hybrid ranking, and `hits` receives the result. With warm buffers and a `hits` that
    /// has room for `top_k` hits, the call does not allocate. Zero results clear `hits`.
    /// On an error, `hits` stays untouched.
    ///
    /// The hits borrow the corpus only, so the scratch buffers can serve the next call while
    /// the hits are still in use. Read the original text of a hit with [`text`](Self::text).
    ///
    /// # Errors
    ///
    /// Returns the [`SearchError`] of a ranking that cannot run, as [`search`](Self::search) does.
    pub fn search_into<'c, F, H>(
        &'c self,
        query: Query<'_, T, F, H>,
        top_k: usize,
        scratch: &mut Scratch,
        lexical_scratch: &mut LexicalScratch,
        hits: &mut Vec<Hit<'c, T>>,
    ) -> Result<(), SearchError>
    where
        F: Predicate<T>,
        H: Predicate<T>,
    {
        let ranking = query.ranking();
        ranking.validate()?;
        let strategy = ranking.strategy().ok_or(SearchError::UnsupportedRanking)?;
        if strategy != SearchStrategy::Semantic && self.lexical.is_none() {
            return Err(SearchError::MissingLexicalIndex);
        }
        if top_k == 0 || self.is_empty() {
            hits.clear();
            return Ok(());
        }
        let vector = (strategy != SearchStrategy::Lexical)
            .then(|| self.embedder.embed_scratch(query.text(), scratch));
        search_into(
            self.index.rows(),
            self.lexical.as_ref(),
            vector,
            &query,
            top_k,
            lexical_scratch,
            hits,
        )
    }
}

impl<T, S> Extend<(S, T)> for Corpus<T>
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
