//! The extractor: scores the sentences of search hits and selects verbatim evidence.

use alloc::vec::Vec;
use core::ops::Range;

use esp_agent_model::{Embedder, Scratch, cosine_similarity};
use esp_agent_ranking::_private::tokens;
use esp_agent_retrieval::TextHit;

use crate::context::{Expansion, expand};
use crate::evidence::{Evidence, EvidenceSpan, Omitted, SpanContext};
use crate::sentences::{sentences, sentences_from};
use crate::settings::{EvidenceError, EvidenceLimits, EvidencePolicy, ExtractorLimits};

/// Extracts short, verbatim evidence from the hits of a search.
///
/// An extractor holds a copy of the embedder it scores with, an [`EvidencePolicy`] that says
/// what counts as evidence, and the [`ExtractorLimits`] that bound its work. It keeps no
/// state between calls and borrows nothing, so one value serves any number of corpora that
/// were built from the same embedder.
///
/// Search with the filters, hints, and ranking of your choice, then pass the hits to
/// [`extract`](Self::extract). The extractor reads the hits, never the corpus.
#[derive(Debug, Clone, Copy)]
pub struct EvidenceExtractor {
    embedder: Embedder,
    policy: EvidencePolicy,
    limits: ExtractorLimits,
}

/// A scored sentence of one candidate.
#[derive(Debug, Clone)]
struct Scored {
    /// The position of the hit in the candidates.
    hit: usize,
    /// The sentence range with trailing whitespace.
    range: Range<usize>,
    /// The cosine similarity between the query and the sentence.
    score: f32,
    /// The score plus the identifier boost, which orders the sentences.
    rank: f32,
}

/// One selected sentence and the context it needs before merging with neighboring spans.
struct Dependency {
    hit: usize,
    selected: Range<usize>,
    range: Range<usize>,
    unreliable: bool,
}

/// A span in progress: its range still holds trailing whitespace.
#[derive(Debug, Clone)]
struct Working {
    hit: usize,
    range: Range<usize>,
    score: f32,
    context: SpanContext,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    Primary,
    Fallback,
    Done,
}

#[derive(Debug, Clone, Copy)]
struct Candidate<'a, 'c> {
    span: &'a Working,
    text: &'c str,
    selection: Selection,
}

impl Candidate<'_, '_> {
    /// Checks for the same excerpt in another hit, ignoring its boundary whitespace.
    fn equivalent(self, other: Self) -> bool {
        self.span.hit != other.span.hit && self.text.trim() == other.text.trim()
    }

    /// Checks whether the other hit's excerpt is a strict, sentence-aligned subset.
    fn contains(self, other: Self) -> bool {
        let excerpt = other.text.trim();
        self.span.hit != other.span.hit
            && self.text.trim().len() > excerpt.len()
            && sentence_matches(self.text, excerpt).next().is_some()
    }
}

impl EvidenceExtractor {
    /// Creates an extractor that scores with `embedder`, the default [`EvidencePolicy`], and
    /// the default [`ExtractorLimits`].
    #[must_use]
    pub fn new(embedder: &Embedder) -> Self {
        let mut embedder = *embedder;
        embedder.config_mut().normalize = true;
        Self {
            embedder,
            policy: EvidencePolicy::DEFAULT,
            limits: ExtractorLimits::DEFAULT,
        }
    }

    /// Creates an extractor with its own policy and limits.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceError::InvalidPolicy`] when the threshold is not a finite number
    /// between `-1.0` and `1.0` or the identifier weight is negative or not finite, and
    /// [`EvidenceError::InvalidLimits`] when a limit is zero.
    pub fn with_settings(
        embedder: &Embedder,
        policy: EvidencePolicy,
        limits: ExtractorLimits,
    ) -> Result<Self, EvidenceError> {
        policy.validate()?;
        limits.validate()?;
        Ok(Self {
            policy,
            limits,
            ..Self::new(embedder)
        })
    }

    /// Returns the policy of this extractor.
    #[must_use]
    pub const fn policy(&self) -> &EvidencePolicy {
        &self.policy
    }

    /// Returns the limits on the work of this extractor.
    #[must_use]
    pub const fn limits(&self) -> &ExtractorLimits {
        &self.limits
    }

