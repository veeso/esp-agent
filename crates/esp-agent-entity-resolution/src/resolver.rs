//! The resolver that turns informal references into the identifiers of a catalog.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use esp_agent_model::{Embedder, Scratch, cosine_similarity};
use esp_agent_ranking::_private::rank_semantic_groups;
use esp_agent_ranking::{Predicate, Query, Ranking};

use crate::entity::{CatalogError, Entity, EntityCatalog};
use crate::lookup::{TargetLookup, TargetMatch, normalize, same};
use crate::policy::{Resolution, ResolvePolicy, ResolveScope, UnresolvedReason};

/// The most entities and cached prototypes that a resolver holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolverLimits {
    /// The most entities of the catalog.
    pub max_entities: usize,
    /// The most cached prototype vectors. Each name, alias, and description that has a word the
    /// model knows is one prototype.
    pub max_prototypes: usize,
}

impl ResolverLimits {
    /// The default limits: 32 entities and 128 prototypes.
    pub const DEFAULT: Self = Self {
        max_entities: 32,
        max_prototypes: 128,
    };
}

impl Default for ResolverLimits {
    /// Returns [`ResolverLimits::DEFAULT`].
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why an [`EntityResolver`] refused to be built or changed.
///
/// A refusal leaves the resolver unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ResolverError<T> {
    /// The catalog refused the entity or the selector.
    Catalog(CatalogError<T>),
    /// The minimum similarity is not finite or lies outside `0.0..=1.0`.
    InvalidMinSimilarity,
    /// The minimum margin is not finite or lies outside `0.0..=1.0`.
    InvalidMinMargin,
    /// The catalog would exceed [`ResolverLimits::max_entities`].
    TooManyEntities,
    /// The cache would exceed [`ResolverLimits::max_prototypes`].
    TooManyPrototypes,
}

impl<T> From<CatalogError<T>> for ResolverError<T> {
    fn from(error: CatalogError<T>) -> Self {
        Self::Catalog(error)
    }
}

impl<T> fmt::Display for ResolverError<T>
where
    T: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Catalog(error) => error.fmt(f),
            Self::InvalidMinSimilarity => {
                f.write_str("the minimum similarity must be within 0.0 and 1.0")
            }
            Self::InvalidMinMargin => f.write_str("the minimum margin must be within 0.0 and 1.0"),
            Self::TooManyEntities => f.write_str("entity limit reached"),
            Self::TooManyPrototypes => f.write_str("prototype limit reached"),
        }
    }
}

impl<T> core::error::Error for ResolverError<T> where T: fmt::Debug {}

/// Why a lookup could not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ResolveError {
    /// The query asks for a ranking other than [`Ranking::semantic`], which is the only one that
    /// the policy calibrates.
    IncompatibleRanking,
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompatibleRanking => f.write_str("a resolver ranks by meaning only"),
        }
    }
}

impl core::error::Error for ResolveError {}

/// The cached prototype vectors, one row of `dim` floats each.
#[derive(Debug, Clone, Default)]
struct Prototypes {
    /// The position in the catalog of the entity that each row belongs to.
    owners: Vec<usize>,
    /// The rows, one after the other.
    vectors: Vec<f32>,
}

impl Prototypes {
    /// Appends the rows of `vectors`, which belong to the entity at `owner`.
    fn push(&mut self, owner: usize, vectors: Vec<f32>, dim: usize) {
        let rows = vectors.len() / dim.max(1);
        self.owners.extend(core::iter::repeat_n(owner, rows));
        self.vectors.extend(vectors);
    }

    /// Drops the rows of the entity at `owner`, keeping the order of the others.
    fn drop_owner(&mut self, owner: usize, dim: usize) {
        let dim = dim.max(1);
        let mut kept = 0;
        for row in 0..self.owners.len() {
            if self.owners[row] == owner {
                continue;
            }
            if kept != row {
                self.owners[kept] = self.owners[row];
                self.vectors
                    .copy_within(row * dim..(row + 1) * dim, kept * dim);
            }
            kept += 1;
        }
        self.owners.truncate(kept);
        self.vectors.truncate(kept * dim);
    }

    /// Counts the rows of the entity at `owner`.
    fn rows_of(&self, owner: usize) -> usize {
        self.owners.iter().filter(|&&row| row == owner).count()
    }
}

