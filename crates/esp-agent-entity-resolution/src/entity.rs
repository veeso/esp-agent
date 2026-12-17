//! The owned catalog of entities that firmware fills at run time.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::lookup::{ARTICLE, TargetLookup, TargetMatch, normalize, same};

/// One entity to insert into an [`EntityCatalog`].
///
/// `T` is the identifier type that firmware chooses, such as an enum, and `S` is the type of
/// its scopes, such as a room. Build one with [`Entity::new`] and the `with_` methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity<T, S> {
    /// The stable identifier the firmware assigned.
    pub id: T,
    /// The display name, which also selects the entity in a command.
    pub name: String,
    /// Other phrases that name the entity.
    ///
    /// A catalog alone uses them only to pick the entity out of a clarification. An
    /// [`EntityResolver`](crate::EntityResolver) also resolves them. Two entities can share an
    /// alias.
    pub aliases: Vec<String>,
    /// A sentence that tells what the entity is, which a resolver matches by meaning.
    pub description: Option<String>,
    /// The place or group the entity belongs to, such as a room. Without one, the entity
    /// matches only a global lookup.
    pub scope: Option<S>,
}

impl<T, S> Entity<T, S> {
    /// Creates an entity with a stable `id` and a display `name` that also selects it in a
    /// command. It has no aliases, no description, and no scope.
    #[must_use]
    pub fn new(id: T, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            aliases: Vec::new(),
            description: None,
            scope: None,
        }
    }

    /// Adds an alias after the ones already set.
    #[must_use]
    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    /// Sets the aliases, replacing any set before.
    #[must_use]
    pub fn with_aliases(mut self, aliases: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.aliases = aliases.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the description that a resolver matches by meaning.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Sets the scope the entity belongs to.
    #[must_use]
    pub fn with_scope(mut self, scope: S) -> Self {
        self.scope = Some(scope);
        self
    }
}

/// A `choose` or `group` entry: the phrases that select its members.
#[derive(Debug, Clone)]
struct Selector<T> {
    phrases: Vec<String>,
    members: Vec<T>,
}

/// Why an [`EntityCatalog`] refused a change.
///
/// These are the checks that `targets!` makes while the firmware compiles. A refused change
/// leaves the catalog unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError<T> {
    /// Another entity already has this ID.
    DuplicateId(T),
    /// This phrase matches an existing selector or repeats a phrase in the same insertion
    /// after normalization. The normalized phrase is written here in ASCII lowercase.
    ConflictingSelector(String),
    /// An entity name, choice phrase, or group phrase is empty after normalization.
    EmptySelector,
    /// An alias is empty after normalization.
    EmptyAlias,
    /// A group has no phrase.
    NoPhrases,
    /// A choice or group has no member.
    NoMembers,
    /// A member is not an entity of the catalog.
    UnknownMember(T),
    /// A member is listed twice.
    DuplicateMember(T),
    /// No entity of the catalog has this ID, so there is nothing to replace.
    UnknownId(T),
}

impl<T> fmt::Display for CatalogError<T>
where
    T: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId(id) => write!(f, "the ID {id:?} is already in the catalog"),
            Self::ConflictingSelector(phrase) => {
                write!(
                    f,
                    "the selector \"{phrase}\" is already in the catalog or repeated in this insertion"
                )
            }
            Self::EmptySelector => f.write_str("the selector is empty"),
            Self::EmptyAlias => f.write_str("an alias is empty"),
            Self::NoPhrases => f.write_str("a group needs at least one phrase"),
            Self::NoMembers => f.write_str("a selector needs at least one entity"),
            Self::UnknownMember(id) => write!(f, "no entity in the catalog has the ID {id:?}"),
            Self::DuplicateMember(id) => write!(f, "the entity {id:?} is listed twice"),
            Self::UnknownId(id) => write!(f, "no entity in the catalog has the ID {id:?}"),
        }
    }
}

impl<T> core::error::Error for CatalogError<T> where T: fmt::Debug {}

