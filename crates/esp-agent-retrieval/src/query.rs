//! The query that [`Agent::search`](crate::Agent::search) takes.

use alloc::vec::Vec;
use core::fmt;

use esp_agent_model::Scratch;

use crate::index::Hit;

/// A search for the stored texts closest in meaning to a text, with optional constraints.
///
/// Build it with [`SearchQuery::new`], add what the search needs, and pass it to
/// [`Agent::search`](crate::Agent::search):
///
/// - [`filter`](Self::filter) is strict. When `top_k` is nonzero, the search checks every
///   payload against the filter before choosing the best `top_k` entries. Rejected entries
///   never appear, even if they are the closest matches. If no entry passes, the result
///   is empty.
/// - [`hint`](Self::hint) is soft. Among the entries the filter accepts, the ones the hint
///   accepts rank first. Each group ranks by descending score and then insertion order. A hint
///   can change which entries make the top `top_k`, but it never adds an entry the filter
///   rejected.
/// - [`scratch`](Self::scratch) and [`context_hits`](Self::context_hits) lend the search
///   the buffers it works in. With `context_hits`, the search fills that vector and
///   returns an empty one. With a warm `scratch` and a `context_hits` that has room for
///   `top_k` hits, the search is allocation-free, with or without a filter and a hint.
///
/// The filter and the hint are stored by value, so a closure that captures local state,
/// such as the revision of the device, works as written.
///
/// Without a filter and a hint, the search returns the `top_k` closest entries, best first,
/// and equal scores keep their insertion order.
#[must_use = "a query does nothing until it is passed to `Agent::search`"]
pub struct SearchQuery<'a, 'k, T, F = fn(&T) -> bool, H = fn(&T) -> bool>
where
    F: Fn(&T) -> bool,
    H: Fn(&T) -> bool,
{
    pub(crate) text: &'a str,
    pub(crate) top_k: usize,
    pub(crate) filter: Option<F>,
    pub(crate) hint: Option<H>,
    pub(crate) context_hits: Option<&'a mut Vec<Hit<'k, T>>>,
    pub(crate) scratch: Option<&'a mut Scratch>,
}

impl<'a, 'k, T> SearchQuery<'a, 'k, T> {
    /// Creates a query for the `top_k` stored texts closest in meaning to `text`.
    ///
    /// Fewer than `top_k` hits come back when fewer entries qualify, and none when
    /// `top_k` is zero.
    pub const fn new(text: &'a str, top_k: usize) -> Self {
        Self {
            text,
            top_k,
            filter: None,
            hint: None,
            context_hits: None,
            scratch: None,
        }
    }
}

impl<'a, 'k, T, F, H> SearchQuery<'a, 'k, T, F, H>
where
    F: Fn(&T) -> bool,
    H: Fn(&T) -> bool,
{
    /// Restricts the search to the entries whose payload `filter` accepts.
    ///
    /// The filter runs before the best entries are chosen and replaces an earlier filter.
    pub fn filter<G>(self, filter: G) -> SearchQuery<'a, 'k, T, G, H>
    where
        G: Fn(&T) -> bool,
    {
        SearchQuery {
            text: self.text,
            top_k: self.top_k,
            filter: Some(filter),
            hint: self.hint,
            context_hits: self.context_hits,
            scratch: self.scratch,
        }
    }

    /// Ranks the entries whose payload `hint` accepts ahead of the others.
    ///
    /// The search evaluates the hint once per eligible entry when `top_k` is nonzero.
    /// Calling this method replaces an earlier hint.
    pub fn hint<G>(self, hint: G) -> SearchQuery<'a, 'k, T, F, G>
    where
        G: Fn(&T) -> bool,
    {
        SearchQuery {
            text: self.text,
            top_k: self.top_k,
            filter: self.filter,
            hint: Some(hint),
            context_hits: self.context_hits,
            scratch: self.scratch,
        }
    }

    /// Fills `hits` with the result instead of returning it.
    ///
    /// The search replaces the contents of `hits` and returns an empty vector. Pass a hit's
    /// [`index`](Hit::index) to [`Knowledge::text`](crate::Knowledge::text) to borrow the
    /// original text.
    pub fn context_hits(mut self, hits: &'a mut Vec<Hit<'k, T>>) -> Self {
        self.context_hits = Some(hits);
        self
    }

    /// Embeds the text in the buffers of `scratch`.
    ///
    /// One `scratch` can serve searches over stores of different dimensions.
    pub fn scratch(mut self, scratch: &'a mut Scratch) -> Self {
        self.scratch = Some(scratch);
        self
    }
}

impl<T, F, H> fmt::Debug for SearchQuery<'_, '_, T, F, H>
where
    F: Fn(&T) -> bool,
    H: Fn(&T) -> bool,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchQuery")
            .field("text", &self.text)
            .field("top_k", &self.top_k)
            .field("filter", &self.filter.is_some())
            .field("hint", &self.hint.is_some())
            .field("context_hits", &self.context_hits.is_some())
            .field("scratch", &self.scratch.is_some())
            .finish()
    }
}
