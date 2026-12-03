//! Ranking of the active command phrases against a line of conversation.
//!
//! A turn first looks for the exact command that a vocabulary parses. When the input is
//! no exact command, every declared phrase is scored against what the user said, and the
//! best phrase reads its target and typed values from the original input.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;

use esp_agent_patterns::MAX_CAPTURES;

use crate::catalog::TargetLookup;
use crate::commands::{CaptureMatch, selector, split, trim_vocabulary};
use crate::context::{Command, TargetSelector};
use crate::embedder::{Embedder, cosine_similarity};
use crate::scratch::Scratch;

/// The slot of a capture that names the target, rather than a field of the action.
#[doc(hidden)]
pub const TARGET_SLOT: usize = usize::MAX;

/// The most words of a line that are ranked. A longer line is not a command.
const MAX_WORDS: usize = 32;
/// The maximum candidate field ranges examined across aliases in one ranked turn.
const MAX_BINDING_STEPS: usize = 1024;
/// The most words that one typed value spans.
const MAX_VALUE_WORDS: usize = 6;
/// The shortest word that is corrected, and that a correction can produce.
const MIN_CORRECTED_LETTERS: usize = 4;

/// What a vocabulary's exact parser found in a whole line.
#[doc(hidden)]
#[derive(Debug)]
pub enum ExactParse<'a, T> {
    /// No phrase spells the line.
    Missing,
    /// Exactly one phrase and split spell the line, with valid fields.
    Unique(Command<'a, T>),
    /// More than one phrase or split spells the line.
    Ambiguous,
}

impl<'a, T> ExactParse<'a, T> {
    /// Returns the command only when the line is spelled uniquely.
    #[must_use]
    pub fn into_option(self) -> Option<Command<'a, T>> {
        match self {
            Self::Unique(command) => Some(command),
            Self::Missing | Self::Ambiguous => None,
        }
    }
}

impl<'a, T> From<Option<Command<'a, T>>> for ExactParse<'a, T> {
    fn from(command: Option<Command<'a, T>>) -> Self {
        command.map_or(Self::Missing, Self::Unique)
    }
}

/// One phrase of a compiled vocabulary, as `vocabulary!` and the derive declare it.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct PhraseSpec {
    /// The index of the action in the vocabulary.
    pub action: usize,
    /// One more literal than there are captures.
    pub literals: &'static [&'static str],
    /// The field index of each capture, or [`TARGET_SLOT`] for the target.
    pub slots: &'static [usize],
}

/// The constructors and phrases of a compiled vocabulary.
#[doc(hidden)]
pub struct Declared<T> {
    /// The word that refers to the previous target, if the action has one.
    pub previous: Option<&'static str>,
    /// Every command phrase.
    pub phrases: &'static [PhraseSpec],
    /// Builds an action from the text of its fields.
    ///
    /// The arguments are one tuple, so that a macro names a single parameter.
    pub build: fn((usize, &[&str])) -> Option<T>,
    /// Tells whether the text converts to the field of an action, given as the action, the
    /// field, and the text.
    pub accepts: fn((usize, usize, &str)) -> bool,
}

impl<T> fmt::Debug for Declared<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Declared")
            .field("phrases", &self.phrases.len())
            .finish_non_exhaustive()
    }
}

impl<T> Declared<T> {
    /// A declaration without phrases, which ranks nothing.
    pub(crate) const fn none() -> Self {
        Self {
            previous: None,
            phrases: &[],
            build: |_| None,
            accepts: |_| false,
        }
    }
}

impl<T> Clone for Declared<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Declared<T> {}

/// The literals of one phrase, borrowed from where the vocabulary keeps them.
#[derive(Clone, Copy)]
pub(crate) enum Literals<'p> {
    Static(&'p [&'p str]),
    Owned(&'p [String]),
}

impl<'p> Literals<'p> {
    fn get(self, index: usize) -> &'p str {
        match self {
            Self::Static(literals) => literals[index],
            Self::Owned(literals) => literals[index].as_str(),
        }
    }

    fn len(self) -> usize {
        match self {
            Self::Static(literals) => literals.len(),
            Self::Owned(literals) => literals.len(),
        }
    }
}

/// A view of one phrase that ranking and binding read.
#[derive(Clone, Copy)]
pub(crate) struct PhraseRef<'p> {
    pub(crate) action: usize,
    pub(crate) literals: Literals<'p>,
    /// The field index of each capture, or [`TARGET_SLOT`].
    pub(crate) slots: &'p [usize],
}

impl<'p> PhraseRef<'p> {
    fn has_target(&self) -> bool {
        self.slots.contains(&TARGET_SLOT)
    }

    /// The literal fragments attached to a capture on its left and right.
    fn attached_literals(&self, slot: usize) -> (&str, &str) {
        let before = self
            .literals
            .get(slot)
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or("");
        let after = self
            .literals
            .get(slot + 1)
            .split(char::is_whitespace)
            .next()
            .unwrap_or("");
        (before, after)
    }

