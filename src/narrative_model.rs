//! Optional neural person mentions, coreference and quotation speakers from a
//! local `narrative_multitask_v1` export (entity, nominal-mention, antecedent
//! and speaker heads over one encoder).
//!
//! [`NarrativeModel::analyze`] runs two encoder passes per text: the first
//! collects proper and nominal person mentions from the token heads, the second
//! scores antecedents over those mentions plus third-person pronouns and scores
//! a speaker for every quotation. Antecedent links are decoded greedily inside
//! each window, clusters sharing an identical proper-name surface merge across
//! windows, and a final pass runs the antecedent head over the distinct proper
//! surfaces so aliases of one character ("Elizabeth", "Miss Bennet") merge.

#[cfg(feature = "model")]
mod manifest;
#[cfg(feature = "model")]
mod runtime;
#[cfg(feature = "model")]
mod window;

#[cfg(feature = "model")]
pub(crate) use manifest::{is_digest, sha256_hex};
#[cfg(feature = "model")]
pub use manifest::{NarrativeManifest, DEFAULT_WINDOW_TOKENS};
#[cfg(feature = "model")]
pub(crate) use runtime::read_file;
#[cfg(feature = "model")]
pub use runtime::NarrativeModel;

use std::collections::HashMap;

/// Why a narrative-model call produced no result. `code` is a stable,
/// machine-readable reason; callers report the result as unassessed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct NarrativeModelError {
    pub kind: NarrativeFailureKind,
    pub code: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[non_exhaustive]
pub enum NarrativeFailureKind {
    /// No model, or a missing artifact file.
    Unavailable,
    /// The artifacts do not match the manifest or the supported profile.
    Incompatible,
    /// The request exceeded a limit or the runtime failed.
    Execution,
}

impl NarrativeModelError {
    pub fn unavailable(code: &str) -> Self {
        Self {
            kind: NarrativeFailureKind::Unavailable,
            code: code.into(),
        }
    }
    pub fn incompatible(code: &str) -> Self {
        Self {
            kind: NarrativeFailureKind::Incompatible,
            code: code.into(),
        }
    }
    pub fn execution(code: &str) -> Self {
        Self {
            kind: NarrativeFailureKind::Execution,
            code: code.into(),
        }
    }
}

impl std::fmt::Display for NarrativeModelError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.code)
    }
}

impl std::error::Error for NarrativeModelError {}

/// Mentions or quotations one window may carry; the pair matrices are quadratic in it.
pub const WINDOW_SPAN_LIMIT: usize = 512;

/// `(text, label, start, end)` for one entity-head span.
pub type EntitySpan = (String, String, usize, usize);

/// One decoded window. Windows advance by half a window, so consecutive
/// windows overlap and a mention may appear in two.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NarrativeWindow {
    /// Byte range the window's tokens cover; starts are non-decreasing.
    pub start: usize,
    pub end: usize,
    pub entities: Vec<EntitySpan>,
    /// Nominal person-mention byte spans ("her mother").
    pub nominals: Vec<(usize, usize)>,
    /// Indices into the request's mentions whose tokens lie inside this window, ascending.
    pub mentions: Vec<usize>,
    /// Indices into the request's quotes whose tokens lie inside this window, ascending.
    pub quotes: Vec<usize>,
    /// `antecedents[i][0]` scores "no antecedent" (always 0); `antecedents[i][j + 1]`
    /// scores window mention `j` as the antecedent of window mention `i` (`j < i`).
    pub antecedents: Vec<Vec<f32>>,
    /// `speakers[q][0]` scores "speaker outside the window"; `speakers[q][j + 1]`
    /// scores window mention `j` as the speaker of window quote `q`.
    pub speakers: Vec<Vec<f32>>,
}

pub use crate::error::TEXT_LIMIT;
#[cfg(feature = "model")]
pub(crate) const MANIFEST_BYTES_LIMIT: usize = 16 * 1024;
#[cfg(feature = "model")]
pub(crate) const MODEL_BYTES_LIMIT: usize = 1024 * 1024 * 1024;
#[cfg(feature = "model")]
pub(crate) const TOKENIZER_BYTES_LIMIT: usize = 64 * 1024 * 1024;

#[cfg(feature = "model")]
pub(crate) fn valid_artifact_lengths(model: usize, tokenizer: usize) -> bool {
    model > 0 && model <= MODEL_BYTES_LIMIT && tokenizer > 0 && tokenizer <= TOKENIZER_BYTES_LIMIT
}

/// Most mention candidates or quotations one call accepts: one per eight bytes
/// of a maximal text.
pub const SPAN_LIMIT: usize = TEXT_LIMIT / 8;
/// Probability the alias pass needs before two proper surfaces merge into one
/// character; below it the surfaces stay separate clusters.
pub const ALIAS_MIN_CONFIDENCE: f64 = 0.5;

