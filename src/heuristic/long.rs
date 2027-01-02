mod offsets;

use super::{
    analysis_from_candidates, analyze_document_in, confidence_threshold, join_names, language_pack,
    read_scoped, segment, settle, Context, DocumentScope, Emitted, QuoteMerging, Resolution,
    WordTable,
};
use crate::{
    error::TEXT_LIMIT, DocumentAnalysis, Language, NarrativeGraphError, Options, Proposition,
    PropositionLink, Result, SourcePassage,
};
use offsets::rebase;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Span = [usize; 2];

/// Each section and optional seam read respects the byte limit. The normal reader still has a fixed byte ceiling.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct ReadLimits {
    pub section_bytes: usize,
    pub max_sections: usize,
}

impl ReadLimits {
    /// Hard ceiling for a scene, including one gap per seam and any omitted suffix.
    pub const MAX_SECTIONS: usize = 256;
}

impl Default for ReadLimits {
    fn default() -> Self {
        Self {
            section_bytes: TEXT_LIMIT,
            max_sections: 32,
        }
    }
}

/// Why a range cannot support complete scene inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum GapKind {
    SectionBudget,
    BoundaryContext,
    SplitToken,
}

/// Missing or context-dependent evidence at a section boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ReadGap {
    pub span: Span,
    pub reason: GapKind,
}

impl ReadGap {
    /// Check the ordered gaps of a partial read and return the end of the read prefix.
    /// Boundary gaps limit inference but can still contain observations.
    ///
    /// # Errors
    ///
    /// Rejects missing or excessive gaps, invalid UTF-8 ranges and misplaced budget cuts.
    pub fn validate_partial(text: &str, gaps: &[Self]) -> Result<usize> {
        if !(1..=ReadLimits::MAX_SECTIONS).contains(&gaps.len()) {
            return Err(NarrativeGraphError::InvalidReadLimits);
        }
        let mut previous: Option<Span> = None;
        for (i, gap) in gaps.iter().enumerate() {
            let [start, end] = gap.span;
            if start >= end
                || text.get(start..end).is_none()
                || previous.is_some_and(|span| span >= gap.span || span[1] > end)
            {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(gap.span));
            }
            if gap.reason == GapKind::SectionBudget {
                if end != text.len()
                    || i + 1 != gaps.len()
                    || previous.is_some_and(|span| span[1] > start)
                {
                    return Err(NarrativeGraphError::InvalidEvidenceSpan(gap.span));
                }
                return Ok(start);
            }
            previous = Some(gap.span);
        }
        Ok(text.len())
    }
}

/// Scene-relative evidence and the limits on what it establishes.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct LongDocument {
    pub document: DocumentAnalysis,
    pub sections: Vec<Span>,
    pub changed: Vec<Span>,
    pub gaps: Vec<ReadGap>,
}

/// Versioned source projection in UTF-8 bytes. The turns refer to this same document.
#[cfg(feature = "serde")]
#[derive(serde::Serialize)]
pub struct SceneEvidence<'a> {
    pub schema: u32,
    pub read: &'a LongDocument,
    pub evidence: crate::Extraction,
    pub turns: Vec<crate::SupportedTurn<'a>>,
}