    /// Extracts the evidence that `candidates` hold for `query`.
    ///
    /// The query is embedded once. Each candidate is split into sentences, and each sentence
    /// is scored by its cosine similarity with the query. The sentences at or above the
    /// threshold of the policy become spans, best first, ties in the order of the candidates
    /// and then of the text. Sentences that touch in one candidate merge into one span, and
    /// identical spans from different hits are returned once. When a longer span does not fit
    /// `limits`, an independently selected, complete duplicate may fit instead, but it must not
    /// lose context that governs it. No span is ever cut.
    ///
    /// Every span is a contiguous slice of one candidate. An empty result is an abstention,
    /// and [`Evidence::omitted`] tells what the limits left out.
    ///
    /// Pass source units that keep instructions with their governing conditions and warnings.
    /// The extractor reads only the hit text; its payload is opaque. It cannot detect an
    /// omitted prerequisite when the instruction at a passage boundary appears self-contained.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceError::InvalidLimits`] when a limit is zero. The limits are checked
    /// before the candidates are read.
    pub fn extract<'c, T>(
        &self,
        query: &str,
        candidates: &[TextHit<'c, T>],
        limits: EvidenceLimits,
    ) -> Result<Evidence<'c, T>, EvidenceError> {
        limits.validate()?;
        let mut omitted = Omitted::default();
        let read = candidates.len().min(self.limits.max_candidates);
        omitted.candidates = candidates.len() - read;
        let hits = &candidates[..read];

        let mut scored = self.score(query, hits, &mut omitted);
        scored.retain(|sentence| sentence.score >= self.policy.min_similarity);
        scored.sort_by(|a, b| {
            b.rank
                .total_cmp(&a.rank)
                .then(a.hit.cmp(&b.hit))
                .then(a.range.start.cmp(&b.range.start))
        });

        let mut working: Vec<Working> = Vec::new();
        let mut dependencies = Vec::new();
        for sentence in scored {
            let text = hits[sentence.hit].text;
            let (range, context) = match expand(
                text,
                sentence.range.clone(),
                &self.policy.cues,
                self.limits.max_context_sentences,
            ) {
                Expansion::Span(range, context) => (range, Some(context)),
                Expansion::Unreliable(range) => {
                    omitted.unreliable += 1;
                    (range, None)
                }
            };
            if range != sentence.range || context.is_none() {
                dependencies.push(Dependency {
                    hit: sentence.hit,
                    selected: sentence.range.start
                        ..sentence.range.start + text[sentence.range.clone()].trim_end().len(),
                    range: range.start..range.start + text[range.clone()].trim_end().len(),
                    unreliable: context.is_none(),
                });
            }
            let Some(context) = context else {
                continue;
            };
            insert(
                &mut working,
                text.len(),
                Working {
                    hit: sentence.hit,
                    range,
                    score: sentence.rank,
                    context,
                },
            );
        }

        working.sort_unstable_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(a.hit.cmp(&b.hit))
                .then(a.range.start.cmp(&b.range.start))
        });
        dependencies.sort_unstable_by_key(|dependency| (dependency.hit, dependency.selected.start));
        let mut pending = Vec::new();
        for span in &working {
            let text = trimmed(hits, span);
            let excerpt = text.trim();
            // Only context covering this exact occurrence counts, not context for a repetition.
            let has_local_context = |matched: Range<usize>| {
                let start = span.range.start + matched.start;
                let end = span.range.start + matched.end;
                dependencies
                    .binary_search_by_key(&(span.hit, start), |local| {
                        (local.hit, local.selected.start)
                    })
                    .is_ok_and(|position| {
                        let local = &dependencies[position];
                        !local.unreliable
                            && local.selected.end == end
                            && span.range.start <= local.range.start
                            && local.range.end <= span.range.end
                    })
            };
            if dependencies.iter().any(|dependency| {
                if span.hit == dependency.hit {
                    return false;
                }
                let source = hits[dependency.hit].text;
                let required = source[dependency.range.clone()].trim();
                let selected = source[dependency.selected.clone()].trim_start();
                (dependency.unreliable
                    && required.len() > excerpt.len()
                    && sentence_matches(required, excerpt).next().is_some())
                    || drops_context(text, selected, required, |matched| {
                        !dependency.unreliable && has_local_context(matched)
                    })
            }) {
                continue;
            }
            let mut contained = false;
            let mut suppressed = false;
            'duplicates: for other in &working {
                if other.hit == span.hit {
                    continue;
                }
                let longer = trimmed(hits, other);
                if longer.trim().len() <= excerpt.len() {
                    continue;
                }
                for matched in sentence_matches(longer, excerpt) {
                    contained = true;
                    let start = other.range.start + matched.start;
                    let end = other.range.start + matched.end;
                    if dependencies.iter().any(|dependency| {
                        let required = &dependency.range;
                        dependency.hit == other.hit
                            && !dependency.unreliable
                            && required.start < end
                            && start < required.end
                            && (required.start < start || end < required.end)
                    }) {
                        suppressed = true;
                        break 'duplicates;
                    }
                }
            }
            if suppressed {
                continue;
            }
            pending.push(Candidate {
                span,
                text,
                selection: if contained {
                    Selection::Fallback
                } else {
                    Selection::Primary
                },
            });
        }

        let spans = select(hits, &mut pending, limits, &mut omitted);
        Ok(Evidence { spans, omitted })
    }

    /// Scores the sentences of `hits` against `query`, at most
    /// [`ExtractorLimits::max_sentences`] of them, and counts the rest in `omitted`.
    fn score<T>(&self, query: &str, hits: &[TextHit<'_, T>], omitted: &mut Omitted) -> Vec<Scored> {
        let weight = self.policy.identifier_weight;
        let embedded = self.embedder.embed(query);
        if embedded.iter().all(|&x| x == 0.0) {
            return Vec::new();
        }
        let identifiers = if weight > 0.0 {
            identifiers(query)
        } else {
            Vec::new()
        };
        let mut scratch = Scratch::new();
        let mut vector = alloc::vec![0.0; self.embedder.dim()];
        let mut scored = Vec::new();
        let mut remaining = self.limits.max_sentences;
        for (position, hit) in hits.iter().enumerate() {
            for range in sentences(hit.text) {
                let text = &hit.text[range.clone()];
                if text.trim().is_empty() {
                    continue;
                }
                if remaining == 0 {
                    omitted.sentences += 1;
                    continue;
                }
                remaining -= 1;
                self.embedder.embed_with(text, &mut scratch, &mut vector);
                if vector.iter().all(|&x| x == 0.0) {
                    continue;
                }
                let score = cosine_similarity(&embedded, &vector);
                let boost = weight * matched(&identifiers, text);
                scored.push(Scored {
                    hit: position,
                    range,
                    score,
                    rank: score + boost,
                });
            }
        }
        scored
    }
}