type Failure = NarrativeModelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum NarrativeMentionKind {
    Proper,
    Nominal,
    Pronoun,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NarrativeMention {
    pub start: usize,
    pub end: usize,
    pub kind: NarrativeMentionKind,
    /// Index into [`NarrativeAnalysis::cluster_names`].
    pub cluster: usize,
    /// The mention the model linked this one to, if any.
    pub antecedent: Option<usize>,
    /// Softmax probability of the chosen antecedent (or of "no antecedent").
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NarrativeQuote {
    pub start: usize,
    pub end: usize,
    /// Index into [`NarrativeAnalysis::mentions`] of the chosen speaker mention.
    pub speaker: Option<usize>,
    /// Softmax probability of the model's choice: its speaker, or "speaker
    /// outside the window" when `speaker_source` is `Model`. It is `0.0` when
    /// the quotation fell in no window and was never scored, including when a
    /// fallback rule later supplied the speaker; the fallback rules carry no
    /// probability.
    pub confidence: f64,
    pub speaker_source: SpeakerSource,
}

/// How a quotation's speaker was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[non_exhaustive]
pub enum SpeakerSource {
    /// The attribution head scored the quotation in at least one window; the
    /// speaker may be `None` when the head chose "outside the window".
    Model,
    /// The quotation lies in no model window (it is longer than the window,
    /// or straddles every window boundary) and was never scored. It has no
    /// speaker and confidence `0.0` unless a fallback rule below supplies one.
    Unscored,
    /// The previous quotation, joined to this one by a short unpunctuated tag
    /// (`"Yes," she said, "now."`).
    Continued,
    /// The quotation two back, in an exchange between two speakers.
    Alternated,
    /// The nearest preceding character mention outside any quotation.
    Nearest,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NarrativeAnalysis {
    /// Every entity span the entity head produced (all labels), in text order.
    pub entities: Vec<EntitySpan>,
    /// Mention candidates in `(start, end)` order.
    pub mentions: Vec<NarrativeMention>,
    /// One entry per requested quotation, in the caller's order.
    pub quotes: Vec<NarrativeQuote>,
    /// The most frequent proper-name surface of each cluster, else its most
    /// frequent nominal surface; `None` for a cluster of pronouns only.
    pub cluster_names: Vec<Option<String>>,
    pub windows: usize,
}

impl NarrativeAnalysis {
    pub fn mention_name(&self, mention: usize) -> Option<&str> {
        self.cluster_names[self.mentions[mention].cluster].as_deref()
    }

    pub fn speaker_name(&self, quote: usize) -> Option<&str> {
        self.quotes[quote]
            .speaker
            .and_then(|mention| self.mention_name(mention))
    }
}

/// Third-person pronouns scored as mention candidates: the inventory the model
/// was trained to link.
const PRONOUNS: &[&str] = &[
    "he",
    "him",
    "his",
    "she",
    "her",
    "they",
    "them",
    "their",
    "himself",
    "hers",
    "herself",
    "theirs",
    "themselves",
];

fn is_word_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    c.is_alphanumeric()
        || matches!(
            c,
            '\u{300}'..='\u{36f}'
                | '\u{1ab0}'..='\u{1aff}'
                | '\u{1dc0}'..='\u{1dff}'
                | '\u{20d0}'..='\u{20ff}'
                | '\u{fe20}'..='\u{fe2f}'
                | '\u{200c}'
                | '\u{200d}'
                | '\u{203f}'
                | '\u{2040}'
                | '\u{2054}'
                | '\u{fe33}'
                | '\u{fe34}'
                | '\u{fe4d}'..='\u{fe4f}'
                | '\u{ff3f}'
        )
}

/// Byte spans of whole-word, case-insensitive pronoun occurrences in text order.
fn pronoun_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, ch) in text.char_indices().chain([(text.len(), ' ')]) {
        match (is_word_char(ch), start) {
            (true, None) => start = Some(index),
            (false, Some(s)) => {
                let word = &text[s..index];
                if PRONOUNS
                    .iter()
                    .any(|pronoun| word.eq_ignore_ascii_case(pronoun))
                {
                    spans.push((s, index));
                }
                start = None;
            }
            _ => {}
        }
    }
    spans
}

/// Byte spans must be non-empty, on character boundaries, inside `text`, and
/// sorted by `(start, end)`.
pub(crate) fn validate_spans(
    text: &str,
    spans: &[(usize, usize)],
    code: &str,
) -> Result<(), Failure> {
    if spans.len() > SPAN_LIMIT {
        return Err(Failure::execution("narrative_span_limit"));
    }
    let mut previous = (0usize, 0usize);
    for &(start, end) in spans {
        if start >= end
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
            || (start, end) < previous
        {
            return Err(Failure::execution(code));
        }
        previous = (start, end);
    }
    Ok(())
}

fn valid_indices(indices: &[usize], spans: &[(usize, usize)], window: (usize, usize)) -> bool {
    indices.len() <= WINDOW_SPAN_LIMIT
        && indices.windows(2).all(|pair| pair[0] < pair[1])
        && indices.iter().all(|&index| {
            spans
                .get(index)
                .is_some_and(|&(start, end)| start < window.1 && end > window.0)
        })
}

