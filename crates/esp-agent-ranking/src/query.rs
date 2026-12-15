//! The query that every ranking consumer takes: text, a ranking, a filter, and a hint.

use core::fmt;
use core::marker::PhantomData;

use crate::Ranking;

/// A test on a candidate, such as the filter and the hint of a [`Query`].
///
/// Every `Fn(&C) -> bool` closure is a predicate, so a closure that captures local state
/// works without boxing. [`Unset`] is the predicate a query has not set.
pub trait Predicate<C: ?Sized> {
    /// Returns whether `candidate` passes the test.
    fn test(&self, candidate: &C) -> bool;
}

impl<C: ?Sized, F: Fn(&C) -> bool> Predicate<C> for F {
    fn test(&self, candidate: &C) -> bool {
        self(candidate)
    }
}

/// The type of a predicate that a [`Query`] has not set.
///
/// A query without a filter accepts every candidate, and a query without a hint prefers none.
/// The search never calls an `Unset` predicate.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unset;

impl<C: ?Sized> Predicate<C> for Unset {
    fn test(&self, _candidate: &C) -> bool {
        true
    }
}

/// The candidate type a query predicate receives at each borrow lifetime.
///
/// The default candidate has a fixed type. Consumers that build borrowed candidate views
/// implement this trait to let predicates accept those views at any lifetime.
pub trait CandidateFamily<C: ?Sized> {
    /// The candidate as seen by a predicate.
    type Candidate<'a>: ?Sized;
}

impl<C: ?Sized> CandidateFamily<C> for () {
    type Candidate<'a> = C;
}

/// One request: the text to rank against, how to rank, a strict filter, and a soft hint.
///
/// `C` is the candidate type of the consumer: the payload of a corpus, the label of a
/// classifier, or the command candidate of a turn. A query borrows its text, so hits never
/// borrow the query. It carries no result limit: the consumer takes that as its own argument.
/// Consumers select the candidate family `M` for their predicates.
///
/// - [`with_ranking`](Self::with_ranking) replaces the default [`Ranking::semantic`].
/// - [`filter`](Self::filter) is strict. Candidates it rejects never appear in the result and
///   never take the place of an eligible candidate.
/// - [`hint`](Self::hint) is soft. Among the eligible candidates, the ones it accepts rank
///   first. It never admits a rejected candidate and never decides a match on its own.
///
/// Repeating `filter` or `hint` replaces the previous predicate of that kind.
///
/// ```rust,ignore
/// use esp_agent::ranking::{Query, Ranking};
///
/// let hybrid = Ranking::hybrid(0.7);
/// let query = Query::<u16>::new("Motor error E42")
///     .with_ranking(hybrid)
///     .filter(|code: &u16| *code != 43)
///     .hint(|code| *code == 42);
/// ```
#[must_use = "a query does nothing until a consumer ranks it"]
pub struct Query<'q, C: ?Sized, F = Unset, H = Unset, M = ()> {
    text: &'q str,
    ranking: Ranking,
    filter: Option<F>,
    hint: Option<H>,
    candidate: PhantomData<fn(&C, M)>,
}

impl<'q, C: ?Sized, M> Query<'q, C, Unset, Unset, M> {
    /// Creates a query for `text` that ranks by meaning and has no filter and no hint.
    pub const fn new(text: &'q str) -> Self {
        Self {
            text,
            ranking: Ranking::semantic(),
            filter: None,
            hint: None,
            candidate: PhantomData,
        }
    }
}

impl<'q, C: ?Sized, F, H, M> Query<'q, C, F, H, M> {
    /// Replaces the [`Ranking`] of the query. The default is [`Ranking::semantic`].
    pub const fn with_ranking(mut self, ranking: Ranking) -> Self {
        self.ranking = ranking;
        self
    }