    /// The text that stands for the phrase when it is embedded: its literals only.
    fn intent(&self, out: &mut String) {
        out.clear();
        for index in 0..self.literals.len() {
            let literal = self.literals.get(index).trim();
            if literal.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(literal);
        }
    }

    fn words(self) -> impl Iterator<Item = &'p str> {
        (0..self.literals.len()).flat_map(move |index| self.literals.get(index).split_whitespace())
    }
}

/// The phrases that a vocabulary can offer for ranking.
pub(crate) trait Phrases<T> {
    fn count(&self) -> usize;

    fn phrase(&self, index: usize) -> PhraseRef<'_>;

    /// The word that refers to the previous target.
    fn previous(&self) -> Option<&str>;

    fn build(&self, action: usize, fields: &[&str]) -> Option<T>;

    fn accepts(&self, action: usize, field: usize, text: &str) -> bool;

    /// The number of cancel phrases, which compete with the commands but never dispatch.
    fn cancel_count(&self) -> usize;

    fn cancel_phrase(&self, index: usize) -> &str;
}

impl<T> Phrases<T> for Declared<T> {
    fn count(&self) -> usize {
        self.phrases.len()
    }

    fn phrase(&self, index: usize) -> PhraseRef<'_> {
        let spec = &self.phrases[index];
        PhraseRef {
            action: spec.action,
            literals: Literals::Static(spec.literals),
            slots: spec.slots,
        }
    }

    fn previous(&self) -> Option<&str> {
        self.previous
    }

    fn build(&self, action: usize, fields: &[&str]) -> Option<T> {
        (self.build)((action, fields))
    }

    fn accepts(&self, action: usize, field: usize, text: &str) -> bool {
        (self.accepts)((action, field, text))
    }

    fn cancel_count(&self) -> usize {
        0
    }

    fn cancel_phrase(&self, _index: usize) -> &str {
        ""
    }
}

/// Visits every word of the command and cancel phrases, and the previous-target word.
pub(crate) fn visit_words<T>(phrases: &impl Phrases<T>, visit: &mut dyn FnMut(&str)) {
    (0..phrases.count())
        .flat_map(|index| phrases.phrase(index).words())
        .chain(
            (0..phrases.cancel_count()).flat_map(|i| phrases.cancel_phrase(i).split_whitespace()),
        )
        .chain(phrases.previous())
        .for_each(visit);
}

/// Returns whether `min_similarity` can be a minimum score, which is a finite cosine in
/// `0.0..=1.0`.
pub(crate) fn valid_threshold(min_similarity: f32) -> bool {
    (0.0..=1.0).contains(&min_similarity)
}

/// Settles one turn: the exact command when there is one, otherwise the best phrase.
pub(crate) fn parse_turn<'a, T>(
    exact: ExactParse<'a, T>,
    phrases: &impl Phrases<T>,
    input: &'a str,
    embedder: &Embedder,
    min_similarity: f32,
    targets: &(impl TargetLookup + ?Sized),
) -> Option<Command<'a, T>> {
    if !valid_threshold(min_similarity) {
        return None;
    }
    match exact {
        ExactParse::Unique(command) => Some(command),
        ExactParse::Ambiguous => None,
        // Only a line that a phrase spells reaches the score 1.0, even if a reordered or
        // corrected line embeds to the same vector.
        ExactParse::Missing if min_similarity >= 1.0 => None,
        ExactParse::Missing => rank(phrases, input, embedder, min_similarity, targets),
    }
}

/// The words of a line, as byte ranges of the trimmed text.
struct Words {
    ranges: [(usize, usize); MAX_WORDS],
    len: usize,
}

impl Words {
    fn split(text: &str) -> Option<Self> {
        let mut words = Self {
            ranges: [(0, 0); MAX_WORDS],
            len: 0,
        };
        let mut start = None;
        let mut push = |start: usize, end: usize| {
            let slot = words.ranges.get_mut(words.len)?;
            *slot = (start, end);
            words.len += 1;
            Some(())
        };
        for (index, ch) in text.char_indices() {
            match (ch.is_whitespace(), start) {
                (true, Some(first)) => {
                    push(first, index)?;
                    start = None;
                }
                (false, None) => start = Some(index),
                _ => {}
            }
        }
        if let Some(first) = start {
            push(first, text.len())?;
        }
        (words.len > 0).then_some(words)
    }

    fn as_slice(&self) -> &[(usize, usize)] {
        &self.ranges[..self.len]
    }
}

/// The byte range of the target as recognized in the original line.
type TargetSpan = (usize, usize);

/// Resolves a written selector, preferring a name that includes its enclosing punctuation.
fn recognized_selector<'a>(
    name: &'a str,
    previous: Option<&str>,
    targets: &(impl TargetLookup + ?Sized),
) -> Option<TargetSelector<'a>> {
    unwrapped_variants(name).find_map(|name| {
        let target = selector(name, previous);
        (target == TargetSelector::Previous || targets.contains_selector(name)).then_some(target)
    })
}