/// Check one pass's windows before decoding them: ranges, entity and nominal
/// spans, request indices, and the shape and finiteness of both score matrices.
fn validate_windows(
    text: &str,
    mentions: &[(usize, usize)],
    quotes: &[(usize, usize)],
    windows: &[NarrativeWindow],
) -> Result<(), Failure> {
    let mut previous_start = 0usize;
    for window in windows {
        if window.start < previous_start
            || window.start > window.end
            || window.end > text.len()
            || !text.is_char_boundary(window.start)
            || !text.is_char_boundary(window.end)
        {
            return Err(Failure::incompatible("narrative_window_range"));
        }
        previous_start = window.start;
        for (surface, label, start, end) in &window.entities {
            if start >= end
                || text.get(*start..*end) != Some(surface.as_str())
                || !matches!(label.as_str(), "MISC" | "PER" | "ORG" | "LOC")
            {
                return Err(Failure::incompatible("ner_invalid_span_or_label"));
            }
        }
        if window.nominals.iter().any(|&(start, end)| {
            start >= end
                || text
                    .get(start..end)
                    .map_or(true, |span| span.trim().is_empty())
        }) {
            return Err(Failure::incompatible("narrative_invalid_nominal_span"));
        }
        let bounds = (window.start, window.end);
        if !valid_indices(&window.mentions, mentions, bounds)
            || !valid_indices(&window.quotes, quotes, bounds)
        {
            return Err(Failure::incompatible("narrative_window_indices"));
        }
        let columns = window.mentions.len() + 1;
        let valid_matrix = |matrix: &[Vec<f32>], rows: usize| {
            matrix.len() == rows
                && matrix
                    .iter()
                    .all(|row| row.len() == columns && row.iter().all(|v| v.is_finite()))
        };
        if !valid_matrix(&window.antecedents, window.mentions.len())
            || !valid_matrix(&window.speakers, window.quotes.len())
        {
            return Err(Failure::incompatible("narrative_matrix_shape"));
        }
    }
    Ok(())
}

/// The analysis [`NarrativeModel::analyze`] performs, over any window source:
/// `run(text, mentions, quotes)` must behave like [`NarrativeModel::windows`].
/// Hosts use it to drive the decoding with a scripted or remote model.
pub fn analyze_with(
    text: &str,
    quotes: &[(usize, usize)],
    mut run: impl FnMut(
        &str,
        &[(usize, usize)],
        &[(usize, usize)],
    ) -> Result<Vec<NarrativeWindow>, Failure>,
) -> Result<NarrativeAnalysis, Failure> {
    let mut order: Vec<usize> = (0..quotes.len()).collect();
    order.sort_by_key(|&index| quotes[index]);
    let sorted_quotes: Vec<_> = order.iter().map(|&index| quotes[index]).collect();
    validate_spans(text, &sorted_quotes, "narrative_quote_spans")?;
    let mut run = |text: &str, mentions: &[(usize, usize)], quotes: &[(usize, usize)]| {
        let windows = run(text, mentions, quotes)?;
        validate_windows(text, mentions, quotes, &windows)?;
        Ok::<_, Failure>(windows)
    };

    let first = run(text, &[], &[])?;
    let mut entities = Vec::new();
    let mut candidates: Vec<(usize, usize, NarrativeMentionKind)> = Vec::new();
    for window in &first {
        for entity in &window.entities {
            if entity.1 == "PER" {
                candidates.push((entity.2, entity.3, NarrativeMentionKind::Proper));
            }
            entities.push(entity.clone());
        }
        candidates.extend(
            window
                .nominals
                .iter()
                .map(|&(start, end)| (start, end, NarrativeMentionKind::Nominal)),
        );
    }
    candidates.extend(
        pronoun_spans(text)
            .into_iter()
            .map(|(start, end)| (start, end, NarrativeMentionKind::Pronoun)),
    );
    candidates.sort_unstable();
    candidates.dedup_by_key(|candidate| (candidate.0, candidate.1));
    if candidates.len() > SPAN_LIMIT {
        return Err(Failure::execution("narrative_span_limit"));
    }
    let spans: Vec<(usize, usize)> = candidates
        .iter()
        .map(|candidate| (candidate.0, candidate.1))
        .collect();
    let second = run(text, &spans, &sorted_quotes)?;

    let mut mentions: Vec<NarrativeMention> = candidates
        .iter()
        .map(|&(start, end, kind)| NarrativeMention {
            start,
            end,
            kind,
            cluster: 0,
            antecedent: None,
            confidence: 1.0,
        })
        .collect();
    let mut quote_results: Vec<NarrativeQuote> = sorted_quotes
        .iter()
        .map(|&(start, end)| NarrativeQuote {
            start,
            end,
            speaker: None,
            confidence: 0.0,
            speaker_source: SpeakerSource::Unscored,
        })
        .collect();
    // Overlapping windows score a mention twice; the decision from the window
    // with more left context wins, and a quote keeps the window it sits most
    // centrally in.
    type Choice = Option<(usize, Option<usize>, f64)>;
    let mut mention_choice: Vec<Choice> = vec![None; mentions.len()];
    let mut quote_choice: Vec<Choice> = vec![None; sorted_quotes.len()];
    for window in &second {
        for (local, &global) in window.mentions.iter().enumerate() {
            let row = &window.antecedents[local];
            let (column, probability) = argmax_probability(&row[..=local], |_| true);
            let context = spans[global].0.saturating_sub(window.start);
            if mention_choice[global].map_or(true, |(best, _, _)| context >= best) {
                let antecedent = (column > 0).then(|| window.mentions[column - 1]);
                mention_choice[global] = Some((context, antecedent, probability));
            }
        }
        for (local, &global) in window.quotes.iter().enumerate() {
            let (quote_start, quote_end) = sorted_quotes[global];
            let outside = |column: usize| {
                let (start, end) = spans[window.mentions[column - 1]];
                !(start >= quote_start && end <= quote_end)
            };
            let (column, probability) = argmax_probability(&window.speakers[local], outside);
            let centrality = quote_start
                .saturating_sub(window.start)
                .min(window.end.saturating_sub(quote_end));
            if quote_choice[global].map_or(true, |(best, _, _)| centrality >= best) {
                let speaker = (column > 0).then(|| window.mentions[column - 1]);
                quote_choice[global] = Some((centrality, speaker, probability));
            }
        }
    }
    let mut parent: Vec<usize> = (0..mentions.len()).collect();
    for (global, choice) in mention_choice.into_iter().enumerate() {
        if let Some((_, antecedent, probability)) = choice {
            mentions[global].antecedent = antecedent;
            mentions[global].confidence = probability;
            if let Some(antecedent) = antecedent {
                union(&mut parent, global, antecedent);
            }
        }
    }
    for (global, choice) in quote_choice.into_iter().enumerate() {
        if let Some((_, speaker, probability)) = choice {
            quote_results[global].speaker = speaker;
            quote_results[global].confidence = probability;
            quote_results[global].speaker_source = SpeakerSource::Model;
        }
    }
    let mut first_by_surface: HashMap<&str, usize> = HashMap::new();
    for (index, mention) in mentions.iter().enumerate() {
        if mention.kind == NarrativeMentionKind::Proper {
            let surface = text[mention.start..mention.end].trim();
            match first_by_surface.get(surface) {
                Some(&first) => union(&mut parent, index, first),
                None => {
                    first_by_surface.insert(surface, index);
                }
            }
        }
    }
    // Alias pass: the antecedent head over the distinct proper surfaces listed in
    // first-appearance order ("Elizabeth . Miss Bennet . Mr. Darcy"); a confident
    // link merges the two surfaces' clusters.
    let mut distinct: Vec<&str> = first_by_surface.keys().copied().collect();
    distinct.sort_by_key(|surface| first_by_surface[surface]);
    if distinct.len() >= 2 {
        let mut alias_text = String::new();
        let mut alias_spans = Vec::with_capacity(distinct.len());
        for (index, surface) in distinct.iter().enumerate() {
            if index > 0 {
                alias_text.push_str(" . ");
            }
            let start = alias_text.len();
            alias_text.push_str(surface);
            alias_spans.push((start, alias_text.len()));
        }
        for window in &run(&alias_text, &alias_spans, &[])? {
            for (local, &global) in window.mentions.iter().enumerate() {
                let row = &window.antecedents[local];
                let (column, probability) = argmax_probability(&row[..=local], |_| true);
                if column > 0 && probability >= ALIAS_MIN_CONFIDENCE {
                    let other = window.mentions[column - 1];
                    union(
                        &mut parent,
                        first_by_surface[distinct[global]],
                        first_by_surface[distinct[other]],
                    );
                }
            }
        }
    }
    // A cluster is named by its most frequent proper surface, or, for a character
    // the text never names ("the old man"), by its most frequent nominal surface.
    let mut cluster_of_root: HashMap<usize, usize> = HashMap::new();
    let mut surfaces: Vec<HashMap<&str, (bool, usize, usize)>> = Vec::new();
    for index in 0..mentions.len() {
        let root = find(&mut parent, index);
        let next = cluster_of_root.len();
        let cluster = *cluster_of_root.entry(root).or_insert(next);
        if cluster == surfaces.len() {
            surfaces.push(HashMap::new());
        }
        mentions[index].cluster = cluster;
        if mentions[index].kind != NarrativeMentionKind::Pronoun {
            let proper = mentions[index].kind == NarrativeMentionKind::Proper;
            let surface = text[mentions[index].start..mentions[index].end].trim();
            let entry = surfaces[cluster]
                .entry(surface)
                .or_insert((proper, 0, index));
            entry.0 |= proper;
            entry.1 += 1;
        }
    }
    let cluster_names = surfaces
        .iter()
        .map(|counts| {
            counts
                .iter()
                .max_by(|a, b| {
                    (a.1 .0, a.1 .1, a.0.len(), std::cmp::Reverse(a.1 .2)).cmp(&(
                        b.1 .0,
                        b.1 .1,
                        b.0.len(),
                        std::cmp::Reverse(b.1 .2),
                    ))
                })
                .map(|(surface, _)| (*surface).to_string())
        })
        .collect();
    infer_missing_speakers(text, &mentions, &mut quote_results);
    let mut quotes_out: Vec<Option<NarrativeQuote>> = vec![None; quotes.len()];
    for (sorted_index, &original) in order.iter().enumerate() {
        quotes_out[original] = Some(quote_results[sorted_index].clone());
    }
    Ok(NarrativeAnalysis {
        entities,
        mentions,
        quotes: quotes_out
            .into_iter()
            .map(|quote| quote.expect("every quote scored"))
            .collect(),
        cluster_names,
        windows: second.len(),
    })
}