/// Resolves informal references to the identifiers of the entities it owns.
///
/// The resolver owns an [`EntityCatalog`] and keeps one embedded prototype for the name, each
/// alias, and the description of every entity, so a lookup embeds only the query. A text with no
/// word that the model knows has no prototype. The entity stays reachable by its exact name and
/// aliases.
///
/// A reference resolves in this order, on the text without outer whitespace, trailing sentence
/// punctuation, or a leading "the", ignoring ASCII case:
///
/// 1. The name of an entity in scope.
/// 2. A group phrase, which selects all its members in any scope.
/// 3. A choice phrase, narrowed to the members in scope, which is ambiguous between them.
/// 4. An alias of an entity in scope. One entity resolves, several are ambiguous.
/// 5. The meaning: the entities in scope score as their best prototype, and the ones at or above
///    the [minimum similarity](ResolvePolicy::min_similarity) within the
///    [minimum margin](ResolvePolicy::min_margin) of the best one are candidates. One candidate
///    resolves, several are ambiguous.
///
/// A name, choice, or alias that matches only excluded entities does not fall back to meaning.
/// The filter of the query applies to every stage that returns entity IDs, and never to the
/// members of a group. The hint is ignored. Groups and choices keep their declared member order;
/// other lists are in catalog order.
///
/// A resolver owns a copy of its [`Embedder`], so it has no lifetime parameter.
#[derive(Debug, Clone)]
pub struct EntityResolver<T, S> {
    embedder: Embedder,
    catalog: EntityCatalog<T, S>,
    policy: ResolvePolicy,
    limits: ResolverLimits,
    scope: ResolveScope<S>,
    prototypes: Prototypes,
}