/// Budgets primary spans and released fallbacks with the same rank order.
fn select<'c, T>(
    hits: &[TextHit<'c, T>],
    pending: &mut [Candidate<'_, 'c>],
    limits: EvidenceLimits,
    omitted: &mut Omitted,
) -> Vec<EvidenceSpan<'c, T>> {
    let mut bytes_left = limits.max_total_bytes;
    let mut spans = Vec::new();
    while spans.len() < limits.max_spans {
        let Some(position) = pending.iter().position(|&candidate| {
            candidate.selection == Selection::Primary
                || (candidate.selection == Selection::Fallback
                    && candidate.text.len() <= bytes_left
                    // A fitting longer span still owns the excerpt, even if it is a fallback.
                    && !pending.iter().any(|&other| {
                        other.selection != Selection::Done
                            && other.text.len() <= bytes_left
                            && other.contains(candidate)
                    }))
        }) else {
            break;
        };
        let candidate = pending[position];
        pending[position].selection = Selection::Done;
        if candidate.text.len() > bytes_left {
            // A fitting alternate keeps its own rank. Count a byte omission only if
            // no equivalent quote can still fit.
            if !pending.iter().any(|&other| {
                other.selection != Selection::Done
                    && other.text.len() <= bytes_left
                    && candidate.equivalent(other)
            }) {
                omitted.bytes += 1;
                finish_equivalents(pending, candidate);
            }
            continue;
        }
        bytes_left -= candidate.text.len();
        spans.push(output_span(hits, candidate.span, candidate.text));
        finish_equivalents(pending, candidate);
        for position in 0..pending.len() {
            let other = pending[position];
            if candidate.selection == Selection::Fallback
                && other.selection == Selection::Primary
                && other.contains(candidate)
            {
                // This representative was already too large when its fallback became eligible.
                omitted.bytes += 1;
                pending[position].selection = Selection::Done;
                finish_equivalents(pending, other);
            } else if other.selection == Selection::Fallback && candidate.contains(other) {
                pending[position].selection = Selection::Done;
            }
        }
    }
    for position in 0..pending.len() {
        let candidate = pending[position];
        if candidate.selection == Selection::Primary {
            omitted.spans += 1;
            finish_equivalents(pending, candidate);
        }
    }
    spans.sort_unstable_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.hit.cmp(&b.hit))
            .then(a.range.start.cmp(&b.range.start))
    });
    spans
}

/// Retires copies in other hits once their excerpt is selected or counted as omitted.
fn finish_equivalents(pending: &mut [Candidate<'_, '_>], candidate: Candidate<'_, '_>) {
    for other in pending
        .iter_mut()
        .filter(|other| candidate.equivalent(**other))
    {
        other.selection = Selection::Done;
    }
}