/// Quotation spans for [`analyze_with`] and `NarrativeModel::analyze`: the
/// spoken spans of `dialogue` (from [`crate::analyze_document`] on the same
/// text), plus double-quoted spans it does not overlap, sorted and without
/// overlaps.
pub fn quotations(text: &str, dialogue: &crate::types::Dialogue) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = dialogue
        .lines
        .iter()
        .flat_map(|line| line.spoken_spans.iter().map(|&[start, end]| (start, end)))
        .filter(|&(start, end)| start < end && end <= text.len())
        .collect();
    // A span overlaps a spoken one when some spoken span starts before it ends and ends after it
    // starts: the furthest end among those starting early answers that, whatever the input order.
    let mut by_start = spans.clone();
    by_start.sort_unstable();
    let mut furthest_end = Vec::with_capacity(by_start.len());
    for &(_, end) in &by_start {
        furthest_end.push(
            furthest_end
                .last()
                .map_or(end, |&last: &usize| last.max(end)),
        );
    }
    let overlaps_spoken = |start: usize, end: usize| {
        let before = by_start.partition_point(|&(a, _)| a < end);
        before > 0 && furthest_end[before - 1] > start
    };
    let mut open: Option<(usize, char)> = None;
    for (index, ch) in text.char_indices() {
        match (open, ch) {
            (None, '"') => open = Some((index, '"')),
            (None, '\u{201c}') => open = Some((index, '\u{201d}')),
            (Some((start, close)), ch) if ch == close => {
                let end = index + ch.len_utf8();
                if !overlaps_spoken(start, end) {
                    spans.push((start, end));
                }
                open = None;
            }
            _ => {}
        }
    }
    spans.sort_unstable();
    spans.dedup();
    let mut kept: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
    for span in spans {
        if kept.last().map_or(true, |last| span.0 >= last.1) {
            kept.push(span);
        }
    }
    kept
}