/// Finds the one target of the line, or the absence of any. `None` means the line names
/// several different targets, which no command can act on.
fn find_target<T>(
    text: &str,
    words: &Words,
    phrases: &impl Phrases<T>,
    targets: &(impl TargetLookup + ?Sized),
) -> Option<Option<TargetSpan>> {
    let mut starts: Vec<_> = words.as_slice().iter().map(|&(start, _)| start).collect();
    let mut ends: Vec<_> = words.as_slice().iter().map(|&(_, end)| end).collect();
    // Try declared target edges inside words as well as the complete catalog name.
    for index in 0..phrases.count() {
        let phrase = phrases.phrase(index);
        let Some(slot) = phrase.slots.iter().position(|&slot| slot == TARGET_SLOT) else {
            continue;
        };
        let (before, after) = phrase.attached_literals(slot);
        for (literal, edges, leading) in [(before, &mut starts, true), (after, &mut ends, false)] {
            if literal.is_empty() {
                continue;
            }
            for &(start, end) in words.as_slice() {
                let word = &text[start..end];
                for (offset, _) in word.char_indices() {
                    if !word[offset..]
                        .get(..literal.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(literal))
                    {
                        continue;
                    }
                    let edge = start + offset + if leading { literal.len() } else { 0 };
                    if edge > start
                        && edge < end
                        && let Err(insert) = edges.binary_search(&edge)
                    {
                        // Bound the span search when a separator occurs repeatedly.
                        if edges.len() >= 2 * MAX_WORDS {
                            return None;
                        }
                        edges.insert(insert, edge);
                    }
                }
            }
        }
    }
    let mut selected = None;
    'starts: for start in starts {
        for &written_end in ends.iter().rev() {
            if written_end <= start || selected.is_some_and(|(_, end)| written_end <= end) {
                break;
            }
            let mut end = written_end;
            // Prefer the written name. A closing comma or quote may itself be part of it.
            while end > start && selected.is_none_or(|(_, previous)| end > previous) {
                let name = &text[start..end];
                if recognized_selector(name, phrases.previous(), targets).is_some() {
                    if selected.is_some() {
                        return None;
                    }
                    selected = Some((start, end));
                    continue 'starts;
                }
                if !name.ends_with([',', ';', ':', '.', '!', '?', '"', '\'']) {
                    break;
                }
                end -= 1;
            }
        }
    }
    Some(selected)
}

/// Scores every phrase and returns the command of the best one.
fn rank<'a, T>(
    phrases: &impl Phrases<T>,
    input: &'a str,
    embedder: &Embedder,
    min_similarity: f32,
    targets: &(impl TargetLookup + ?Sized),
) -> Option<Command<'a, T>> {
    if phrases.count() == 0 {
        return None;
    }
    let text = trim_vocabulary(input);
    let words = Words::split(text)?;
    let target = find_target(text, &words, phrases, targets)?;
    let (intent, unclear) = intent_text(text, target, &[], phrases);

    let mut scratch = Scratch::new();
    let mut query = vec![0.0; embedder.dim()];
    embedder.embed_with(&intent, &mut scratch, &mut query);
    if !has_signal(&query) {
        return None;
    }
    let mut candidate = vec![0.0; embedder.dim()];
    let mut literal_text = String::new();
    // A model can give a word such as "on" almost no weight, so "put on" would mean "turn off".
    // The phrase with the most words that the user wrote wins, and meaning settles the rest.
    let mut best = (0, f32::NEG_INFINITY);
    let mut winners: Vec<usize> = Vec::new();
    // Whether a cancel phrase has the best score, alone or tied.
    let mut cancelled = false;
    let commands = phrases.count();
    for index in 0..commands + phrases.cancel_count() {
        if index < commands {
            phrases.phrase(index).intent(&mut literal_text);
        } else {
            literal_text.clear();
            literal_text.push_str(phrases.cancel_phrase(index - commands).trim());
        }
        if literal_text.is_empty() {
            continue;
        }
        embedder.embed_with(&literal_text, &mut scratch, &mut candidate);
        if !has_signal(&candidate) {
            continue;
        }
        let score = cosine_similarity(&query, &candidate).clamp(-1.0, 1.0);
        if !score.is_finite() {
            continue;
        }
        let is_cancel = index >= commands;
        let rank = (shared_words(&intent, &literal_text), score);
        if rank > best {
            best = rank;
            winners.clear();
            cancelled = is_cancel;
        } else if rank == best {
            cancelled |= is_cancel;
        } else {
            continue;
        }
        if !is_cancel {
            winners.push(index);
        }
    }
    if cancelled || winners.is_empty() || best.1 < min_similarity {
        return None;
    }
    // Phrases of different actions, or one action spelled with and without a named target,
    // are a tie that no one can break.
    let first = phrases.phrase(winners[0]);
    let same_command = |phrase: &PhraseRef<'_>| {
        phrase.action == first.action && phrase.has_target() == first.has_target()
    };
    if !winners
        .iter()
        .all(|&index| same_command(&phrases.phrase(index)))
    {
        return None;
    }
    // The winner is the action. Any of its phrases can read the line, since one alias may
    // write the unit of a value and another may not. They must agree, and no other action
    // is tried.
    let mut bound: Option<Binding> = None;
    let mut remaining = MAX_BINDING_STEPS;
    for index in 0..commands {
        let phrase = phrases.phrase(index);
        if !same_command(&phrase) {
            continue;
        }
        let candidate = bind(text, &words, target, &phrase, phrases, &mut remaining);
        if remaining == 0 {
            return None;
        }
        let candidate = match candidate {
            Readings::Missing => continue,
            Readings::Unique(candidate) => candidate,
            Readings::Ambiguous => return None,
        };
        match &bound {
            Some(known) if *known != candidate => return None,
            Some(_) => {}
            None => bound = Some(candidate),
        }
    }
    let bound = bound?;
    if bound.count > 0 || unclear {
        // The text used for a field cannot also supply the evidence for the command.
        let (intent, unclear) = intent_text(text, target, &bound.fields[..bound.count], phrases);
        if unclear {
            return None;
        }
        embedder.embed_with(&intent, &mut scratch, &mut query);
        if !has_signal(&query)
            || !winners.iter().any(|&index| {
                phrases.phrase(index).intent(&mut literal_text);
                embedder.embed_with(&literal_text, &mut scratch, &mut candidate);
                cosine_similarity(&query, &candidate) >= min_similarity
            })
        {
            return None;
        }
    }
    let mut fields = [""; MAX_CAPTURES];
    for (slot, range) in fields.iter_mut().zip(&bound.fields[..bound.count]) {
        *slot = &text[range.0..range.1];
    }
    let action = phrases.build(first.action, &fields[..bound.count])?;
    let target = match bound.target {
        Some((start, end)) => recognized_selector(&text[start..end], phrases.previous(), targets)?,
        None => TargetSelector::Previous,
    };
    Some(Command { action, target })
}

