//! The policy, scope, and results of a resolution.

use alloc::vec::Vec;
use core::fmt;

/// The thresholds that decide which entities a reference means.
///
/// Both thresholds must be finite and within `0.0..=1.0`, and the bounds are inclusive.
/// [`EntityResolver::new`](crate::EntityResolver::new) checks them and refuses an invalid one.
///
/// The [defaults](Self::DEFAULT) are starting points, like those of the classifier's
/// `MatchPolicy`. Measure them again for the model of the firmware.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvePolicy {
    min_similarity: f32,
    min_margin: f32,
}

impl ResolvePolicy {
    /// The default policy: a minimum similarity of `0.20` and a minimum margin of `0.15`.
    ///
    /// These are starting points, not universal values.
    pub const DEFAULT: Self = Self {
        min_similarity: 0.20,
        min_margin: 0.15,
    };

    /// Returns the policy with the lowest score an entity may have to be a candidate.
    ///
    /// An entity is a candidate at a score equal to `value` or higher.
    #[must_use]
    pub const fn min_similarity(mut self, value: f32) -> Self {
        self.min_similarity = value;
        self
    }

    /// Returns the policy with the widest gap to the best score that still makes an entity a
    /// candidate next to it.
    ///
    /// An entity whose score trails the best one by less than `value` is ambiguous with it.
    /// Equal scores are always ambiguous.
    #[must_use]
    pub const fn min_margin(mut self, value: f32) -> Self {
        self.min_margin = value;
        self
    }

    /// Returns the lowest score of a candidate.
    pub(crate) const fn similarity(&self) -> f32 {
        self.min_similarity
    }

    /// Returns the gap to the best score within which candidates stay ambiguous.
    pub(crate) const fn margin(&self) -> f32 {
        self.min_margin
    }

    /// Checks that both thresholds are finite and within `0.0..=1.0`.
    pub(crate) fn validate<T>(&self) -> Result<(), crate::ResolverError<T>> {
        let valid = |value: f32| (0.0..=1.0).contains(&value);
        if !valid(self.min_similarity) {
            return Err(crate::ResolverError::InvalidMinSimilarity);
        }
        if !valid(self.min_margin) {
            return Err(crate::ResolverError::InvalidMinMargin);
        }
        Ok(())
    }
}

impl Default for ResolvePolicy {
    /// Returns [`ResolvePolicy::DEFAULT`].
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Where a lookup searches: every entity, or the ones of one scope.
///
/// An entity without a scope matches only [`Global`](Self::Global).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveScope<S> {
    /// Search every entity, whatever its scope.
    Global,
    /// Search only the entities of this scope.
    Within(S),
}

impl<S> Default for ResolveScope<S> {
    /// Returns [`ResolveScope::Global`].
    fn default() -> Self {
        Self::Global
    }
}

/// The answer to one reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution<T> {
    /// The reference names exactly these entities. A group returns its members in declared order.
    Resolved(Vec<T>),
    /// The user must choose an entity from this list. A choice keeps its declared member order;
    /// other candidates are in catalog order.
    Ambiguous(Vec<T>),
    /// The reference names no entity.
    Unknown(UnresolvedReason),
}

/// Why a reference named no entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnresolvedReason {
    /// The text has no words.
    EmptyInput,
    /// The reference needs semantic lookup, but the configured token budget is zero.
    ZeroTokenBudget,
    /// The model knows none of the words, and no name, group, choice, or alias matches.
    NoKnownTokens,
    /// The scope and filter leave no eligible entity for this lookup.
    ///
    /// A declared name, choice, or alias can have no eligible exact matches even when unrelated
    /// entities remain in scope.
    NoCandidates,
    /// No entity scores at least the [minimum similarity](ResolvePolicy::min_similarity).
    BelowMinSimilarity,
}

impl fmt::Display for UnresolvedReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyInput => "the text has no words",
            Self::ZeroTokenBudget => "the token budget is zero",
            Self::NoKnownTokens => "the model knows none of the words",
            Self::NoCandidates => "no entity is left to consider",
            Self::BelowMinSimilarity => "no entity is similar enough",
        })
    }
}