/// Adds `span` to `spans`, merging only ranges from the same hit.
///
/// A span that touches or overlaps spans of the same hit merges with them into the one that
/// comes first, with the best score and the most context.
fn insert(spans: &mut Vec<Working>, hit_len: usize, span: Working) {
    let touching: Vec<usize> = spans
        .iter()
        .enumerate()
        .filter(|(_, other)| {
            other.hit == span.hit
                && other.range.start <= span.range.end
                && span.range.start <= other.range.end
        })
        .map(|(position, _)| position)
        .collect();
    let Some((&first, rest)) = touching.split_first() else {
        spans.push(span);
        return;
    };
    let mut merged = span;
    for &position in &touching {
        let other = &spans[position];
        if merged.range != other.range {
            merged.context = merged.context.max(SpanContext::Expanded);
        }
        merged.range =
            merged.range.start.min(other.range.start)..merged.range.end.max(other.range.end);
        merged.score = merged.score.max(other.score);
        merged.context = merged.context.max(other.context);
    }
    if merged.range == (0..hit_len) {
        merged.context = SpanContext::Passage;
    }
    spans[first] = merged;
    for &position in rest.iter().rev() {
        spans.remove(position);
    }
}

/// Returns the text of `span` without its trailing whitespace.
fn trimmed<'c, T>(hits: &[TextHit<'c, T>], span: &Working) -> &'c str {
    hits[span.hit].text[span.range.clone()].trim_end()
}

/// Builds an output span that traces the unmodified slice `text` to its source.
fn output_span<'c, T>(
    hits: &[TextHit<'c, T>],
    span: &Working,
    text: &'c str,
) -> EvidenceSpan<'c, T> {
    let hit = &hits[span.hit];
    EvidenceSpan {
        text,
        range: span.range.start..span.range.start + text.len(),
        hit: span.hit,
        index: hit.index,
        payload: hit.payload,
        score: span.score,
        context: span.context,
    }
}

/// Checks for repeated occurrences lacking both the foreign context and their own local context.
fn drops_context(
    text: &str,
    selected: &str,
    required: &str,
    has_local_context: impl Fn(Range<usize>) -> bool,
) -> bool {
    let mut complete = sentence_matches(text, required).peekable();
    sentence_matches(text, selected).any(|matched| {
        while complete.peek().is_some_and(|whole| whole.end < matched.end) {
            complete.next();
        }
        complete
            .peek()
            .is_none_or(|whole| whole.start > matched.start)
            && !has_local_context(matched)
    })
}

/// Finds the sentence-aligned ranges in `text` matching the trimmed `excerpt`.
fn sentence_matches<'a>(
    text: &'a str,
    excerpt: &'a str,
) -> impl Iterator<Item = Range<usize>> + 'a {
    sentences(text).filter_map(move |range| {
        let tail = &text[range.start..];
        let rest = tail.trim_start().strip_prefix(excerpt)?;
        // Keep the original sentence start and count the leading whitespace in the end offset.
        let end = text.len() - rest.len();
        sentences_from(text, range.start)
            .map(|sentence| sentence.start + text[sentence].trim_end().len())
            .take_while(|&boundary| boundary <= end)
            .any(|boundary| boundary == end)
            .then_some(range.start..end)
    })
}

/// Returns the distinct tokens of `query` that hold an ASCII digit, ignoring case.
fn identifiers(query: &str) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    for token in identifier_tokens(query).filter(|token| token.bytes().any(|b| b.is_ascii_digit()))
    {
        if !found.iter().any(|other| same_identifier(token, other)) {
            found.push(token);
        }
    }
    found
}

/// Returns the share of `identifiers` that `sentence` repeats, or `0.0` without identifiers.
fn matched(identifiers: &[&str], sentence: &str) -> f32 {
    if identifiers.is_empty() {
        return 0.0;
    }
    let found = identifiers
        .iter()
        .filter(|identifier| {
            identifier_tokens(sentence).any(|token| same_identifier(token, identifier))
        })
        .count();
    found as f32 / identifiers.len() as f32
}

/// Keeps internal hyphens and yields only whole tokens within the byte limit.
fn identifier_tokens(text: &str) -> impl Iterator<Item = &str> {
    const MAX_BYTES: usize = 1024;
    let cutoff = text.floor_char_boundary(MAX_BYTES);
    // Read at most two more characters to resolve a trailing decimal separator or hyphen.
    let end = text[cutoff..]
        .char_indices()
        .nth(2)
        .map_or(text.len(), |(i, _)| cutoff + i);
    let mut parts = tokens(&text[..end]).peekable();
    let offset = |part: &str| part.as_ptr().addr() - text.as_ptr().addr();
    core::iter::from_fn(move || {
        let first = parts.next()?;
        let start = offset(first);
        let mut end = start + first.len();
        // BM25 splits at hyphens; rejoin adjacent parts only for evidence matching.
        while let Some(&next) = parts.peek()
            && &text[end..offset(next)] == "-"
        {
            end = offset(next) + next.len();
            parts.next();
        }
        Some(start..end)
    })
    .take_while(move |range| range.end <= cutoff)
    .map(|range| &text[range])
}

/// Compares two identifiers case-insensitively without allocating folded copies.
fn same_identifier(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}