/// Counts the words of `phrase` that also occur in `written`, ignoring ASCII case.
fn shared_words(written: &str, phrase: &str) -> usize {
    phrase
        .split_whitespace()
        .filter(|known| {
            written
                .split_whitespace()
                .any(|word| word.eq_ignore_ascii_case(known))
        })
        .count()
}

/// Tells whether an embedding says anything: it is finite and not all zero.
fn has_signal(vector: &[f32]) -> bool {
    vector.iter().all(|value| value.is_finite()) && vector.iter().any(|value| *value != 0.0)
}

/// What to do with a word that the user typed.
enum Spelling<'p> {
    /// Embed the word as typed.
    Keep,
    /// Embed this command word instead.
    Replace(&'p str),
    /// The word is one edit from several command words, such as "of" from "on" and "off".
    Unclear,
}

/// The words the user said about what to do: no target, and each unknown word that has
/// one unambiguous spelling among the vocabulary words replaced by it. The flag records
/// words with several possible spellings so they can be checked after field binding.
fn intent_text<T>(
    text: &str,
    target: Option<TargetSpan>,
    fields: &[(usize, usize)],
    phrases: &impl Phrases<T>,
) -> (String, bool) {
    let mut unclear = false;
    let mut intent = String::new();
    // Field ranges follow the action's field order, which can differ from the input order.
    let mut captures = [(0, 0); MAX_CAPTURES + 1];
    captures[..fields.len()].copy_from_slice(fields);
    if let Some(span) = target {
        captures[fields.len()] = span;
    }
    let captures = &mut captures[..fields.len() + usize::from(target.is_some())];
    captures.sort_unstable();
    let mut cursor = 0;
    let gaps = captures
        .iter()
        .copied()
        .chain(core::iter::once((text.len(), text.len())))
        .map(|(start, end)| {
            let gap = &text[cursor..start];
            cursor = end;
            gap
        });
    for word in gaps.flat_map(str::split_whitespace) {
        let written = match spelling(word, phrases) {
            Spelling::Keep => word,
            Spelling::Replace(known) => known,
            Spelling::Unclear => {
                unclear = true;
                continue;
            }
        };
        if !intent.is_empty() {
            intent.push(' ');
        }
        intent.push_str(written);
    }
    (intent, unclear)
}