/// The entities of a firmware that are filled at run time, and the phrases that name them.
///
/// `T` is the identifier type and `S` the scope type. The catalog answers exact lookups
/// with the same precedence and normalization as the static catalog that `targets!` builds:
/// a name, then a group phrase, then a choice phrase. Aliases only answer a clarification.
/// Firmware fills it after startup, for example from a radio scan or a coordinator.
/// Insertions allocate, and each one is checked with the rules that `targets!` applies at
/// build time. Lookups allocate only the list a [`TargetMatch`] returns.
///
/// An [`EntityResolver`](crate::EntityResolver) owns a catalog and adds the lookups by alias,
/// scope, and meaning. To refresh a catalog that a conversation borrows between turns, drop
/// the handler that borrows it, change the catalog, and build a new handler. Keep the ID of
/// every entity stable, because a conversation remembers IDs and not names. A removed entity
/// no longer answers a pending question, since
/// [`matches_target`](Self::matches_target) no longer finds it.
#[derive(Debug, Clone)]
pub struct EntityCatalog<T, S> {
    entities: Vec<Entity<T, S>>,
    choices: Vec<Selector<T>>,
    groups: Vec<Selector<T>>,
}

impl<T, S> Default for EntityCatalog<T, S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, S> EntityCatalog<T, S> {
    /// Creates a catalog without entities.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entities: Vec::new(),
            choices: Vec::new(),
            groups: Vec::new(),
        }
    }

    /// Returns the number of entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Returns whether the catalog has no entities.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Iterates over the entities in the order they were inserted.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Entity<T, S>> {
        self.entities.iter()
    }

    /// Removes every entity, choice, and group.
    ///
    /// Only the three outer vectors retain their capacity. The removed entries and their
    /// owned buffers are dropped.
    pub fn clear(&mut self) {
        self.entities.clear();
        self.choices.clear();
        self.groups.clear();
    }
}