impl<T, S> EntityResolver<T, S>
where
    T: Copy + Eq,
    S: Copy + Eq,
{
    /// Creates a resolver over `catalog` with the default [`ResolverLimits`].
    ///
    /// # Errors
    ///
    /// Returns [`ResolverError::InvalidMinSimilarity`] or [`ResolverError::InvalidMinMargin`] for
    /// a threshold of `policy` that is not finite or lies outside `0.0..=1.0`, then
    /// [`ResolverError::TooManyEntities`] or [`ResolverError::TooManyPrototypes`] when the
    /// catalog is over a limit.
    pub fn new(
        embedder: &Embedder,
        catalog: EntityCatalog<T, S>,
        policy: ResolvePolicy,
    ) -> Result<Self, ResolverError<T>> {
        Self::with_limits(embedder, catalog, policy, ResolverLimits::DEFAULT)
    }

    /// Creates a resolver over `catalog` with `limits`.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`new`](Self::new).
    pub fn with_limits(
        embedder: &Embedder,
        catalog: EntityCatalog<T, S>,
        policy: ResolvePolicy,
        limits: ResolverLimits,
    ) -> Result<Self, ResolverError<T>> {
        policy.validate()?;
        if catalog.len() > limits.max_entities {
            return Err(ResolverError::TooManyEntities);
        }
        let mut prototypes = Prototypes::default();
        for (owner, entity) in catalog.iter().enumerate() {
            let budget = limits.max_prototypes - prototypes.owners.len();
            let vectors = embed_entity(embedder, entity, budget)?;
            prototypes.push(owner, vectors, embedder.dim());
        }
        Ok(Self {
            embedder: *embedder,
            catalog,
            policy,
            limits,
            scope: ResolveScope::Global,
            prototypes,
        })
    }

    /// Returns the catalog the resolver owns.
    #[must_use]
    pub const fn catalog(&self) -> &EntityCatalog<T, S> {
        &self.catalog
    }

    /// Returns the policy of the resolver.
    #[must_use]
    pub const fn policy(&self) -> ResolvePolicy {
        self.policy
    }

    /// Returns the limits of the resolver.
    #[must_use]
    pub const fn limits(&self) -> ResolverLimits {
        self.limits
    }

    /// Returns the scope that conversation lookups use. It is [`ResolveScope::Global`] until
    /// [`set_scope`](Self::set_scope) changes it.
    #[must_use]
    pub const fn scope(&self) -> ResolveScope<S> {
        self.scope
    }

    /// Sets the scope that the resolver uses as a [`TargetLookup`], for example the room that
    /// the user is in. Pending choices and remembered IDs must still belong to this scope when
    /// used. Explicit group selectors still select all their members. [`resolve`](Self::resolve)
    /// always takes its own scope.
    pub const fn set_scope(&mut self, scope: ResolveScope<S>) {
        self.scope = scope;
    }

    /// Replaces the policy for the next lookup.
    ///
    /// # Errors
    ///
    /// Returns the policy errors of [`new`](Self::new) and keeps the old policy.
    pub fn set_policy(&mut self, policy: ResolvePolicy) -> Result<(), ResolverError<T>> {
        policy.validate()?;
        self.policy = policy;
        Ok(())
    }

    /// Adds an entity and embeds its prototypes.
    ///
    /// # Errors
    ///
    /// Returns the [`CatalogError`] of [`EntityCatalog::insert`], then
    /// [`ResolverError::TooManyEntities`] or [`ResolverError::TooManyPrototypes`] when the
    /// entity would take the resolver over a limit. A refusal changes nothing.
    pub fn insert(&mut self, entity: Entity<T, S>) -> Result<(), ResolverError<T>> {
        self.catalog.check_insert(&entity)?;
        if self.catalog.len() >= self.limits.max_entities {
            return Err(ResolverError::TooManyEntities);
        }
        let budget = self.limits.max_prototypes - self.prototypes.owners.len();
        let vectors = embed_entity(&self.embedder, &entity, budget)?;
        let owner = self.catalog.len();
        self.catalog.insert(entity)?;
        self.prototypes.push(owner, vectors, self.embedder.dim());
        Ok(())
    }

    /// Makes each of `phrases` select all the entities `members` at once.
    ///
    /// # Errors
    ///
    /// Returns the [`CatalogError`] of [`EntityCatalog::insert_group`]. A refusal changes
    /// nothing.
    pub fn insert_group(
        &mut self,
        phrases: impl IntoIterator<Item = impl Into<String>>,
        members: impl IntoIterator<Item = T>,
    ) -> Result<(), ResolverError<T>> {
        Ok(self.catalog.insert_group(phrases, members)?)
    }

    /// Makes `phrase` ambiguous between the entities `members`, so a conversation asks the user
    /// to choose one.
    ///
    /// # Errors
    ///
    /// Returns the [`CatalogError`] of [`EntityCatalog::insert_choice`]. A refusal changes
    /// nothing.
    pub fn insert_choice(
        &mut self,
        phrase: impl Into<String>,
        members: impl IntoIterator<Item = T>,
    ) -> Result<(), ResolverError<T>> {
        Ok(self.catalog.insert_choice(phrase, members)?)
    }

    /// Replaces the entity that has the same ID, drops its old prototypes, embeds the new ones,
    /// and returns the old entity.
    ///
    /// # Errors
    ///
    /// Returns the [`CatalogError`] of [`EntityCatalog::replace`], then
    /// [`ResolverError::TooManyPrototypes`] when the new entity would take the cache over its
    /// limit. A refusal changes nothing.
    pub fn update(&mut self, entity: Entity<T, S>) -> Result<Entity<T, S>, ResolverError<T>> {
        let owner = self.catalog.check_replace(&entity)?;
        let kept = self.prototypes.owners.len() - self.prototypes.rows_of(owner);
        let vectors = embed_entity(&self.embedder, &entity, self.limits.max_prototypes - kept)?;
        let old = self.catalog.replace(entity)?;
        self.prototypes.drop_owner(owner, self.embedder.dim());
        self.prototypes.push(owner, vectors, self.embedder.dim());
        Ok(old)
    }

    /// Removes the entity with the ID `id`, drops its prototypes, and returns it.
    ///
    /// The ID also leaves every group and choice, as [`EntityCatalog::remove`] describes. An
    /// unknown ID returns `None` and changes nothing.
    pub fn remove(&mut self, id: T) -> Option<Entity<T, S>> {
        let owner = self.catalog.iter().position(|entity| entity.id == id)?;
        let entity = self.catalog.remove(id)?;
        self.prototypes.drop_owner(owner, self.embedder.dim());
        for held in &mut self.prototypes.owners {
            if *held > owner {
                *held -= 1;
            }
        }
        Some(entity)
    }

    /// Removes every entity, group, choice, and prototype.
    pub fn clear(&mut self) {
        self.catalog.clear();
        self.prototypes = Prototypes::default();
    }

    /// Resolves the text of `query` to the entities of `scope`.
    ///
    /// The result follows the [order of the resolver](Self). A text with no words is
    /// [`UnresolvedReason::EmptyInput`], a nonempty reference that needs semantic lookup with a
    /// zero token budget is [`UnresolvedReason::ZeroTokenBudget`], one whose words the model does
    /// not know is [`UnresolvedReason::NoKnownTokens`], a scope or filter that leaves no eligible
    /// entity for the lookup is [`UnresolvedReason::NoCandidates`], and no score at or above the minimum is
    /// [`UnresolvedReason::BelowMinSimilarity`]. An entity in scope that has no prototype still
    /// counts as a candidate.
    ///
    /// # Errors
    ///
    /// Returns [`ResolveError::IncompatibleRanking`] when the ranking of `query` is not
    /// [`Ranking::semantic`], before it reads anything.
    pub fn resolve<F, H>(
        &self,
        query: Query<'_, T, F, H>,
        scope: ResolveScope<S>,
    ) -> Result<Resolution<T>, ResolveError>
    where
        F: Predicate<T>,
        H: Predicate<T>,
    {
        if query.ranking() != Ranking::semantic() {
            return Err(ResolveError::IncompatibleRanking);
        }
        let accepted = |entity: &Entity<T, S>| {
            let in_scope = match scope {
                ResolveScope::Global => true,
                ResolveScope::Within(scope) => entity.scope == Some(scope),
            };
            in_scope && query.accepts(&entity.id)
        };
        let selector = normalize(query.text());
        let mut matched_exact = false;
        if let Some(entity) = self
            .catalog
            .iter()
            .find(|entity| same(&entity.name, selector))
        {
            if accepted(entity) {
                return Ok(Resolution::Resolved(vec![entity.id]));
            }
            matched_exact = true;
        }
        if let Some(members) = self.catalog.group(selector) {
            return Ok(Resolution::Resolved(members.to_vec()));
        }
        if let Some(members) = self.catalog.choice(selector) {
            let kept: Vec<T> = members
                .iter()
                .copied()
                .filter(|&id| self.catalog.get(id).is_some_and(&accepted))
                .collect();
            if !kept.is_empty() {
                return Ok(Resolution::Ambiguous(kept));
            }
            matched_exact = true;
        }
        let named: Vec<T> = self
            .catalog
            .iter()
            .filter(|entity| {
                let matches = entity.aliases.iter().any(|alias| same(alias, selector));
                matched_exact |= matches;
                matches && accepted(entity)
            })
            .map(|entity| entity.id)
            .collect();
        match named.as_slice() {
            [] if matched_exact => {
                return Ok(Resolution::Unknown(UnresolvedReason::NoCandidates));
            }
            [] => {}
            [_] => return Ok(Resolution::Resolved(named)),
            _ => return Ok(Resolution::Ambiguous(named)),
        }
        Ok(self.resolve_by_meaning(selector, accepted))
    }

    /// Scores the entities that `accepted` keeps against the meaning of `text`.
    fn resolve_by_meaning(
        &self,
        text: &str,
        accepted: impl Fn(&Entity<T, S>) -> bool,
    ) -> Resolution<T> {
        let tokenizer = self.embedder.tokenizer();
        if !text.is_empty() && tokenizer.max_length() == 0 {
            return Resolution::Unknown(UnresolvedReason::ZeroTokenBudget);
        }
        let mut ids = tokenizer.encode_with_unk(text);
        if ids.is_empty() {
            return Resolution::Unknown(UnresolvedReason::EmptyInput);
        }
        ids.retain(|&id| id != tokenizer.unk_id());
        if ids.is_empty() {
            return Resolution::Unknown(UnresolvedReason::NoKnownTokens);
        }
        let eligible: Vec<bool> = self.catalog.iter().map(accepted).collect();
        if !eligible.contains(&true) {
            return Resolution::Unknown(UnresolvedReason::NoCandidates);
        }
        let dim = self.embedder.dim();
        let mut embedding = vec![0.0; dim];
        self.embedder.pool(&ids, &mut embedding);
        let below = Resolution::Unknown(UnresolvedReason::BelowMinSimilarity);
        // Cosine gives a zero vector a score of 0.0, which the policy can accept.
        if embedding.iter().all(|&x| x == 0.0) {
            return below;
        }
        let rows = self.prototypes.vectors.chunks_exact(dim.max(1));
        let scores = self
            .prototypes
            .owners
            .iter()
            .zip(rows)
            .map(|(&owner, vector)| {
                let score = (eligible[owner] && vector.iter().any(|&x| x != 0.0))
                    .then(|| f32::NEG_INFINITY.max(cosine_similarity(&embedding, vector)));
                (owner, score)
            });
        let ranked = rank_semantic_groups(eligible.len(), scores);
        let Some(best) = ranked.first().map(|best| best.score) else {
            return below;
        };
        if best < self.policy.similarity() {
            return below;
        }
        let contenders = ranked.partition_point(|candidate| {
            let score = candidate.score;
            score >= self.policy.similarity()
                && (score == best || best - score < self.policy.margin())
        });
        let mut owners: Vec<usize> = ranked[..contenders]
            .iter()
            .map(|candidate| self.prototypes.owners[candidate.row])
            .collect();
        owners.sort_unstable();
        let found: Vec<T> = owners
            .into_iter()
            .filter_map(|owner| self.catalog.at(owner))
            .map(|entity| entity.id)
            .collect();
        if found.len() == 1 {
            Resolution::Resolved(found)
        } else {
            Resolution::Ambiguous(found)
        }
    }

    /// Returns whether an entity belongs to the scope used for turn lookups.
    fn in_turn_scope(&self, entity: &Entity<T, S>) -> bool {
        match self.scope {
            ResolveScope::Global => true,
            ResolveScope::Within(scope) => entity.scope == Some(scope),
        }
    }
}