/// Looks `word` up among the words of the command and cancel phrases. Only a word of at least
/// [`MIN_CORRECTED_LETTERS`] is replaced, but a shorter one that two vocabulary words could be
/// still makes the line unclear.
fn spelling<'p, T>(word: &str, phrases: &'p impl Phrases<T>) -> Spelling<'p> {
    let core = word.trim_matches(|ch: char| ch.is_ascii_punctuation());
    if core.len() < 2 || !core.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Spelling::Keep;
    }
    let mut found: Option<&str> = None;
    let mut ambiguous = false;
    let commands = (0..phrases.count()).flat_map(|index| phrases.phrase(index).words());
    let cancels = (0..phrases.cancel_count())
        .flat_map(|index| phrases.cancel_phrase(index).split_whitespace());
    for known in commands.chain(cancels) {
        if known.eq_ignore_ascii_case(core) {
            return Spelling::Keep;
        }
        if known.len() < 2
            || !known.bytes().all(|byte| byte.is_ascii_alphabetic())
            || !one_edit_apart(core.as_bytes(), known.as_bytes())
        {
            continue;
        }
        match found {
            Some(other) if !other.eq_ignore_ascii_case(known) => ambiguous = true,
            _ => found = Some(known),
        }
    }
    if ambiguous {
        return Spelling::Unclear;
    }
    match found {
        Some(known)
            if core.len() == word.len()
                && core.len() >= MIN_CORRECTED_LETTERS
                && known.len() >= MIN_CORRECTED_LETTERS =>
        {
            Spelling::Replace(known)
        }
        _ => Spelling::Keep,
    }
}

/// Tells whether two words differ by one insertion, deletion, substitution, or swap of
/// adjacent letters, ignoring ASCII case.
fn one_edit_apart(a: &[u8], b: &[u8]) -> bool {
    let same = |x: &u8, y: &u8| x.eq_ignore_ascii_case(y);
    if a.len() == b.len() {
        let mut differences = (0..a.len()).filter(|&i| !same(&a[i], &b[i]));
        return match (differences.next(), differences.next()) {
            (Some(_), None) => true,
            (Some(i), Some(j)) => {
                j == i + 1
                    && same(&a[i], &b[j])
                    && same(&a[j], &b[i])
                    && differences.next().is_none()
            }
            _ => false,
        };
    }
    let (long, short) = if a.len() > b.len() { (a, b) } else { (b, a) };
    if long.len() != short.len() + 1 {
        return false;
    }
    let skip = long
        .iter()
        .zip(short)
        .position(|(x, y)| !same(x, y))
        .unwrap_or(short.len());
    long[skip + 1..]
        .iter()
        .zip(&short[skip..])
        .all(|(x, y)| same(x, y))
}

/// The ranges of the target and of each field, in the text.
#[derive(Debug, PartialEq, Eq)]
struct Binding {
    target: Option<(usize, usize)>,
    /// The range of each field, in the order the action declares them.
    fields: [(usize, usize); MAX_CAPTURES],
    count: usize,
}

/// The valid ways to read the captures of one phrase.
enum Readings {
    Missing,
    Unique(Binding),
    Ambiguous,
}

/// Reads the target and the typed values of `phrase` from the words of the line.
fn bind<T>(
    text: &str,
    words: &Words,
    target: Option<TargetSpan>,
    phrase: &PhraseRef<'_>,
    phrases: &impl Phrases<T>,
    remaining: &mut usize,
) -> Readings {
    if phrase.has_target() != target.is_some() {
        return Readings::Missing;
    }
    let mut search = Search {
        kind: PhantomData,
        text,
        words,
        phrase,
        phrases,
        target,
        ranges: [(0, 0); MAX_CAPTURES],
        consumed: [(0, 0); MAX_CAPTURES],
        readings: Readings::Missing,
        remaining,
    };
    search.walk(0, 0);
    search.readings
}

/// A depth-first search over the places each capture can take in the line.
struct Search<'s, T, P> {
    kind: PhantomData<fn() -> T>,
    text: &'s str,
    words: &'s Words,
    phrase: &'s PhraseRef<'s>,
    phrases: &'s P,
    target: Option<(usize, usize)>,
    /// The value range of each capture so far, in capture order.
    ranges: [(usize, usize); MAX_CAPTURES],
    /// The range each capture covers, including attached literals on either side.
    consumed: [(usize, usize); MAX_CAPTURES],
    readings: Readings,
    remaining: &'s mut usize,
}