impl<T, S> EntityCatalog<T, S>
where
    T: Copy + Eq,
{
    /// Adds an entity.
    ///
    /// # Errors
    ///
    /// Returns [`CatalogError::DuplicateId`] when another entity has the ID,
    /// [`CatalogError::EmptySelector`] when the name is empty after normalization,
    /// [`CatalogError::EmptyAlias`] when an alias is, and
    /// [`CatalogError::ConflictingSelector`] when the name equals another selector.
    pub fn insert(&mut self, entity: Entity<T, S>) -> Result<(), CatalogError<T>> {
        self.check_insert(&entity)?;
        self.entities.push(entity);
        Ok(())
    }

    /// Runs the checks of [`insert`](Self::insert) without changing the catalog.
    pub(crate) fn check_insert(&self, entity: &Entity<T, S>) -> Result<(), CatalogError<T>> {
        if self.get(entity.id).is_some() {
            return Err(CatalogError::DuplicateId(entity.id));
        }
        self.check_selector(&entity.name, &[], None)?;
        check_aliases(entity)
    }

    /// Replaces the entity that has the same ID and returns the old one.
    ///
    /// The new entity keeps the position and the choice and group memberships of the old
    /// one. It is checked like an insertion, except that the old name of the same entity is
    /// no conflict.
    ///
    /// # Errors
    ///
    /// Returns [`CatalogError::UnknownId`] when no entity has the ID, and for a name or an
    /// alias the errors of [`insert`](Self::insert) other than
    /// [`CatalogError::DuplicateId`]. A refusal leaves the catalog unchanged.
    pub fn replace(&mut self, entity: Entity<T, S>) -> Result<Entity<T, S>, CatalogError<T>> {
        let index = self.check_replace(&entity)?;
        Ok(core::mem::replace(&mut self.entities[index], entity))
    }

    /// Runs the checks of [`replace`](Self::replace) without changing the catalog, and returns
    /// the position of the entity that it would replace.
    pub(crate) fn check_replace(&self, entity: &Entity<T, S>) -> Result<usize, CatalogError<T>> {
        let Some(index) = self.entities.iter().position(|held| held.id == entity.id) else {
            return Err(CatalogError::UnknownId(entity.id));
        };
        self.check_selector(&entity.name, &[], Some(index))?;
        check_aliases(entity)?;
        Ok(index)
    }

    /// Makes `phrase` ambiguous between the entities `members`, so the conversation asks the
    /// user to choose one.
    ///
    /// # Errors
    ///
    /// Returns [`CatalogError::EmptySelector`] or [`CatalogError::ConflictingSelector`]
    /// for the phrase, and [`CatalogError::NoMembers`], [`CatalogError::UnknownMember`],
    /// or [`CatalogError::DuplicateMember`] for the members.
    pub fn insert_choice(
        &mut self,
        phrase: impl Into<String>,
        members: impl IntoIterator<Item = T>,
    ) -> Result<(), CatalogError<T>> {
        let phrase = phrase.into();
        self.check_selector(&phrase, &[], None)?;
        let members = self.check_members(members)?;
        self.choices.push(Selector {
            phrases: alloc::vec![phrase],
            members,
        });
        Ok(())
    }

    /// Makes each of `phrases` select all the entities `members` at once.
    ///
    /// # Errors
    ///
    /// Returns [`CatalogError::NoPhrases`] without phrases, then
    /// [`CatalogError::EmptySelector`] or [`CatalogError::ConflictingSelector`] for a
    /// phrase, which also conflicts with an earlier phrase of the same call, and
    /// [`CatalogError::NoMembers`], [`CatalogError::UnknownMember`], or
    /// [`CatalogError::DuplicateMember`] for the members.
    pub fn insert_group(
        &mut self,
        phrases: impl IntoIterator<Item = impl Into<String>>,
        members: impl IntoIterator<Item = T>,
    ) -> Result<(), CatalogError<T>> {
        let mut checked_phrases = Vec::new();
        for phrase in phrases {
            let phrase = phrase.into();
            self.check_selector(&phrase, &checked_phrases, None)?;
            checked_phrases.push(phrase);
        }
        if checked_phrases.is_empty() {
            return Err(CatalogError::NoPhrases);
        }
        let members = self.check_members(members)?;
        self.groups.push(Selector {
            phrases: checked_phrases,
            members,
        });
        Ok(())
    }

    /// Looks up the targets that a command's `selector` names.
    ///
    /// An entity name selects that one entity, a group phrase selects all its members
    /// together, and a choice phrase is ambiguous between its members. Aliases never select
    /// anything here. Anything else is [`TargetMatch::Missing`].
    #[must_use]
    pub fn resolve_targets(&self, selector: &str) -> TargetMatch<T> {
        let selector = normalize(selector);
        if let Some(entity) = self
            .entities
            .iter()
            .find(|entity| same(&entity.name, selector))
        {
            return TargetMatch::Resolved(alloc::vec![entity.id]);
        }
        if let Some(members) = self.group(selector) {
            return TargetMatch::Resolved(members.to_vec());
        }
        match self.choice(selector) {
            Some(members) => TargetMatch::Ambiguous(members.to_vec()),
            None => TargetMatch::Missing,
        }
    }

    /// Returns whether an entity name, group, or choice matches the command selector.
    ///
    /// This check uses the same normalization as [`Self::resolve_targets`] and never
    /// allocates.
    #[must_use]
    pub fn contains_selector(&self, selector: &str) -> bool {
        self.selector_taken(normalize(selector), &[], None)
    }

    /// Tells whether `reply` picks the entity `target` out of the choices of a question.
    ///
    /// The entity's name and every one of its aliases match. Two entities can share an
    /// alias, and then both match it.
    #[must_use]
    pub fn matches_target(&self, target: T, reply: &str) -> bool {
        let reply = normalize(reply);
        self.get(target).is_some_and(|entity| {
            same(&entity.name, reply) || entity.aliases.iter().any(|alias| same(alias, reply))
        })
    }

    /// Returns the display name of the entity `target`, if the catalog holds it.
    #[must_use]
    pub fn name(&self, target: T) -> Option<&str> {
        self.get(target).map(|entity| entity.name.as_str())
    }

    /// Returns the entity with the ID `target`, if the catalog holds it.
    #[must_use]
    pub fn get(&self, target: T) -> Option<&Entity<T, S>> {
        self.entities.iter().find(|entity| entity.id == target)
    }

    /// Removes the entity with the ID `target` and returns it.
    ///
    /// The ID also leaves the members of every choice and group, and a choice or group
    /// left without members is dropped. A choice left with one member stays a choice. An
    /// unknown ID returns `None` and changes nothing.
    pub fn remove(&mut self, target: T) -> Option<Entity<T, S>> {
        let index = self
            .entities
            .iter()
            .position(|entity| entity.id == target)?;
        let entity = self.entities.remove(index);
        for selectors in [&mut self.choices, &mut self.groups] {
            for selector in selectors.iter_mut() {
                selector.members.retain(|member| *member != target);
            }
            selectors.retain(|selector| !selector.members.is_empty());
        }
        Some(entity)
    }

    /// Returns the entity at `index` in insertion order.
    pub(crate) fn at(&self, index: usize) -> Option<&Entity<T, S>> {
        self.entities.get(index)
    }

    /// Returns the members of the group that a normalized `selector` names.
    pub(crate) fn group(&self, selector: &str) -> Option<&[T]> {
        find(&self.groups, selector).map(|group| group.members.as_slice())
    }

    /// Returns the members of the choice that a normalized `selector` names.
    pub(crate) fn choice(&self, selector: &str) -> Option<&[T]> {
        find(&self.choices, selector).map(|choice| choice.members.as_slice())
    }

    /// Tells whether the normalized `selector` equals a selector of the catalog or one of
    /// the `pending` phrases of the call that is being validated. The entity at index
    /// `skip` is left out, for the entity that a replacement is about to swap.
    fn selector_taken(&self, selector: &str, pending: &[String], skip: Option<usize>) -> bool {
        self.entities
            .iter()
            .enumerate()
            .any(|(index, entity)| Some(index) != skip && same(&entity.name, selector))
            || [&self.choices, &self.groups]
                .into_iter()
                .any(|selectors| find(selectors, selector).is_some())
            || pending.iter().any(|phrase| same(phrase, selector))
    }

    /// Checks that `phrase` can become a new selector next to the `pending` ones.
    fn check_selector(
        &self,
        phrase: &str,
        pending: &[String],
        skip: Option<usize>,
    ) -> Result<(), CatalogError<T>> {
        let selector = normalize(phrase);
        if selector.is_empty() {
            Err(CatalogError::EmptySelector)
        } else if self.selector_taken(selector, pending, skip) {
            Err(CatalogError::ConflictingSelector(
                selector.to_ascii_lowercase(),
            ))
        } else {
            Ok(())
        }
    }

    /// Collects the members of a choice or group after checking that each is a distinct
    /// entity of the catalog.
    fn check_members(
        &self,
        members: impl IntoIterator<Item = T>,
    ) -> Result<Vec<T>, CatalogError<T>> {
        let mut checked_members = Vec::new();
        for member in members {
            if self.get(member).is_none() {
                return Err(CatalogError::UnknownMember(member));
            }
            if checked_members.contains(&member) {
                return Err(CatalogError::DuplicateMember(member));
            }
            checked_members.push(member);
        }
        if checked_members.is_empty() {
            return Err(CatalogError::NoMembers);
        }
        Ok(checked_members)
    }
}