    /// Excludes the candidates that `filter` rejects, and replaces an earlier filter.
    pub fn filter<G>(self, filter: G) -> Query<'q, C, G, H, M>
    where
        M: CandidateFamily<C>,
        G: for<'a> Fn(&M::Candidate<'a>) -> bool,
    {
        Query {
            text: self.text,
            ranking: self.ranking,
            filter: Some(filter),
            hint: self.hint,
            candidate: PhantomData,
        }
    }

    /// Ranks the eligible candidates that `hint` accepts first, and replaces an earlier hint.
    pub fn hint<G>(self, hint: G) -> Query<'q, C, F, G, M>
    where
        M: CandidateFamily<C>,
        G: for<'a> Fn(&M::Candidate<'a>) -> bool,
    {
        Query {
            text: self.text,
            ranking: self.ranking,
            filter: self.filter,
            hint: Some(hint),
            candidate: PhantomData,
        }
    }

    /// Returns the text to rank against.
    #[must_use]
    pub const fn text(&self) -> &'q str {
        self.text
    }

    /// Returns the ranking of the query.
    #[must_use]
    pub const fn ranking(&self) -> Ranking {
        self.ranking
    }

    /// Returns whether the filter accepts `candidate`. Without a filter, every candidate passes.
    #[must_use]
    pub fn accepts<'a>(&self, candidate: &M::Candidate<'a>) -> bool
    where
        M: CandidateFamily<C>,
        F: Predicate<M::Candidate<'a>>,
    {
        self.filter
            .as_ref()
            .is_none_or(|filter| filter.test(candidate))
    }

    /// Returns whether the hint prefers `candidate`. Without a hint, no candidate is preferred.
    #[must_use]
    pub fn prefers<'a>(&self, candidate: &M::Candidate<'a>) -> bool
    where
        M: CandidateFamily<C>,
        H: Predicate<M::Candidate<'a>>,
    {
        self.hint.as_ref().is_some_and(|hint| hint.test(candidate))
    }

    /// Splits the query into its parts.
    ///
    /// Consumers that rank their own candidate type use it to store the predicates in the form
    /// they need, such as a predicate that accepts candidates of any lifetime.
    pub fn into_parts(self) -> QueryParts<'q, F, H> {
        QueryParts {
            text: self.text,
            ranking: self.ranking,
            filter: self.filter,
            hint: self.hint,
        }
    }
}

impl<C: ?Sized, F, H, M> fmt::Debug for Query<'_, C, F, H, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Query")
            .field("text", &self.text)
            .field("ranking", &self.ranking)
            .field("filter", &self.filter.is_some())
            .field("hint", &self.hint.is_some())
            .finish()
    }
}

/// The parts of a [`Query`], from [`Query::into_parts`].
#[derive(Debug, Clone, Copy)]
pub struct QueryParts<'q, F, H> {
    /// The text to rank against.
    pub text: &'q str,
    /// The ranking of the query.
    pub ranking: Ranking,
    /// The strict filter, when the query set one.
    pub filter: Option<F>,
    /// The soft hint, when the query set one.
    pub hint: Option<H>,
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    #[test]
    fn a_query_without_predicates_accepts_everything_and_prefers_nothing() {
        let query: Query<'_, u16> = Query::new("motor");
        assert!(query.accepts(&7));
        assert!(!query.prefers(&7));
        assert_eq!(query.ranking(), Ranking::semantic());
        assert_eq!(query.text(), "motor");
    }

    #[test]
    fn repeating_a_predicate_replaces_the_previous_one() {
        let banned = 43_u16;
        let query = Query::<u16>::new("motor")
            .filter(|code: &u16| *code != banned)
            .filter(|code| *code != 42)
            .hint(|code| *code == 1)
            .hint(|code| *code == 2);
        assert!(query.accepts(&43));
        assert!(!query.accepts(&42));
        assert!(query.prefers(&2));
        assert!(!query.prefers(&1));
    }

    #[test]
    fn with_ranking_replaces_the_default() {
        let query: Query<'_, u16> = Query::new("x")
            .with_ranking(Ranking::lexical())
            .with_ranking(Ranking::hybrid(0.7));
        assert_eq!(query.ranking(), Ranking::hybrid(0.7));
    }

    #[test]
    fn debug_reports_which_predicates_are_set() {
        let query = Query::<u16>::new("x").filter(|code: &u16| *code > 0);
        let text = format!("{query:?}");
        assert!(text.contains("filter: true"), "{text}");
        assert!(text.contains("hint: false"), "{text}");
    }
}