impl<T, P: Phrases<T>> Search<'_, T, P> {
    /// Places capture `index`, which may begin at `cursor` or later. Returns `true` to stop
    /// the search when the line has two readings or the candidate budget is exhausted.
    fn walk(&mut self, index: usize, cursor: usize) -> bool {
        let captures = self.phrase.slots.len();
        if index == captures {
            return self.complete();
        }
        if self.phrase.slots[index] == TARGET_SLOT {
            let (start, end) = self.target.expect("a phrase with a target has one");
            let (before, after) = self.phrase.attached_literals(index);
            let left = &self.text[..start];
            let right = &self.text[end..];
            let trailing = right.trim_start_matches([',', ';', ':', '"', '\'']);
            if start < cursor
                || (!left.is_empty()
                    && !left.ends_with(char::is_whitespace)
                    && (before.is_empty()
                        || !left
                            .get(left.len().saturating_sub(before.len())..)
                            .is_some_and(|s| s.eq_ignore_ascii_case(before))))
                || (!trailing.is_empty()
                    && !trailing.starts_with(char::is_whitespace)
                    && (after.is_empty()
                        || !right
                            .get(..after.len())
                            .is_some_and(|s| s.eq_ignore_ascii_case(after))))
            {
                return false;
            }
            self.ranges[index] = (start, end);
            self.consumed[index] = (start, end);
            return self.walk(index + 1, end);
        }
        // A value stays on its side of the target, the way the phrase orders them.
        let target_before = self.phrase.slots[..index].contains(&TARGET_SLOT);
        let limit = match (self.target, target_before) {
            (Some((start, _)), false) if self.phrase.has_target() => start,
            _ => self.text.len(),
        };
        let before = self.phrase.literals.get(index);
        let after = self.phrase.literals.get(index + 1);
        let prefix = before.rsplit(char::is_whitespace).next().unwrap_or("");
        let unit = after.split(char::is_whitespace).next().unwrap_or("");
        let joined = index > 0 && !prefix.is_empty() && prefix == before;
        // A preceding field already consumed the separator as its unit. A target ends
        // immediately before the separator. Both provide an edge inside a word.
        let shared = joined && self.phrase.slots[index - 1] != TARGET_SLOT;
        let edge = if shared {
            Some(cursor - prefix.len())
        } else {
            joined.then_some(cursor)
        };
        let text = self.text;
        let starts = self.words.as_slice().iter().map(|&(start, _)| start);
        let positions = starts
            .filter(|start| !shared && (cursor..limit).contains(start) && Some(*start) != edge)
            .chain(edge);
        for position in positions {
            let start = position + prefix.len();
            if start >= limit
                || !text
                    .get(position..start)
                    .is_some_and(|written| written.eq_ignore_ascii_case(prefix))
                || text[start..].starts_with(char::is_whitespace)
            {
                continue;
            }
            for end in value_ends(text, start, limit, unit) {
                *self.remaining -= 1;
                if *self.remaining == 0 {
                    return true;
                }
                let field = self.phrase.slots[index];
                if !self
                    .phrases
                    .accepts(self.phrase.action, field, &text[start..end])
                {
                    continue;
                }
                self.ranges[index] = (start, end);
                let consumed = end + unit.len();
                self.consumed[index] = (start - prefix.len(), consumed);
                if self.walk(index + 1, consumed) {
                    return true;
                }
            }
        }
        false
    }

    /// Checks a full placement and records it as a reading.
    fn complete(&mut self) -> bool {
        let captures = self.phrase.slots.len();
        let fields = self
            .phrase
            .slots
            .iter()
            .filter(|slot| **slot != TARGET_SLOT)
            .count();
        let mut ranges = [(0, 0); MAX_CAPTURES];
        let mut texts = [""; MAX_CAPTURES];
        for (capture, &slot) in self.phrase.slots.iter().enumerate().take(captures) {
            if slot != TARGET_SLOT {
                let suffix = self.phrase.literals.get(capture + 1);
                let next = self.phrase.slots.get(capture + 1);
                let limit = next.map_or(self.text.len(), |_| self.ranges[capture + 1].0);
                let tail = &self.text[self.ranges[capture].1..limit];
                if !value_suffix_matches(suffix, tail) {
                    return false;
                }
                ranges[slot] = self.ranges[capture];
                texts[slot] = &self.text[self.ranges[capture].0..self.ranges[capture].1];
            }
        }
        if self
            .phrases
            .build(self.phrase.action, &texts[..fields])
            .is_none()
        {
            return false;
        }
        if !(0..=captures).all(|index| self.literal_arguments_match(index, fields)) {
            return false;
        }
        if (0..=captures).any(|gap| self.has_extra_value(gap, &texts[..fields])) {
            self.readings = Readings::Ambiguous;
            return true;
        }
        if !matches!(self.readings, Readings::Missing) {
            self.readings = Readings::Ambiguous;
            return true;
        }
        self.readings = Readings::Unique(Binding {
            target: self.target,
            fields: ranges,
            count: fields,
        });
        false
    }

    /// Returns the literal between captures, excluding text consumed with a field.
    fn gap_literal(&self, index: usize) -> &str {
        let mut literal = self.phrase.literals.get(index);
        if index > 0 && self.phrase.slots[index - 1] != TARGET_SLOT {
            literal = literal.trim_start_matches(|ch: char| !ch.is_whitespace());
        }
        if self
            .phrase
            .slots
            .get(index)
            .is_some_and(|&slot| slot != TARGET_SLOT)
        {
            literal = literal.trim_end_matches(|ch: char| !ch.is_whitespace());
        }
        literal
    }

    /// Tests spare text in this gap against every field of the action.
    fn has_extra_value(&mut self, index: usize, fields: &[&str]) -> bool {
        let start = index
            .checked_sub(1)
            .map_or(0, |previous| self.consumed[previous].1);
        let end = self.consumed[..self.phrase.slots.len()]
            .get(index)
            .map_or(self.text.len(), |range| range.0);
        if fields.is_empty() || start >= end {
            return false;
        }
        let gap = start..end;
        let mut literal_words = [false; MAX_WORDS];
        let words = self.words.as_slice();
        for literal in self.gap_literal(index).split_whitespace() {
            if let Some(word) = words.iter().enumerate().position(|(word, &(left, right))| {
                !literal_words[word]
                    && left >= start
                    && right <= end
                    && literal.eq_ignore_ascii_case(&self.text[left..right])
            }) {
                literal_words[word] = true;
            }
        }
        for alias in (0..self.phrases.count()).map(|index| self.phrases.phrase(index)) {
            if alias.action != self.phrase.action {
                continue;
            }
            for (capture, &slot) in alias.slots.iter().enumerate() {
                if slot != TARGET_SLOT
                    && self.extra_fields(&gap, &literal_words, &alias, capture..=capture, fields)
                {
                    return true;
                }
            }
            let mut first = 0;
            while first < alias.slots.len() {
                let mut last = first;
                while alias.slots[last] != TARGET_SLOT
                    && alias
                        .slots
                        .get(last + 1)
                        .is_some_and(|&slot| slot != TARGET_SLOT)
                    && !alias.literals.get(last + 1).contains(char::is_whitespace)
                {
                    last += 1;
                }
                if first < last
                    && self.extra_fields(&gap, &literal_words, &alias, first..=last, fields)
                {
                    return true;
                }
                first = last + 1;
            }
        }
        false
    }

    /// Checks spare whole-word spans against a field or a group of joined fields.
    fn extra_fields(
        &mut self,
        gap: &core::ops::Range<usize>,
        literal_words: &[bool; MAX_WORDS],
        phrase: &PhraseRef<'_>,
        captures: core::ops::RangeInclusive<usize>,
        fields: &[&str],
    ) -> bool {
        let first = *captures.start();
        let last = *captures.end();
        let slots = &phrase.slots[captures];
        let mut delimiters = [""; MAX_CAPTURES + 1];
        delimiters[0] = phrase.attached_literals(first).0;
        for (offset, delimiter) in delimiters[1..slots.len()].iter_mut().enumerate() {
            *delimiter = phrase.literals.get(first + offset + 1);
        }
        delimiters[slots.len()] = phrase.attached_literals(last).1;
        let mut alternative = [""; MAX_CAPTURES];
        alternative[..fields.len()].copy_from_slice(fields);
        let words = self.words.as_slice();
        for (word, &(left, _)) in words.iter().enumerate() {
            if !gap.contains(&left) {
                continue;
            }
            for (offset, &(_, right)) in words[word..]
                .iter()
                .take(MAX_VALUE_WORDS * slots.len())
                .enumerate()
            {
                if right > gap.end || literal_words[word + offset] {
                    break;
                }
                let span = &self.text[left..right];
                for written in value_variants(span) {
                    let found = split(written, &delimiters[..=slots.len()], |index, value| {
                        *self.remaining = self.remaining.saturating_sub(1);
                        if *self.remaining == 0
                            || value.split_whitespace().nth(MAX_VALUE_WORDS).is_some()
                        {
                            return CaptureMatch::Reject;
                        }
                        let slot = slots[index];
                        alternative[slot] = value;
                        if index + 1 < slots.len() {
                            return if self.phrases.accepts(phrase.action, slot, value) {
                                CaptureMatch::Accept
                            } else {
                                CaptureMatch::Reject
                            };
                        }
                        if self
                            .phrases
                            .build(phrase.action, &alternative[..fields.len()])
                            .is_some()
                        {
                            CaptureMatch::Ambiguous
                        } else {
                            CaptureMatch::Reject
                        }
                    });
                    if found || *self.remaining == 0 {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Checks the arguments left between two placed captures against their literal.
    fn literal_arguments_match(&self, index: usize, fields: usize) -> bool {
        let start = if index == 0 {
            0
        } else {
            self.consumed[index - 1].1
        };
        let end = self.consumed[..self.phrase.slots.len()]
            .get(index)
            .map_or(self.text.len(), |range| range.0);
        // Neighboring fields can share an attached separator already consumed by both.
        let gap = &self.text[start.min(end)..end];
        let literal = self.gap_literal(index);
        let numbers = |word: &&str| looks_numeric(word);
        if gap
            .split_whitespace()
            .filter(numbers)
            .ne(literal.split_whitespace().filter(numbers))
        {
            return false;
        }
        if fields == 0 {
            return true;
        }
        // A spare value may use a unit from another spelling of this action.
        for alias in (0..self.phrases.count()).map(|index| self.phrases.phrase(index)) {
            if alias.action != self.phrase.action {
                continue;
            }
            for (capture, &slot) in alias.slots.iter().enumerate() {
                if slot == TARGET_SLOT {
                    continue;
                }
                let suffix = alias.literals.get(capture + 1);
                if has_spare_unit(gap, literal, suffix) {
                    return false;
                }
            }
        }
        true
    }
}

/// Yields possible value ends as the search requests them, including the final word.
fn value_ends<'a>(
    text: &'a str,
    start: usize,
    limit: usize,
    unit: &'a str,
) -> impl Iterator<Item = usize> + 'a {
    let mut word_count = 0;
    let mut in_word = false;
    text[start..limit]
        .char_indices()
        .map(move |(offset, ch)| (start + offset, !ch.is_whitespace()))
        .chain(core::iter::once((limit, false)))
        .map_while(move |(position, word)| {
            let previous = core::mem::replace(&mut in_word, word);
            if word && !previous {
                word_count += 1;
                if word_count > MAX_VALUE_WORDS {
                    return None;
                }
            }
            let boundary = if unit.is_empty() {
                !word
            } else {
                word && text[position..limit]
                    .get(..unit.len())
                    .is_some_and(|written| written.eq_ignore_ascii_case(unit))
            };
            Some((previous && boundary).then_some(position))
        })
        .flatten()
}

/// Checks the literal following a value against the space before the next capture.
fn value_suffix_matches(suffix: &str, tail: &str) -> bool {
    if suffix.trim().is_empty() {
        return true;
    }
    let mut rest = tail;
    for (index, word) in suffix.split_whitespace().enumerate() {
        if index > 0 || suffix.starts_with(char::is_whitespace) {
            let trimmed = rest.trim_start();
            if trimmed.len() == rest.len() {
                return false;
            }
            rest = trimmed;
        }
        let Some((written, after)) = rest.split_at_checked(word.len()) else {
            return false;
        };
        if !written.eq_ignore_ascii_case(word) {
            return false;
        }
        rest = after;
    }
    rest.is_empty() || rest.starts_with(char::is_whitespace)
}

/// Checks whether the gap contains more field units than its literal accounts for.
fn has_spare_unit(gap: &str, literal: &str, suffix: &str) -> bool {
    let Some(unit) = suffix.split_whitespace().next() else {
        return false;
    };
    if suffix.starts_with(char::is_whitespace) {
        let expected = literal
            .split_whitespace()
            .filter(|word| word.eq_ignore_ascii_case(unit))
            .count();
        return gap
            .split_whitespace()
            .filter(|word| value_variants(word).any(|written| written.eq_ignore_ascii_case(unit)))
            .nth(expected)
            .is_some();
    }
    gap.split_whitespace().any(|word| {
        carries_unit(word, unit)
            && !literal
                .split_whitespace()
                .any(|known| known.eq_ignore_ascii_case(word))
    })
}

/// Recognizes an extra value by its attached unit even when its field rejects the text.
fn carries_unit(word: &str, unit: &str) -> bool {
    if unit.is_empty() {
        return false;
    }
    for written in value_variants(word) {
        if written.len() > unit.len()
            && let Some((value, ending)) = written.split_at_checked(written.len() - unit.len())
            && ending.eq_ignore_ascii_case(unit)
            // Ordinary command words may end in a letter unit, such as the s in "perhaps".
            && (!unit.starts_with(char::is_alphanumeric) || value.bytes().any(|byte| byte.is_ascii_digit()))
        {
            return true;
        }
    }
    false
}

/// Yields the written value and variants without outer wrappers or trailing punctuation.
fn value_variants(span: &str) -> impl Iterator<Item = &str> {
    core::iter::successors(Some(span), |span| {
        span.strip_suffix([
            ',', ';', ':', '.', '!', '?', ')', ']', '}', '"', '\'', '”', '’',
        ])
    })
    .flat_map(unwrapped_variants)
}

/// Yields the written span, then the contents of each matching pair of quotes or brackets.
fn unwrapped_variants(span: &str) -> impl Iterator<Item = &str> {
    core::iter::successors(Some(span), |span| {
        let open = span.chars().next()?;
        let close = match open {
            '"' | '\'' => open,
            '(' => ')',
            '[' => ']',
            '{' => '}',
            '“' => '”',
            '‘' => '’',
            _ => return None,
        };
        span.strip_prefix(open)?.strip_suffix(close)
    })
}

/// Tells whether a word is a number such as `7`, `-1`, `0.5`, or `75%`.
fn looks_numeric(word: &str) -> bool {
    let word = word
        .trim_end_matches(|ch: char| !ch.is_alphanumeric())
        .trim_start_matches(|ch: char| !ch.is_alphanumeric() && ch != '.');
    let mantissa = match word.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => {
            let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return false;
            }
            mantissa
        }
        None => word,
    };
    let mut parts = mantissa.splitn(2, '.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next();
    (!whole.is_empty() || fraction.is_some_and(|digits| !digits.is_empty()))
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
}
