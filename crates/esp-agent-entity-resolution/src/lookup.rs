//! The lookups a turn handler makes in a catalog, and the phrase normalization they share.

use alloc::vec::Vec;

/// The catalog entries a selector refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetMatch<T> {
    /// The selector names exactly these targets, which the command acts on together.
    Resolved(Vec<T>),
    /// The selector could name any one of these targets, so the user must choose.
    Ambiguous(Vec<T>),
    /// The selector names nothing in the catalog.
    Missing,
}

/// The lookups a turn handler makes in a catalog of targets.
///
/// [`TargetCatalog`](crate::TargetCatalog), [`EntityCatalog`](crate::EntityCatalog), and
/// [`EntityResolver`](crate::EntityResolver) implement it, so a conversation resolves targets in
/// any of them.
pub trait TargetLookup {
    /// The identifier of one target, which firmware assigns.
    type Target: Copy + Eq;

    /// Looks up the targets that a command's `selector` names.
    fn resolve_targets(&self, selector: &str) -> TargetMatch<Self::Target>;

    /// Returns whether `target` can still be used from conversation memory.
    ///
    /// The standard handler passes this result to the turn handler's `target_available`. The
    /// default keeps every target. A lookup can reject removed or out-of-scope IDs in a pending
    /// clarification or a remembered reference. This does not restrict explicit group selectors.
    fn target_available(&self, _target: Self::Target) -> bool {
        true
    }

    /// Returns whether `selector` names a target, a group, or a choice exactly.
    ///
    /// A turn asks it while looking for a target in a line of conversation, so it should be cheap.
    /// It must never be `true` when [`resolve_targets`](Self::resolve_targets) returns [`TargetMatch::Missing`].
    /// A lookup that also resolves by meaning answers `false` for a selector that only the
    /// meaning resolves, because a phrase of known words would otherwise look like a target.
    /// For an exact catalog it is `false` exactly when `resolve_targets` returns `Missing`.
    /// The default calls `resolve_targets`, which allocates. The built-in catalogs override
    /// it with a lookup that does not.
    fn contains_selector(&self, selector: &str) -> bool {
        !matches!(self.resolve_targets(selector), TargetMatch::Missing)
    }

    /// Returns whether the whole selector names a target exactly, including any aliases that
    /// resolve as command targets.
    ///
    /// A turn uses this to validate a spelling correction. This must not accept a selector
    /// that only resolves by meaning. The default delegates to
    /// [`contains_selector`](Self::contains_selector).
    fn contains_exact_selector(&self, selector: &str) -> bool {
        self.contains_selector(selector)
    }

    /// Returns whether the written selector is declared, even if it cannot resolve here.
    ///
    /// A turn uses this to preserve a written selector rather than rewriting it or binding
    /// a shorter span. The resolver, not this check, decides whether it can be used. The
    /// default delegates to [`contains_exact_selector`](Self::contains_exact_selector).
    fn recognizes_selector(&self, selector: &str) -> bool {
        self.contains_exact_selector(selector)
    }

    /// Visits every word that can name a target, in a command or in a reply.
    ///
    /// A turn corrects typing mistakes toward these words. The default visits none, so target
    /// names must then be written correctly.
    fn visit_words(&self, _visit: &mut dyn FnMut(&str)) {}

    /// Returns whether `reply` is the canonical name of `target`, not an alias.
    ///
    /// A clarification prefers canonical names among the choices offered. The default leaves
    /// all reply matching to [`matches_target`](Self::matches_target).
    fn matches_target_name(&self, _target: Self::Target, _reply: &str) -> bool {
        false
    }

    /// Tells whether `reply` picks the target `target` out of the choices of a question.
    fn matches_target(&self, target: Self::Target, reply: &str) -> bool;
}

impl<L> TargetLookup for &L
where
    L: TargetLookup + ?Sized,
{
    type Target = L::Target;

    fn resolve_targets(&self, selector: &str) -> TargetMatch<Self::Target> {
        L::resolve_targets(self, selector)
    }

    fn target_available(&self, target: Self::Target) -> bool {
        L::target_available(self, target)
    }

    fn contains_selector(&self, selector: &str) -> bool {
        L::contains_selector(self, selector)
    }

    fn contains_exact_selector(&self, selector: &str) -> bool {
        L::contains_exact_selector(self, selector)
    }

    fn recognizes_selector(&self, selector: &str) -> bool {
        L::recognizes_selector(self, selector)
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        L::visit_words(self, visit);
    }

    fn matches_target_name(&self, target: Self::Target, reply: &str) -> bool {
        L::matches_target_name(self, target, reply)
    }

    fn matches_target(&self, target: Self::Target, reply: &str) -> bool {
        L::matches_target(self, target, reply)
    }
}

/// Tells whether `declared` is the same phrase as the already normalized `other`.
pub(crate) fn same(declared: &str, other: &str) -> bool {
    normalize(declared).eq_ignore_ascii_case(other)
}

/// Removes trailing whitespace and sentence punctuation from a target phrase.
pub fn trim_target_suffix(text: &str) -> &str {
    text.trim_end_matches(|ch: char| ch.is_whitespace() || matches!(ch, '.' | '!' | '?'))
}

/// The word that every lookup accepts before a name.
pub(crate) const ARTICLE: &str = "the";

/// Removes outer whitespace, trailing sentence punctuation and one leading "the".
///
/// Keep this in step with `normalize` in the macro crate, which applies it at build time.
pub(crate) fn normalize(text: &str) -> &str {
    // The command parser may already have removed part of this suffix.
    let text = trim_target_suffix(text.trim_start());
    match text.get(..4) {
        Some(article) if article.eq_ignore_ascii_case("the ") => text[4..].trim_start(),
        _ => text,
    }
}