impl LongDocument {
    /// Serialize the scene with its coverage and projections from the same read.
    #[cfg(feature = "serde")]
    pub fn scene_evidence(&self) -> SceneEvidence<'_> {
        SceneEvidence {
            schema: 1,
            read: self,
            evidence: self.document.evidence(),
            turns: self.document.supported_turns().collect(),
        }
    }

    /// Obtain a legacy document only when the scene has full coverage.
    pub fn complete(self) -> Option<DocumentAnalysis> {
        self.gaps.is_empty().then_some(self.document)
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Split an exact byte stream without discarding whitespace. Prefer passage and paragraph boundaries.
///
/// # Errors
///
/// Returns an error for a malformed source map, a non-progressing limit or a cancelled read.
pub fn section_ranges(
    text: &str,
    opts: &Options,
    context: &Context,
    passages: &[SourcePassage],
    limits: ReadLimits,
) -> Result<Vec<Span>> {
    context.proceed()?;
    if !(4..=TEXT_LIMIT).contains(&limits.section_bytes)
        || !(1..=ReadLimits::MAX_SECTIONS).contains(&limits.max_sections)
    {
        return Err(NarrativeGraphError::InvalidReadLimits);
    }
    let ceiling = TEXT_LIMIT * ReadLimits::MAX_SECTIONS;
    if text.len() > ceiling {
        return Err(NarrativeGraphError::TextTooLong {
            length: text.len(),
            limit: ceiling,
        });
    }
    crate::evidence::validate_passages(text, passages)?;
    let mut sections = Vec::new();
    let mut start = 0;
    while start < text.len() && sections.len() < limits.max_sections {
        context.proceed()?;
        let end = floor_boundary(
            text,
            start.saturating_add(limits.section_bytes).min(text.len()),
        );
        let window = &text[start..end];
        let min = start + (window.len() / 2).max(1);
        let boundary = passages.partition_point(|p| p.span[1] <= end);
        let cut = if end == text.len() {
            end
        } else if let Some(p) = passages[..boundary].last().filter(|p| p.span[1] >= min) {
            p.span[1]
        } else if let Some(pos) = window.rfind("\n\n").filter(|pos| start + pos + 2 >= min) {
            start + pos + 2
        } else {
            let sentences = segment::split_sentences(window, language_pack(opts.language, false));
            sentences
                .iter()
                .rev()
                .find_map(|(line, at)| {
                    let next = at + line.len();
                    (next < window.len() && start + next >= min).then_some(start + next)
                })
                .or_else(|| {
                    window
                        .rfind(char::is_whitespace)
                        .filter(|&at| at >= window.len() / 2)
                        .map(|at| start + at)
                })
                .unwrap_or(end)
        };
        sections.push([start, cut]);
        start = cut;
    }
    Ok(sections)
}

struct Section {
    text: Arc<str>,
    input: Context,
    graph: DocumentAnalysis,
    rows: Vec<Emitted>,
}

/// One scene's last successful bounded read. Admission is limited to 256 sections.
#[derive(Default)]
pub struct LongReader {
    options: Option<Options>,
    policy: Option<ReadLimits>,
    sections: Vec<Arc<Section>>,
    seams: Vec<Vec<PropositionLink>>,
    starts: Vec<usize>,
}

/// Analyze a scene with checked scene-relative corrections and explicit coverage.
///
/// # Errors
///
/// Returns reader errors, including cancellation, invalid passage maps or split corrections.
pub fn analyze_long_document_in(
    text: &str,
    opts: &Options,
    context: &Context,
    passages: &[SourcePassage],
    limits: ReadLimits,
) -> Result<LongDocument> {
    LongReader::default().read(text, opts, context, passages, limits)
}

/// Supply corrections for each section and any overlapping boundary reads.
///
/// The callback receives the absolute byte offset, exact slice, and the incoming
/// context with scene corrections localized to that slice. Return `None` to use
/// it unchanged, or a replacement context with slice-relative coordinates.
/// The callback also runs once for a scene that fits in a single read.
///
/// # Errors
///
/// Propagates callback and reader errors, including invalid local evidence.
pub fn analyze_long_document_with_feedback<E: From<NarrativeGraphError>>(
    text: &str,
    opts: &Options,
    context: &Context,
    passages: &[SourcePassage],
    limits: ReadLimits,
    feedback: impl FnMut(usize, &str, &Context) -> std::result::Result<Option<Context>, E>,
) -> std::result::Result<LongDocument, E> {
    LongReader::default().read_with(text, opts, context, passages, limits, feedback)
}

impl LongReader {
    /// Reuse a local analysis only when its text and incoming context still agree.
    /// A failed or cancelled read leaves the previous revision available.
    ///
    /// # Errors
    ///
    /// Returns the same failures as [`analyze_long_document_in`].
    pub fn read(
        &mut self,
        text: &str,
        opts: &Options,
        context: &Context,
        passages: &[SourcePassage],
        limits: ReadLimits,
    ) -> Result<LongDocument> {
        self.read_with(text, opts, context, passages, limits, |_, _, _| Ok(None))
    }

    fn read_with<E: From<NarrativeGraphError>>(
        &mut self,
        text: &str,
        opts: &Options,
        context: &Context,
        passages: &[SourcePassage],
        limits: ReadLimits,
        mut feedback: impl FnMut(usize, &str, &Context) -> std::result::Result<Option<Context>, E>,
    ) -> std::result::Result<LongDocument, E> {
        context.proceed()?;
        confidence_threshold(opts)?;
        let sections = section_ranges(text, opts, context, passages, limits)?;
        context.validate(text)?;
        if text.len() <= limits.section_bytes {
            let input = feedback(0, text, context)?;
            context.proceed()?;
            let document = analyze_document_in(text, opts, input.as_ref().unwrap_or(context))?;
            context.proceed()?;
            self.sections.clear();
            self.seams.clear();
            self.starts.clear();
            self.options = None;
            self.policy = None;
            return Ok(LongDocument {
                document,
                changed: sections.clone(),
                sections,
                gaps: Vec::new(),
            });
        }
        let mut learned = context.scene_context();
        let mut next = Vec::with_capacity(sections.len());
        let mut changed = Vec::new();
        let mut gaps = Vec::new();
        let mut combined: Option<DocumentAnalysis> = None;
        let mut all_rows = Vec::new();
        let mut seams = Vec::new();
        let mut prior_count = 0;
        let mut previous = 0;
        let mut prior_changed = false;
        for (index, &range @ [start, end]) in sections.iter().enumerate() {
            context.proceed()?;
            let part = &text[start..end];
            let local = context.localize(&learned, range)?;
            let local = feedback(start, part, &local)?.unwrap_or(local);
            context.proceed()?;
            let cached = self.sections.get(index).filter(|entry| {
                self.options.as_ref() == Some(opts)
                    && self.policy == Some(limits)
                    && entry.text.as_ref() == part
                    && entry.input.same_inputs(&local)
            });
            let section = if let Some(entry) = cached {
                Arc::clone(entry)
            } else {
                changed.push(range);
                let mut rows = Vec::new();
                let graph = read_scoped(
                    WordTable::new(part),
                    opts,
                    &local,
                    None,
                    Resolution::default(),
                    QuoteMerging::default(),
                    false,
                    None,
                    DocumentScope::Full,
                    Some(super::Extra::Section(&mut rows)),
                )?;
                Arc::new(Section {
                    text: Arc::from(part),
                    input: local.detached(),
                    graph,
                    rows,
                })
            };
            let mut graph = section.graph.clone();
            let mut rows = section.rows.clone();
            rebase(&mut graph, &mut rows, part, start)?;
            all_rows.append(&mut rows);
            if let Some(scene) = &mut combined {
                let prior = &scene.propositions[prior_count..];
                let section_changed = cached.is_none();
                let links = if !prior_changed
                    && !section_changed
                    && self.starts.get(index) == Some(&start)
                {
                    self.seams[index - 1].clone()
                } else {
                    boundary_links::<E>(
                        text,
                        start,
                        previous..end,
                        limits.section_bytes,
                        prior,
                        &graph.propositions,
                        |offset, window| {
                            context.proceed()?;
                            let frame = next
                                .last()
                                .map_or(context, |entry: &Arc<Section>| &entry.input);
                            // A seam may cut a valid section correction. Only that
                            // optional read is skipped. Invalid feedback still fails.
                            let bounded =
                                match context.localize(frame, [offset, offset + window.len()]) {
                                    Err(
                                        NarrativeGraphError::InvalidEvidenceSpan(_)
                                        | NarrativeGraphError::InvalidReaderEvidence,
                                    ) => return Ok(None),
                                    result => result?,
                                };
                            let input = feedback(offset, window, &bounded)?;
                            context.proceed()?;
                            let local = input.as_ref().unwrap_or(&bounded);
                            Ok(Some(analyze_document_in(window, opts, local)?))
                        },
                    )?
                };
                seams.push(links.clone());
                scene.proposition_links.extend(links);
                prior_count = scene.propositions.len();
                let cut = text[..start]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
                    && part.starts_with(char::is_alphanumeric);
                gaps.push(ReadGap {
                    span: [previous, end],
                    reason: if cut {
                        GapKind::SplitToken
                    } else {
                        GapKind::BoundaryContext
                    },
                });
                append(scene, graph);
            } else {
                combined = Some(graph);
            }
            prior_changed = cached.is_none();
            next.push(section);
            previous = start;
            if opts.language == Language::English && index + 1 < sections.len() {
                learned.learn(part);
            }
        }
        let covered = sections.last().map_or(0, |s| s[1]);
        if covered < text.len() {
            gaps.push(ReadGap {
                span: [covered, text.len()],
                reason: GapKind::SectionBudget,
            });
        }
        context.proceed()?;
        let mut document = combined.ok_or(NarrativeGraphError::InvalidReadLimits)?;
        document
            .proposition_links
            .sort_by_key(|link| (link.cue, link.from, link.to, link.kind));
        document.proposition_links.dedup();
        document.characters = crate::series::merge_profiles(document.characters.iter());
        let renames = join_names(&WordTable::new(&text[..covered]), opts, &mut document, None);
        if !renames.is_empty() {
            rewrite_story(&mut document, &renames);
            settle(&mut all_rows, opts, &renames);
        }
        document.timeline = all_rows.iter().map(Emitted::occurrence).collect();
        all_rows.retain(|row| row.selected(opts.selection));
        document.analysis = analysis_from_candidates(all_rows);
        context.proceed()?;
        self.policy = Some(limits);
        self.options = Some(opts.clone());
        self.sections = next;
        self.seams = seams;
        self.starts = sections.iter().map(|range| range[0]).collect();
        Ok(LongDocument {
            document,
            sections,
            changed,
            gaps,
        })
    }
}

fn append(graph: &mut DocumentAnalysis, mut next: DocumentAnalysis) {
    graph.characters.append(&mut next.characters);
    graph.mentions.append(&mut next.mentions);
    graph.timeline.append(&mut next.timeline);
    graph.events.append(&mut next.events);
    graph.knowledge.append(&mut next.knowledge);
    graph.dialogue.unattributed += next.dialogue.unattributed;
    graph.dialogue.lines.append(&mut next.dialogue.lines);
    graph
        .dialogue
        .responses
        .append(&mut next.dialogue.responses);
    graph.locks.append(&mut next.locks);
    graph.transfers.append(&mut next.transfers);
    graph.attributes.append(&mut next.attributes);
    graph.propositions.append(&mut next.propositions);
    graph.proposition_links.append(&mut next.proposition_links);
    graph.story.turns.append(&mut next.story.turns);
    graph.story.scenes.append(&mut next.story.scenes);
    graph.story.movements.append(&mut next.story.movements);
    graph.story.thoughts.append(&mut next.story.thoughts);
    graph.story.feelings.append(&mut next.story.feelings);
    graph.story.knowledge.append(&mut next.story.knowledge);
    graph.story.traits.append(&mut next.story.traits);
    graph.story.possessions.append(&mut next.story.possessions);
    graph.story.untruths.append(&mut next.story.untruths);
    graph.story.voices.append(&mut next.story.voices);
}

// Re-read only the seam. The same predicate can acquire a different speaker,
// modality or actor with more context, so compare both complete endpoints.
fn boundary_links<E: From<NarrativeGraphError>>(
    text: &str,
    cut: usize,
    sections: std::ops::Range<usize>,
    limit: usize,
    before: &[Proposition],
    after: &[Proposition],
    read: impl FnOnce(usize, &str) -> std::result::Result<Option<DocumentAnalysis>, E>,
) -> std::result::Result<Vec<PropositionLink>, E> {
    let Some(left) = before.iter().max_by_key(|p| p.predicate) else {
        return Ok(Vec::new());
    };
    let Some(right) = after.iter().min_by_key(|p| p.predicate) else {
        return Ok(Vec::new());
    };
    // Include the complete intervening prose even when a chapter break,
    // description or long paragraph separates the two nearest actions.
    let Some(width) = right.span[1].checked_sub(left.span[0]) else {
        return Ok(Vec::new());
    };
    let Some(free) = limit.checked_sub(width) else {
        return Ok(Vec::new());
    };
    let padding = (free / 2).min(4096);
    let start = crate::text::ceil_char_boundary(
        text,
        left.span[0].saturating_sub(padding).max(sections.start),
    );
    let end = floor_boundary(
        text,
        right.span[1].saturating_add(padding).min(sections.end),
    );
    let local = before
        .iter()
        .chain(after)
        .filter(|p| start <= p.span[0] && p.span[1] <= end)
        .map(|p| (p.predicate, p))
        .collect::<BTreeMap<_, _>>();
    let Some(mut joint) = read(start, &text[start..end])? else {
        return Ok(Vec::new());
    };
    rebase(&mut joint, &mut [], &text[start..end], start)?;
    let matches = joint
        .propositions
        .iter()
        .filter(|p| local.get(&p.predicate) == Some(p))
        .map(|p| p.predicate)
        .collect::<BTreeSet<_>>();
    Ok(joint
        .proposition_links
        .into_iter()
        .filter(|l| {
            (l.from[0] < cut) != (l.to[0] < cut)
                && matches.contains(&l.from)
                && matches.contains(&l.to)
        })
        .collect())
}

fn rewrite_story(doc: &mut DocumentAnalysis, renames: &BTreeMap<String, String>) {
    let update = |id: &mut String| {
        if let Some(name) = renames.get(id.as_str()) {
            id.clone_from(name);
        }
    };
    let story = &mut doc.story;
    for turn in &mut story.turns {
        for term in &mut turn.addressed {
            if let Some(id) = &mut term.character {
                update(id);
            }
        }
    }
    for scene in &mut story.scenes {
        if let Some(id) = &mut scene.viewpoint {
            update(id);
        }
        for person in &mut scene.present {
            update(&mut person.character);
        }
    }
    for m in &mut story.movements {
        update(&mut m.character);
    }
    for thought in &mut story.thoughts {
        update(&mut thought.character);
    }
    for feeling in &mut story.feelings {
        update(&mut feeling.character);
        if let Some(target) = &mut feeling.toward {
            update(target);
        }
    }
    for fact in &mut story.knowledge {
        update(&mut fact.character);
    }
    for item in &mut story.traits {
        update(&mut item.character);
    }
    for possession in &mut story.possessions {
        for id in possession.from.iter_mut().chain(&mut possession.to) {
            update(id);
        }
    }
    for untruth in &mut story.untruths {
        update(&mut untruth.character);
    }
    for role in story.voices.iter_mut().flat_map(|v| &mut v.roles) {
        let remap = |ids: &mut Vec<String>| {
            ids.iter_mut().for_each(update);
            let mut seen = BTreeSet::new();
            ids.retain(|id| seen.insert(id.clone()));
        };
        match &mut role.resolution {
            crate::VoiceResolution::Known { characters } => remap(characters),
            crate::VoiceResolution::Ambiguous { alternatives } => {
                alternatives.iter_mut().for_each(remap);
                alternatives.sort();
                alternatives.dedup();
            }
            _ => {}
        }
    }
}