/// Bytes of narration a speaker rule may look across.
const SPEAKER_GAP: usize = 120;

/// Fills speakers the attribution head left outside its window, in text order,
/// from the neighbouring quotations or the nearest preceding mention.
fn infer_missing_speakers(
    text: &str,
    mentions: &[NarrativeMention],
    quotes: &mut [NarrativeQuote],
) {
    let cluster = |quote: &NarrativeQuote| quote.speaker.map(|mention| mentions[mention].cluster);
    for index in 0..quotes.len() {
        if quotes[index].speaker.is_some() {
            continue;
        }
        let gap = |before: usize, after: usize| {
            &text[quotes[before].end.min(quotes[after].start)..quotes[after].start]
        };
        let inferred = if index >= 1
            && quotes[index - 1].speaker.is_some()
            && gap(index - 1, index).len() <= SPEAKER_GAP
            && !gap(index - 1, index).contains(['.', '!', '?'])
        {
            Some((quotes[index - 1].speaker, SpeakerSource::Continued))
        } else if index >= 2
            && cluster(&quotes[index - 1]).is_some()
            && cluster(&quotes[index - 2]).is_some()
            && cluster(&quotes[index - 1]) != cluster(&quotes[index - 2])
            && gap(index - 1, index).len() <= SPEAKER_GAP
            && gap(index - 2, index - 1).len() <= 4 * SPEAKER_GAP
        {
            Some((quotes[index - 2].speaker, SpeakerSource::Alternated))
        } else {
            let start = quotes[index].start;
            mentions
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, mention)| mention.end <= start)
                .take_while(|(_, mention)| start - mention.end <= SPEAKER_GAP)
                .find(|(_, mention)| {
                    !quotes
                        .iter()
                        .any(|quote| quote.start <= mention.start && mention.end <= quote.end)
                })
                .map(|(mention, _)| (Some(mention), SpeakerSource::Nearest))
        };
        if let Some((speaker, source)) = inferred {
            quotes[index].speaker = speaker;
            quotes[index].speaker_source = source;
        }
    }
}

/// The best valid column and its softmax probability among the valid columns.
/// Column 0 is always valid, so the result is never empty.
fn argmax_probability(scores: &[f32], valid: impl Fn(usize) -> bool) -> (usize, f64) {
    let mut best = (0usize, f64::NEG_INFINITY);
    let mut valid_scores = Vec::with_capacity(scores.len());
    for (column, &score) in scores.iter().enumerate() {
        if column == 0 || valid(column) {
            let score = f64::from(score);
            valid_scores.push(score);
            if score > best.1 {
                best = (column, score);
            }
        }
    }
    let total: f64 = valid_scores
        .iter()
        .map(|score| (score - best.1).exp())
        .sum();
    (best.0, if total > 0.0 { 1.0 / total } else { 0.0 })
}