impl<T, S> TargetLookup for EntityResolver<T, S>
where
    T: Copy + Eq,
    S: Copy + Eq,
{
    type Target = T;

    /// Resolves `selector` in the [scope](EntityResolver::scope) of the resolver. A reference that
    /// names nothing is [`TargetMatch::Missing`], so unknown words never become a target.
    fn resolve_targets(&self, selector: &str) -> TargetMatch<T> {
        match self.resolve(Query::new(selector), self.scope) {
            Ok(Resolution::Resolved(ids)) => TargetMatch::Resolved(ids),
            Ok(Resolution::Ambiguous(ids)) => TargetMatch::Ambiguous(ids),
            Ok(Resolution::Unknown(_)) | Err(_) => TargetMatch::Missing,
        }
    }

    /// Accepts only the exact name of an entity in scope, a group phrase, or a choice phrase
    /// with a member in scope. Use [`Self::contains_exact_selector`] to include aliases.
    /// Neither check accepts a semantic-only reference or allocates.
    fn contains_selector(&self, selector: &str) -> bool {
        let selector = normalize(selector);
        self.catalog
            .iter()
            .any(|entity| self.in_turn_scope(entity) && same(&entity.name, selector))
            || self.catalog.group(selector).is_some()
            || self.catalog.choice(selector).is_some_and(|members| {
                members.iter().any(|&id| {
                    self.catalog
                        .get(id)
                        .is_some_and(|entity| self.in_turn_scope(entity))
                })
            })
    }

    fn contains_exact_selector(&self, selector: &str) -> bool {
        self.contains_selector(selector) || {
            let selector = normalize(selector);
            self.catalog.iter().any(|entity| {
                self.in_turn_scope(entity)
                    && entity.aliases.iter().any(|alias| same(alias, selector))
            })
        }
    }

    fn recognizes_selector(&self, selector: &str) -> bool {
        self.catalog.contains_selector(selector) || {
            let selector = normalize(selector);
            self.catalog
                .iter()
                .any(|entity| entity.aliases.iter().any(|alias| same(alias, selector)))
        }
    }

    fn target_available(&self, target: T) -> bool {
        self.catalog
            .get(target)
            .is_some_and(|entity| self.in_turn_scope(entity))
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        self.catalog.visit_words(visit);
    }

    fn matches_target_name(&self, target: T, reply: &str) -> bool {
        self.catalog
            .name(target)
            .is_some_and(|name| same(name, normalize(reply)))
    }

    fn matches_target(&self, target: T, reply: &str) -> bool {
        self.catalog.matches_target(target, reply)
    }
}

/// Embeds the name, aliases, and description of `entity`, skipping each text that has no word the
/// model knows. Stops at the first usable text beyond the remaining row budget.
fn embed_entity<T, S>(
    embedder: &Embedder,
    entity: &Entity<T, S>,
    mut budget: usize,
) -> Result<Vec<f32>, ResolverError<T>> {
    let tokenizer = embedder.tokenizer();
    let dim = embedder.dim();
    let mut scratch = Scratch::new();
    let mut vectors = Vec::new();
    let texts = core::iter::once(entity.name.as_str())
        .chain(entity.aliases.iter().map(alloc::string::String::as_str))
        .chain(entity.description.as_deref());
    for text in texts {
        let ids = tokenizer.encode_with(normalize(text), &mut scratch);
        if ids.is_empty() {
            continue;
        }
        if budget == 0 {
            return Err(ResolverError::TooManyPrototypes);
        }
        budget -= 1;
        let start = vectors.len();
        vectors.resize(start + dim, 0.0);
        embedder.pool(ids, &mut vectors[start..]);
    }
    Ok(vectors)
}