impl<T, S> TargetLookup for EntityCatalog<T, S>
where
    T: Copy + Eq,
{
    type Target = T;

    fn resolve_targets(&self, selector: &str) -> TargetMatch<T> {
        EntityCatalog::resolve_targets(self, selector)
    }

    fn target_available(&self, target: T) -> bool {
        self.get(target).is_some()
    }

    fn contains_selector(&self, selector: &str) -> bool {
        EntityCatalog::contains_selector(self, selector)
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        let entities = self.entities.iter();
        let names = entities.flat_map(|entity| entity.aliases.iter().chain([&entity.name]));
        let selectors = self.groups.iter().chain(&self.choices);
        names
            .chain(selectors.flat_map(|selector| &selector.phrases))
            .flat_map(|phrase| phrase.split_whitespace())
            .chain([ARTICLE])
            .for_each(visit);
    }

    fn matches_target(&self, target: T, reply: &str) -> bool {
        EntityCatalog::matches_target(self, target, reply)
    }
}

/// Checks that no alias of `entity` is empty after normalization.
fn check_aliases<T, S>(entity: &Entity<T, S>) -> Result<(), CatalogError<T>> {
    if entity
        .aliases
        .iter()
        .any(|alias| normalize(alias).is_empty())
    {
        Err(CatalogError::EmptyAlias)
    } else {
        Ok(())
    }
}

/// Finds the entry with a phrase equal to the normalized `selector`.
fn find<'a, T>(selectors: &'a [Selector<T>], selector: &str) -> Option<&'a Selector<T>> {
    selectors
        .iter()
        .find(|entry| entry.phrases.iter().any(|phrase| same(phrase, selector)))
}