fn find(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (find(parent, a), find(parent, b));
    parent[ra.max(rb)] = ra.min(rb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_validation_accepts_the_span_limit_and_rejects_one_over() {
        assert_eq!(SPAN_LIMIT, TEXT_LIMIT / 8);
        let text = "a".repeat(SPAN_LIMIT + 1);
        for count in [SPAN_LIMIT - 1, SPAN_LIMIT, SPAN_LIMIT + 1] {
            let spans: Vec<_> = (0..count).map(|i| (i, i + 1)).collect();
            assert_eq!(
                validate_spans(&text, &spans, "bad").is_ok(),
                count <= SPAN_LIMIT,
                "{count}"
            );
        }
    }

    /// Scripted model: pass one (no mentions) reports the given entity and
    /// nominal spans; pass two links every non-proper mention to the latest
    /// proper mention before it in the same window and names the latest proper
    /// mention before each quote as its speaker.
    struct Scripted {
        entities: Vec<EntitySpan>,
        nominals: Vec<(usize, usize)>,
        /// Byte boundaries that split the text into windows.
        splits: Vec<usize>,
    }

    impl Scripted {
        fn run(
            &self,
            text: &str,
            request_mentions: &[(usize, usize)],
            request_quotes: &[(usize, usize)],
        ) -> Result<Vec<NarrativeWindow>, Failure> {
            let mut bounds = vec![0];
            bounds.extend(self.splits.iter().map(|split| (*split).min(text.len())));
            bounds.push(text.len());
            Ok(bounds
                .windows(2)
                .map(|pair| {
                    let (start, end) = (pair[0], pair[1]);
                    let inside = |spans: &[(usize, usize)]| -> Vec<usize> {
                        spans
                            .iter()
                            .enumerate()
                            .filter(|&(_, &(s, e))| s >= start && e <= end)
                            .map(|(index, _)| index)
                            .collect()
                    };
                    let mentions = inside(request_mentions);
                    let quotes = inside(request_quotes);
                    let proper = |index: usize| {
                        let (start, end) = request_mentions[index];
                        self.entities
                            .iter()
                            .any(|entity| entity.0 == text[start..end])
                    };
                    let antecedents = (0..mentions.len())
                        .map(|i| {
                            let mut row = vec![0.0; mentions.len() + 1];
                            if !proper(mentions[i]) {
                                if let Some(j) = (0..i).rev().find(|&j| proper(mentions[j])) {
                                    row[j + 1] = 4.0;
                                }
                            }
                            row
                        })
                        .collect();
                    let speakers = quotes
                        .iter()
                        .map(|&q| {
                            let mut row = vec![0.0; mentions.len() + 1];
                            let (qs, _) = request_quotes[q];
                            if let Some(j) = (0..mentions.len()).rev().find(|&j| {
                                request_mentions[mentions[j]].1 <= qs && proper(mentions[j])
                            }) {
                                row[j + 1] = 3.0;
                            }
                            row
                        })
                        .collect();
                    NarrativeWindow {
                        start,
                        end,
                        entities: self
                            .entities
                            .iter()
                            .filter(|entity| entity.2 >= start && entity.3 <= end)
                            .cloned()
                            .collect(),
                        nominals: self
                            .nominals
                            .iter()
                            .copied()
                            .filter(|&(s, e)| s >= start && e <= end)
                            .collect(),
                        mentions,
                        quotes,
                        antecedents,
                        speakers,
                    }
                })
                .collect())
        }

        fn analyze(&self, text: &str, quotes: &[(usize, usize)]) -> NarrativeAnalysis {
            analyze_with(text, quotes, |text, mentions, quotes| {
                self.run(text, mentions, quotes)
            })
            .unwrap()
        }
    }

    fn at(text: &str, needle: &str, occurrence: usize) -> (usize, usize) {
        let start = text
            .match_indices(needle)
            .nth(occurrence)
            .expect("needle present")
            .0;
        (start, start + needle.len())
    }

    #[test]
    fn mentions_cluster_through_antecedents_and_quotes_name_their_speaker() {
        let text = "Alice smiled at her mother. \"Come in,\" she said.";
        let alice = at(text, "Alice", 0);
        let mother = at(text, "her mother", 0);
        let quote = at(text, "\"Come in,\"", 0);
        let model = Scripted {
            entities: vec![("Alice".into(), "PER".into(), alice.0, alice.1)],
            nominals: vec![mother],
            splits: vec![],
        };
        let analysis = model.analyze(text, &[quote]);
        assert_eq!(analysis.windows, 1);
        let kinds: Vec<_> = analysis
            .mentions
            .iter()
            .map(|mention| (&text[mention.start..mention.end], mention.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Alice", NarrativeMentionKind::Proper),
                ("her", NarrativeMentionKind::Pronoun),
                ("her mother", NarrativeMentionKind::Nominal),
                ("she", NarrativeMentionKind::Pronoun),
            ]
        );
        assert!(analysis.mentions.iter().all(|mention| mention.cluster == 0));
        assert_eq!(analysis.mentions[3].antecedent, Some(0));
        assert!(analysis.mentions[3].confidence > 0.9);
        assert_eq!(analysis.cluster_names, [Some("Alice".to_string())]);
        assert_eq!(analysis.speaker_name(0), Some("Alice"));
        assert_eq!(analysis.quotes[0].speaker, Some(0));
    }

    #[test]
    fn a_quotation_in_no_window_is_unscored_not_confident() {
        let filler = "x".repeat(SPEAKER_GAP + 1);
        let owned = format!("Ann spoke. \"Go on,\" {filler}. \"then | stay.\"");
        let text = owned.as_str();
        let split = text.find('|').unwrap();
        let ann = at(text, "Ann", 0);
        let inside = at(text, "\"Go on,\"", 0);
        let straddling = (text.find("\"then").unwrap(), text.len());
        let model = Scripted {
            entities: vec![("Ann".to_string(), "PER".to_string(), ann.0, ann.1)],
            nominals: vec![],
            splits: vec![split],
        };
        let analysis = model.analyze(text, &[inside, straddling]);
        let scored = &analysis.quotes[0];
        assert_eq!(scored.speaker_source, SpeakerSource::Model);
        assert!(scored.confidence > 0.0);
        let unscored = &analysis.quotes[1];
        assert_eq!(unscored.speaker_source, SpeakerSource::Unscored);
        assert_eq!((unscored.speaker, unscored.confidence), (None, 0.0));
    }

    #[test]
    fn identical_proper_surfaces_merge_clusters_across_windows_and_quote_order_is_kept() {
        let text =
            "Alice waved. Bob nodded. | Alice laughed and she left. \"Go,\" Bob said. \"Stay,\"";
        let split = text.find('|').unwrap();
        let alice1 = at(text, "Alice", 0);
        let bob1 = at(text, "Bob", 0);
        let alice2 = at(text, "Alice", 1);
        let bob2 = at(text, "Bob", 1);
        let go = at(text, "\"Go,\"", 0);
        let stay = at(text, "\"Stay,\"", 0);
        let per = |(start, end): (usize, usize)| {
            (text[start..end].to_string(), "PER".to_string(), start, end)
        };
        let model = Scripted {
            entities: vec![per(alice1), per(bob1), per(alice2), per(bob2)],
            nominals: vec![],
            splits: vec![split],
        };
        let analysis = model.analyze(text, &[stay, go]);
        assert_eq!(analysis.windows, 2);
        let cluster = |span: (usize, usize)| {
            analysis
                .mentions
                .iter()
                .find(|mention| (mention.start, mention.end) == span)
                .unwrap()
                .cluster
        };
        assert_eq!(cluster(alice1), cluster(alice2));
        assert_eq!(cluster(bob1), cluster(bob2));
        assert_ne!(cluster(alice1), cluster(bob1));
        assert_eq!(cluster(at(text, "she", 0)), cluster(alice2));
        assert_eq!(analysis.cluster_names.len(), 2);
        assert_eq!(analysis.speaker_name(1), Some("Alice"));
        assert_eq!(analysis.speaker_name(0), Some("Bob"));
        assert_eq!((analysis.quotes[0].start, analysis.quotes[0].end), stay);
    }

    #[test]
    fn argmax_probability_masks_columns_and_normalizes_over_valid_ones() {
        assert_eq!(argmax_probability(&[0.0], |_| true), (0, 1.0));
        let (column, probability) = argmax_probability(&[0.0, 5.0, 1.0], |column| column != 1);
        assert_eq!(column, 2);
        assert!((probability - 1.0 / (1.0 + (-1.0f64).exp())).abs() < 1e-12);
    }

    #[test]
    fn pronouns_match_whole_words_in_any_case() {
        let text = "He told HER, then himself; hero sheep they'd Them\u{301}";
        let found: Vec<_> = pronoun_spans(text)
            .into_iter()
            .map(|(start, end)| &text[start..end])
            .collect();
        assert_eq!(found, ["He", "HER", "himself", "they"]);
    }

    #[test]
    fn span_validation_rejects_unsorted_empty_and_split_character_spans() {
        let text = "Ané met Bo";
        assert!(validate_spans(text, &[(0, 4), (9, 11)], "x").is_ok());
        assert!(validate_spans(text, &[(9, 11), (0, 4)], "x").is_err());
        assert!(validate_spans(text, &[(2, 2)], "x").is_err());
        assert!(validate_spans(text, &[(0, 3)], "x").is_err());
        assert!(validate_spans(text, &[(0, 12)], "x").is_err());
    }

    #[test]
    fn malformed_windows_are_errors_not_panics() {
        let text = "Alice smiled. She left.";
        let alice = (0, 5);
        let model = Scripted {
            entities: vec![("Alice".into(), "PER".into(), alice.0, alice.1)],
            nominals: vec![],
            splits: vec![],
        };
        let broken = |edit: fn(&mut NarrativeWindow)| {
            analyze_with(text, &[(14, 17)], |text, mentions, quotes| {
                let mut windows = model.run(text, mentions, quotes)?;
                if !mentions.is_empty() {
                    edit(&mut windows[0]);
                }
                Ok(windows)
            })
            .unwrap_err()
            .code
        };
        assert_eq!(
            broken(|w| w.antecedents[1].pop().map(drop).unwrap()),
            "narrative_matrix_shape"
        );
        assert_eq!(broken(|w| w.mentions[1] = 99), "narrative_window_indices");
        assert_eq!(
            broken(|w| w.speakers[0][0] = f32::NAN),
            "narrative_matrix_shape"
        );
        assert_eq!(broken(|w| w.end = 999), "narrative_window_range");
        assert_eq!(
            broken(|w| w.entities.push(("x".into(), "PER".into(), 3, 1))),
            "ner_invalid_span_or_label"
        );
        let unsorted = analyze_with(text, &[(0, 99)], |text, m, q| model.run(text, m, q));
        assert_eq!(unsorted.unwrap_err().code, "narrative_quote_spans");
    }

    fn mention(text: &str, needle: &str, cluster: usize) -> NarrativeMention {
        let (start, end) = at(text, needle, 0);
        NarrativeMention {
            start,
            end,
            kind: NarrativeMentionKind::Proper,
            cluster,
            antecedent: None,
            confidence: 1.0,
        }
    }

    fn quote(span: (usize, usize), speaker: Option<usize>) -> NarrativeQuote {
        NarrativeQuote {
            start: span.0,
            end: span.1,
            speaker,
            confidence: 1.0,
            speaker_source: SpeakerSource::Model,
        }
    }

    #[test]
    fn speakerless_quotes_continue_alternate_or_take_the_nearest_mention() {
        let text = "Ann said, \"Go,\" and \"now.\" Bo replied, \"No.\" \"Yes.\" \"Why?\" \
                    Cy frowned. \"Because.\"";
        let mentions = [
            mention(text, "Ann", 0),
            mention(text, "Bo", 1),
            mention(text, "Cy", 2),
        ];
        let mut quotes = [
            quote(at(text, "\"Go,\"", 0), Some(0)),
            quote(at(text, "\"now.\"", 0), None),
            quote(at(text, "\"No.\"", 0), Some(1)),
            quote(at(text, "\"Yes.\"", 0), None),
            quote(at(text, "\"Why?\"", 0), None),
            quote(at(text, "\"Because.\"", 0), None),
        ];
        infer_missing_speakers(text, &mentions, &mut quotes);
        let got: Vec<_> = quotes
            .iter()
            .map(|q| (q.speaker, q.speaker_source))
            .collect();
        assert_eq!(
            got,
            [
                (Some(0), SpeakerSource::Model),
                (Some(0), SpeakerSource::Continued),
                (Some(1), SpeakerSource::Model),
                (Some(1), SpeakerSource::Continued),
                (Some(1), SpeakerSource::Continued),
                (Some(2), SpeakerSource::Nearest),
            ]
        );
    }

    #[test]
    fn exchanges_alternate_and_distant_mentions_are_not_speakers() {
        let filler = "x".repeat(SPEAKER_GAP + 1);
        let text = format!(
            "Ann and Bo met. \"Hi.\" Bo nodded. \"Hey.\" A pause. \"Well?\" {filler} \"Late.\""
        );
        let text = text.as_str();
        let mentions = [mention(text, "Ann", 0), mention(text, "Bo", 1)];
        let mut quotes = [
            quote(at(text, "\"Hi.\"", 0), Some(0)),
            quote(at(text, "\"Hey.\"", 0), Some(1)),
            quote(at(text, "\"Well?\"", 0), None),
            quote(at(text, "\"Late.\"", 0), None),
        ];
        infer_missing_speakers(text, &mentions, &mut quotes);
        assert_eq!(
            (quotes[2].speaker, quotes[2].speaker_source),
            (Some(0), SpeakerSource::Alternated)
        );
        assert_eq!(
            (quotes[3].speaker, quotes[3].speaker_source),
            (None, SpeakerSource::Model)
        );
    }

    #[test]
    fn quotations_join_dialogue_spans_with_unreported_double_quotes() {
        let text = "\u{2018}Hush,\u{2019} she said. \"Run!\" \u{201c}Now.\u{201d}";
        let hush = at(text, "\u{2018}Hush,\u{2019}", 0);
        let run = at(text, "\"Run!\"", 0);
        let line = |(start, end): (usize, usize)| crate::types::DialogueLine {
            speaker: None,
            listener: None,
            span: [start, end],
            spoken_spans: vec![[start, end]],
            tag_span: None,
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        };
        let dialogue = crate::types::Dialogue {
            lines: vec![line(hush), line((run.0, run.1 - 1))],
            ..Default::default()
        };
        assert_eq!(
            quotations(text, &dialogue),
            [
                hush,
                (run.0, run.1 - 1),
                at(text, "\u{201c}Now.\u{201d}", 0)
            ]
        );
    }
}

#[cfg(test)]
mod quotation_overlap_tests {
    use super::quotations;
    use crate::types::{Dialogue, DialogueLine};

    fn dialogue(spoken: &[(usize, usize)]) -> Dialogue {
        Dialogue {
            lines: spoken
                .iter()
                .map(|&(start, end)| DialogueLine {
                    speaker: None,
                    listener: None,
                    span: [start, end],
                    spoken_spans: vec![[start, end]],
                    tag_span: None,
                    supplied: false,
                    confidence: None,
                    listener_confidence: None,
                    possible_speakers: Vec::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    /// The scan over every spoken span that the search replaced.
    fn quotations_reference(text: &str, dialogue: &Dialogue) -> Vec<(usize, usize)> {
        let mut spans: Vec<(usize, usize)> = dialogue
            .lines
            .iter()
            .flat_map(|line| line.spoken_spans.iter().map(|&[start, end]| (start, end)))
            .filter(|&(start, end)| start < end && end <= text.len())
            .collect();
        let spoken = spans.len();
        let mut open: Option<(usize, char)> = None;
        for (index, ch) in text.char_indices() {
            match (open, ch) {
                (None, '"') => open = Some((index, '"')),
                (None, '\u{201c}') => open = Some((index, '\u{201d}')),
                (Some((start, close)), ch) if ch == close => {
                    let end = index + ch.len_utf8();
                    if !spans[..spoken].iter().any(|&(a, b)| start < b && a < end) {
                        spans.push((start, end));
                    }
                    open = None;
                }
                _ => {}
            }
        }
        spans.sort_unstable();
        spans.dedup();
        let mut kept: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
        for span in spans {
            if kept.last().map_or(true, |last| span.0 >= last.1) {
                kept.push(span);
            }
        }
        kept
    }

    #[test]
    fn spoken_overlap_matches_a_scan_for_unordered_nested_and_touching_spans() {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        let mut changed = 0;
        for case in 0..600 {
            let pieces = [
                "\"a\"",
                " ",
                "\u{201c}b\u{201d}",
                "x",
                "\"",
                "\u{201c}",
                "\u{201d}",
                "ccc",
            ];
            let text: String = (0..4 + next(30))
                .map(|_| pieces[next(pieces.len())])
                .collect();
            let spoken: Vec<(usize, usize)> = (0..next(8))
                .map(|_| {
                    let start = next(text.len() + 2);
                    (start, start + next(7))
                })
                .collect();
            let dialogue = dialogue(&spoken);
            let expected = quotations_reference(&text, &dialogue);
            assert_eq!(
                quotations(&text, &dialogue),
                expected,
                "case {case}: {text:?} {spoken:?}"
            );
            changed += usize::from(
                expected.len() != quotations_reference(&text, &Dialogue::default()).len(),
            );
        }
        assert!(
            changed > 50,
            "too few cases mixed spoken and unreported quotes"
        );
    }

    /// Wall-clock only; run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn quotations_with_many_spoken_spans() {
        for n in [30_000usize, 60_000, 120_000] {
            let mut text = " ".repeat(n);
            text.push_str(&"\"a\" ".repeat(n));
            let spoken: Vec<(usize, usize)> = (0..n).map(|i| (i, i + 1)).collect();
            let dialogue = dialogue(&spoken);
            let started = std::time::Instant::now();
            let found = quotations(&text, &dialogue);
            eprintln!(
                "quotations: {n} spoken, {} spans, {:?}",
                found.len(),
                started.elapsed()
            );
        }
    }
}
