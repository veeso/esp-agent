//! The read-only catalog of targets that firmware declares at build time.

use alloc::vec::Vec;
use core::slice;

use crate::lookup::{ARTICLE, TargetLookup, TargetMatch, normalize, same};

/// One device as `targets!` lays it out in flash.
#[derive(Debug, Clone, Copy)]
pub struct RawDevice<T: 'static> {
    /// The stable identifier the firmware assigned.
    pub id: T,
    /// The display name, which also selects the device in a command.
    pub name: &'static str,
    /// Phrases that pick the device out of a clarification only.
    pub aliases: &'static [&'static str],
}

/// One `choose` or `group` declaration as `targets!` lays it out in flash.
#[derive(Debug, Clone, Copy)]
pub struct RawSelector {
    /// The phrases that select the members.
    pub phrases: &'static [&'static str],
    /// The indices of the members in the catalog's device slice, in selector order.
    pub members: &'static [usize],
}

/// The declarations of a whole catalog, as `targets!` lays them out in flash.
#[derive(Debug, Clone, Copy)]
pub struct RawCatalog<T: 'static> {
    /// Every declared device.
    pub devices: &'static [RawDevice<T>],
    /// Phrases that offer their members as a choice.
    pub choices: &'static [RawSelector],
    /// Phrases that select all their members at once.
    pub groups: &'static [RawSelector],
}

/// The targets of a firmware and the phrases that name them, as declared at build time.
///
/// Build one with `targets!` of `esp-agent-turns`. The catalog is plain read-only data, so
/// it can initialize a `static`, and its lookups borrow their input and never allocate except
/// to return the owned list a [`TargetMatch`] holds. Lookups are ASCII case-insensitive,
/// ignore outer whitespace and trailing sentence punctuation, and accept one leading
/// "the". It answers exact lookups only: a name, a group phrase, or a choice phrase.
#[derive(Debug, Clone, Copy)]
pub struct TargetCatalog<T: 'static> {
    raw: RawCatalog<T>,
}

/// A borrowed match before the turn takes ownership of its target list.
enum SelectorMatch<T: 'static> {
    Device(&'static T),
    Group(&'static [usize]),
    Choice(&'static [usize]),
}

impl<T> TargetCatalog<T>
where
    T: Copy + Eq,
{
    /// Wraps the declarations that `targets!` compiled.
    pub(crate) const fn from_raw(raw: RawCatalog<T>) -> Self {
        Self { raw }
    }

    /// Looks up the targets that a command's `selector` names.
    ///
    /// A device name selects that one device, a `group` phrase selects all its members
    /// together, and a `choose` phrase is ambiguous between its members. Aliases never
    /// select anything here, since they only make sense as an answer to a question.
    /// Anything else is [`TargetMatch::Missing`].
    #[must_use]
    pub fn resolve_targets(&self, selector: &str) -> TargetMatch<T> {
        let ids = |members: &[usize]| -> Vec<T> {
            members
                .iter()
                .map(|&index| self.raw.devices[index].id)
                .collect()
        };
        match self.lookup(selector) {
            Some(SelectorMatch::Device(id)) => TargetMatch::Resolved(slice::from_ref(id).to_vec()),
            Some(SelectorMatch::Group(members)) => TargetMatch::Resolved(ids(members)),
            Some(SelectorMatch::Choice(members)) => TargetMatch::Ambiguous(ids(members)),
            None => TargetMatch::Missing,
        }
    }

    /// Returns whether a device name, group, or choice matches the command selector.
    ///
    /// This check uses the same normalization as [`Self::resolve_targets`] and never allocates.
    #[must_use]
    pub fn contains_selector(&self, selector: &str) -> bool {
        self.lookup(selector).is_some()
    }

    fn lookup(&self, selector: &str) -> Option<SelectorMatch<T>> {
        let selector = normalize(selector);
        if let Some(device) = self
            .raw
            .devices
            .iter()
            .find(|device| same(device.name, selector))
        {
            return Some(SelectorMatch::Device(&device.id));
        }
        if let Some(group) = find(self.raw.groups, selector) {
            return Some(SelectorMatch::Group(group.members));
        }
        find(self.raw.choices, selector).map(|choice| SelectorMatch::Choice(choice.members))
    }

    /// Tells whether `reply` picks the device `target` out of the choices of a question.
    ///
    /// The device's name and every one of its aliases match. Two devices can share an alias,
    /// and then both match it.
    #[must_use]
    pub fn matches_target(&self, target: T, reply: &str) -> bool {
        let reply = normalize(reply);
        self.raw.devices.iter().any(|device| {
            device.id == target
                && (same(device.name, reply)
                    || device.aliases.iter().any(|alias| same(alias, reply)))
        })
    }

    /// Returns the display name of the device `target`, if the catalog holds it.
    #[must_use]
    pub fn name(&self, target: T) -> Option<&'static str> {
        self.raw
            .devices
            .iter()
            .find(|device| device.id == target)
            .map(|device| device.name)
    }
}

impl<T> TargetLookup for TargetCatalog<T>
where
    T: Copy + Eq,
{
    type Target = T;

    fn resolve_targets(&self, selector: &str) -> TargetMatch<T> {
        TargetCatalog::resolve_targets(self, selector)
    }

    fn target_available(&self, target: T) -> bool {
        self.name(target).is_some()
    }

    fn contains_selector(&self, selector: &str) -> bool {
        TargetCatalog::contains_selector(self, selector)
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        let devices = self.raw.devices.iter();
        let names = devices.flat_map(|device| device.aliases.iter().chain([&device.name]));
        let selectors = self.raw.groups.iter().chain(self.raw.choices);
        names
            .chain(selectors.flat_map(|selector| selector.phrases))
            .flat_map(|phrase| phrase.split_whitespace())
            .chain([ARTICLE])
            .for_each(visit);
    }

    fn matches_target(&self, target: T, reply: &str) -> bool {
        TargetCatalog::matches_target(self, target, reply)
    }
}

/// Finds the declaration with a phrase equal to the normalized `selector`.
fn find<'a>(selectors: &'a [RawSelector], selector: &str) -> Option<&'a RawSelector> {
    selectors
        .iter()
        .find(|entry| entry.phrases.iter().any(|phrase| same(phrase, selector)))
}
