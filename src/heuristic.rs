mod discovery;
pub use discovery::{
    analyze_with_identities_in, group_mentions, identity_tokens, CandidateKind, CastMention,
    CastReader, CastReading, IdentityCandidate, IdentityEvidence, IdentityObservation, LinkBasis,
    MentionGroup, PronounObservation, PronounShape,
};
mod long;
#[cfg(feature = "serde")]
pub use long::SceneEvidence;
pub use long::{
    analyze_long_document_in, analyze_long_document_with_feedback, section_ranges, GapKind,
    LongDocument, LongReader, ReadGap, ReadLimits,
};
mod chinese;
mod claims;
mod context;
mod dialogue;
mod entities;
mod events;
mod extraction;
pub use extraction::{
    extract_evidence, extract_evidence_in, Extraction, SupportedAddress, SupportedTurn,
};
mod forest;
#[cfg(feature = "model")]
pub mod model;
pub mod pack;
mod referents;
mod relations;
pub(crate) mod segment;
mod story;
mod words;

use crate::types::{
    AggregateTriple, Analysis, AttributeEvidence, CharacterMention, CharacterProfile, Conflict,
    Dialogue, DocumentAnalysis, EventCandidate, FactEvidence, FactOccurrence, Factuality,
    KnowledgeFact, Language, LockEvidence, MentionEvidence, MentionKind, NamesAndSpeech,
    NamesDialogueAnalysis, Options, Polarity, Proposition, PropositionLink, RelationshipState,
    Selection, TransferEvidence, TripleCandidate,
};
use crate::{NarrativeGraphError, Result, SyntaxInference, SyntaxToken};
use dialogue::resolver::patterns::Mark;
pub(crate) use dialogue::resolver::section_break;
pub(crate) use events::calendar_relation;
use pack::LanguagePack;
use std::borrow::Cow;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

pub use context::Context;
#[cfg(feature = "model")]
pub(crate) use context::Decision;
pub(crate) use dialogue::resolver::reread::WORTH_NAMING;
#[cfg(feature = "model")]
pub(crate) use dialogue::resolver::Rereading;
pub use dialogue::resolver::{Resolution, ResolutionTrace};
#[doc(hidden)]
pub use dialogue::QuoteMerging;
pub use entities::extract_entities;
pub(crate) use entities::given::{gender as listed_gender, is_title};
pub(crate) use entities::identities::{
    form, full_given_name, keeps_apart, separations, FEMALE_TITLES, MALE_TITLES,
};
pub use relations::normalize_relation;
use words::WordTable;

/// Extract asserted relation triples. Use [`extract_aggregates`] to include denials.
pub fn extract_candidate_triples(text: &str, opts: &Options) -> Result<Vec<TripleCandidate>> {
    extract_candidate_triples_in(text, opts, &Context::default())
}

/// Extract asserted relation triples with document-wide name evidence from [`Context`].
pub fn extract_candidate_triples_in(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<Vec<TripleCandidate>> {
    let emitted = collect_candidates(&WordTable::new(text), opts, context, None)?;
    Ok(asserted(emitted))
}

/// Group claims by triple and polarity, retaining their source spans in first-occurrence order.
pub fn extract_aggregates(text: &str, opts: &Options) -> Result<Vec<AggregateTriple>> {
    extract_aggregates_in(text, opts, &Context::default())
}

/// Extract aggregates with the name evidence and narrator supplied by [`Context`].
pub fn extract_aggregates_in(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<Vec<AggregateTriple>> {
    let candidates = collect_candidates(&WordTable::new(text), opts, context, None)?;
    Ok(relations::aggregate::aggregate(candidates).0)
}

/// Find opposite claims about a fact and competing subjects for a single-filler relation.
pub fn find_conflicts(text: &str, opts: &Options) -> Result<Vec<Conflict>> {
    find_conflicts_in(text, opts, &Context::default())
}

/// `find_conflicts` with a shared [`Context`].
pub fn find_conflicts_in(text: &str, opts: &Options, context: &Context) -> Result<Vec<Conflict>> {
    let candidates = collect_candidates(&WordTable::new(text), opts, context, None)?;
    let (aggregates, single_filler) = relations::aggregate::aggregate(candidates);
    Ok(relations::aggregate::find_conflicts(
        &aggregates,
        &single_filler,
    ))
}

/// Extract candidates, aggregates and conflicts in one pass.
pub fn analyze(text: &str, opts: &Options) -> Result<Analysis> {
    analyze_in(text, opts, &Context::default())
}

/// `analyze` with a shared [`Context`].
pub fn analyze_in(text: &str, opts: &Options, context: &Context) -> Result<Analysis> {
    Ok(analysis_from_candidates(collect_candidates(
        &WordTable::new(text),
        opts,
        context,
        None,
    )?))
}

/// Analyze relations and return the character profiles used to resolve them.
pub fn analyze_document(text: &str, opts: &Options) -> Result<DocumentAnalysis> {
    analyze_document_in(text, opts, &Context::default())
}

/// `analyze_document` with a shared [`Context`].
pub fn analyze_document_in(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<DocumentAnalysis> {
    analyze_document_inner(
        text,
        opts,
        context,
        None,
        Resolution::default(),
        QuoteMerging::default(),
        false,
        None,
    )
}

/// Whether the prose may contain quoted speech or dash-led turns worth reading together.
pub fn has_dialogue_cues(text: &str) -> bool {
    text.chars().any(dialogue::quotes::is_speech_mark)
        || text.lines().any(|line| {
            let body = line.trim_start();
            body.starts_with(['—', '–'])
                || dialogue::quotes::has_paired_quote_marks(body.trim_end())
        })
}

/// Byte ranges of the speech in `text`, its quotation marks and turn dashes included, read by the
/// quotation rules of `opts.language`. A speaker tag inside the speech, as in
/// `« Oui, dit-il, je viens. »` or `— Non voglio, disse Elena.`, lies between two ranges.
///
/// # Errors
///
/// Returns an error for oversized text.
pub fn speech_spans(text: &str, opts: &Options) -> Result<Vec<[usize; 2]>> {
    crate::error::check_text_len(text)?;
    let pack = language_pack(opts.language, false);
    let mut carry = dialogue::quotes::Carry::new(text, pack);
    let mut spans = Vec::new();
    for (sentence, start) in segment::split_sentences(text, pack) {
        let scanned = carry.scan(text, sentence, start, pack);
        spans.extend(
            scanned
                .quotes
                .ranges()
                .iter()
                .map(|&(from, to)| [start + from, start + to]),
        );
    }
    Ok(spans)
}

/// Read names and attributed dialogue lines without extracting events or relations.
///
/// # Errors
///
/// Returns an error for invalid options, source evidence, cancellation, or oversized text.
pub fn analyze_names_and_dialogue(text: &str, opts: &Options) -> Result<NamesDialogueAnalysis> {
    analyze_names_and_dialogue_in(text, opts, &Context::default())
}

/// `analyze_names_and_dialogue` with a shared [`Context`].
///
/// # Errors
///
/// Returns an error for invalid options, source evidence, cancellation, or oversized text.
pub fn analyze_names_and_dialogue_in(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<NamesDialogueAnalysis> {
    let document = analyze_document_with_scope(
        text,
        opts,
        context,
        None,
        Resolution::default(),
        QuoteMerging::default(),
        false,
        None,
        DocumentScope::NamesAndDialogue,
    )?;
    Ok(NamesDialogueAnalysis {
        mentions: document.mentions,
        dialogue: document.dialogue,
    })
}

/// Read just the spans of name mentions and spoken passages, without attribution.
///
/// # Errors
///
/// Rejects invalid options and oversized text.
pub fn analyze_names_and_speech(text: &str, opts: &Options) -> Result<NamesAndSpeech> {
    analyze_names_and_speech_in(text, opts, &Context::default())
}

/// Read name and spoken spans using the same evidence and cancellation policy
/// as [`analyze_names_and_dialogue_in`]. Interrupted lines retain each spoken part.
///
/// # Errors
///
/// Rejects invalid options, source evidence, cancellation or oversized text.
pub fn analyze_names_and_speech_in(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<NamesAndSpeech> {
    names_and_speech(WordTable::new(text), opts, context)
}

impl crate::WordBoundaries<'_> {
    /// [`analyze_names_and_speech_in`] using the editor's word boundaries.
    ///
    /// # Errors
    ///
    /// Rejects invalid options, source evidence or cancellation.
    pub fn analyze_names_and_speech_in(
        &self,
        opts: &Options,
        context: &Context,
    ) -> Result<NamesAndSpeech> {
        names_and_speech(WordTable::with_runs(self.text, self.runs()), opts, context)
    }
}

fn names_and_speech(
    words: WordTable<'_>,
    opts: &Options,
    context: &Context,
) -> Result<NamesAndSpeech> {
    let document = read_scoped(
        words,
        opts,
        context,
        None,
        Resolution::default(),
        QuoteMerging::default(),
        false,
        None,
        DocumentScope::NamesAndSpeech,
        None,
    )?;
    let names = document
        .mentions
        .iter()
        .filter(|m| m.kind == MentionKind::Name)
        .map(|m| m.span)
        .collect();
    let spoken = document
        .dialogue
        .spoken_passages()
        .map(|(span, _)| span)
        .collect();
    context.proceed()?;
    Ok(NamesAndSpeech { names, spoken })
}

/// Run the document reader with a fixed identity decoder for comparison.
#[doc(hidden)]
pub fn analyze_document_with_resolution(
    text: &str,
    opts: &Options,
    resolution: Resolution,
    merging: QuoteMerging,
) -> Result<DocumentAnalysis> {
    analyze_document_inner(
        text,
        opts,
        &Context::default(),
        None,
        resolution,
        merging,
        false,
        None,
    )
}

/// Read the document and report the candidate identities inspected at each quotation.
#[doc(hidden)]
pub fn analyze_document_with_hypotheses(
    text: &str,
    opts: &Options,
    resolution: Resolution,
    merging: QuoteMerging,
) -> Result<(DocumentAnalysis, ResolutionTrace)> {
    let mut hypotheses = ResolutionTrace::default();
    let result = analyze_document_inner(
        text,
        opts,
        &Context::default(),
        None,
        resolution,
        merging,
        false,
        Some(&mut hypotheses),
    )?;
    Ok((result, hypotheses))
}

/// Read the document and report how likely each person is to say each line.
#[cfg(feature = "model")]
pub(crate) fn analyze_document_weighed(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<(DocumentAnalysis, Vec<Rereading>)> {
    let mut hypotheses = ResolutionTrace::default();
    let result = analyze_document_inner(
        text,
        opts,
        context,
        None,
        Resolution::default(),
        QuoteMerging::default(),
        false,
        Some(&mut hypotheses),
    )?;
    Ok((result, hypotheses.rereading))
}

/// Analyze English prose with an optional caller-provided dependency forest.
///
/// # Errors
///
/// Returns an error for invalid source offsets, governor indices, cycles, or a non-English language.
pub fn analyze_document_with_syntax(
    text: &str,
    opts: &Options,
    syntax: &[SyntaxToken],
    inference: SyntaxInference,
) -> Result<DocumentAnalysis> {
    analyze_document_with_syntax_in(text, opts, &Context::default(), syntax, inference)
}

/// Analyze English prose with predicted syntax and shared identity, cancellation, and thread context.
///
/// # Errors
///
/// Returns an error for invalid source offsets, governor indices, cycles, or a non-English language.
pub fn analyze_document_with_syntax_in(
    text: &str,
    opts: &Options,
    context: &Context,
    syntax: &[SyntaxToken],
    inference: SyntaxInference,
) -> Result<DocumentAnalysis> {
    crate::error::check_text_len(text)?;
    if opts.language != Language::English {
        return Err(NarrativeGraphError::UnsupportedSyntaxLanguage);
    }
    let forest = events::DependencyForest::new(text, syntax)?;
    analyze_document_inner(
        text,
        opts,
        context,
        Some((forest, inference)),
        Resolution::default(),
        QuoteMerging::default(),
        false,
        None,
    )
}

/// `analyze_document` as the speaker model's training reader read the text: the current reader
/// with the speech verbs of the training build.
#[doc(hidden)]
pub fn analyze_document_as_trained(text: &str, opts: &Options) -> Result<DocumentAnalysis> {
    analyze_document_inner(
        text,
        opts,
        &Context::default(),
        None,
        Resolution::default(),
        QuoteMerging::default(),
        true,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn analyze_document_inner(
    text: &str,
    opts: &Options,
    context: &Context,
    syntax: Option<(events::DependencyForest<'_>, SyntaxInference)>,
    resolution: Resolution,
    merging: QuoteMerging,
    trained_speech: bool,
    trace: Option<&mut ResolutionTrace>,
) -> Result<DocumentAnalysis> {
    analyze_document_with_scope(
        text,
        opts,
        context,
        syntax,
        resolution,
        merging,
        trained_speech,
        trace,
        DocumentScope::Full,
    )
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DocumentScope {
    #[default]
    Full,
    Evidence,
    NamesAndDialogue,
    NamesAndSpeech,
}

impl DocumentScope {
    fn names_only(self) -> bool {
        matches!(self, Self::NamesAndDialogue | Self::NamesAndSpeech)
    }
}

#[cfg(test)]
thread_local! {
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[allow(clippy::too_many_arguments)]
fn analyze_document_with_scope(
    text: &str,
    opts: &Options,
    context: &Context,
    syntax: Option<(events::DependencyForest<'_>, SyntaxInference)>,
    resolution: Resolution,
    merging: QuoteMerging,
    trained_speech: bool,
    trace: Option<&mut ResolutionTrace>,
    scope: DocumentScope,
) -> Result<DocumentAnalysis> {
    read_scoped(
        WordTable::new(text),
        opts,
        context,
        syntax,
        resolution,
        merging,
        trained_speech,
        trace,
        scope,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn read_scoped(
    words: WordTable<'_>,
    opts: &Options,
    context: &Context,
    syntax: Option<(events::DependencyForest<'_>, SyntaxInference)>,
    resolution: Resolution,
    merging: QuoteMerging,
    trained_speech: bool,
    trace: Option<&mut ResolutionTrace>,
    scope: DocumentScope,
    extra: Option<Extra<'_>>,
) -> Result<DocumentAnalysis> {
    #[cfg(test)]
    READS.with(|count| count.set(count.get() + 1));
    let discovery = matches!(extra, Some(Extra::Identities(_)));
    let reports = matches!(extra, Some(Extra::Reports(_)));
    let guess = trace.is_none() && !trained_speech;
    let mut evidence = DocumentEvidence {
        resolution,
        merging,
        trained_speech,
        scope,
        observations: discovery.then(Vec::new),
        speaker_reports: reports.then(BTreeMap::new),
        hypotheses: (trace.is_some() || discovery).then(ResolutionTrace::default),
        ..DocumentEvidence::default()
    };
    let text = words.text();
    let mut emitted = collect_candidates(&words, opts, context, Some(&mut evidence))?;
    context.proceed()?;
    for mention in &mut evidence.mentions {
        if mention.kind == MentionKind::Pronoun {
            mention.confidence = evidence
                .chances
                .get(&mention.span)
                .map(|chance| (chance * 1_000.0).round() / 1_000.0);
        }
    }
    evidence.mentions.sort_by_key(|m| m.span);
    evidence.mentions.dedup();
    let mut document = DocumentAnalysis {
        analysis: Analysis {
            candidates: Vec::new(),
            aggregates: Vec::new(),
            conflicts: Vec::new(),
        },
        characters: evidence.characters,
        mentions: evidence.mentions,
        timeline: Vec::new(),
        events: evidence.events,
        propositions: evidence.propositions,
        proposition_links: evidence.proposition_links,
        story: Default::default(),
        knowledge: evidence.knowledge,
        dialogue: evidence.dialogue,
        locks: evidence.locks,
        transfers: evidence.transfers,
        attributes: evidence.attributes,
    };
    let renames = join_names(&words, opts, &mut document, None);
    if let Some(mut hypotheses) = evidence.hypotheses {
        for id in hypotheses
            .quotes
            .iter_mut()
            .flat_map(|row| &mut row.candidates)
            .filter_map(|(id, _)| id.as_mut())
            .chain(hypotheses.rereading.iter_mut().flat_map(|line| {
                line.possible
                    .iter_mut()
                    .map(|(id, ..)| id)
                    .chain(line.speaker.as_mut())
            }))
            .chain(hypotheses.referents.iter_mut().flat_map(|referent| {
                referent
                    .possible
                    .iter_mut()
                    .filter(|(_, described, ..)| !described)
                    .map(|(id, ..)| id)
            }))
        {
            if let Some(rename) = renames.get(id.as_str()) {
                id.clone_from(rename);
            }
        }
        if let Some(items) = &mut evidence.observations {
            discovery::alternatives(items, &hypotheses);
        }
        if let Some(out) = trace {
            *out = hypotheses;
        }
    }
    entities::identities::attribute_within_cast(&mut document, &opts.cast);
    for line in &mut document.dialogue.lines {
        line.supplied &= line.speaker.is_some();
    }
    if opts.language == Language::English {
        dialogue::script::apply(text, &mut document);
        let dropped = entities::names::drop_sentence_openers(&words, &mut document);
        emitted.retain(|Emitted { candidate, .. }| {
            !dropped.contains(&candidate.subject) && !dropped.contains(&candidate.object)
        });
    }
    if scope == DocumentScope::NamesAndSpeech {
        context.proceed()?;
        return Ok(document);
    }
    if opts.language == Language::English {
        // Weighing leaves a line unnamed when nobody is likely enough, and guessing from turns then
        // is wrong more often than right.
        if !evidence.weighed {
            dialogue::listeners::fill_speakers_from_alternation(text, &mut document);
        }
        entities::names::note_articles(text, &mut document);
        entities::names::drop_unused(&mut document, opts, emitted.iter().map(|e| &e.candidate));
        if !evidence.weighed {
            dialogue::listeners::fill_from_turns(text, &mut document);
            let heard = dialogue::listeners::chances(&document.dialogue.lines);
            for (line, heard) in document.dialogue.lines.iter_mut().zip(heard) {
                line.listener_confidence = heard;
            }
        }
    }
    context.proceed()?;
    if scope == DocumentScope::NamesAndDialogue {
        context.attribute_addressees(&mut document, opts);
        dialogue::guesses::finish(&mut document, guess);
        return Ok(document);
    }
    let joint_syntax = syntax
        .as_ref()
        .is_some_and(|(_, inference)| *inference == SyntaxInference::Joint);
    if let Some((forest, inference)) = syntax {
        forest.decode(&mut document, inference);
    }
    let supplied_addressees = context.attribute_addressees(&mut document, opts);
    document.propositions.sort_by_key(|p| p.predicate);
    document.propositions.dedup_by_key(|p| p.predicate);
    events::attribute(
        text,
        language_pack(Language::English, trained_speech).speech_verbs,
        &mut document.propositions,
        &mut document.proposition_links,
        &document.dialogue,
    );
    if joint_syntax {
        events::ground_syntax_attribution(
            text,
            &mut document.propositions,
            &document.proposition_links,
        );
    }
    if !document.proposition_links.is_empty() {
        let exists = |span| {
            document
                .propositions
                .binary_search_by_key(&span, |p| p.predicate)
                .is_ok()
        };
        document
            .proposition_links
            .retain(|link| link.from != link.to && exists(link.from) && exists(link.to));
    }
    document
        .proposition_links
        .sort_by_key(|link| (link.cue, link.from, link.to, link.kind));
    document.proposition_links.dedup();
    context.proceed()?;
    if opts.language == Language::English {
        events::qualify_turns_and_propositions(text, &mut document, context.threads(text));
        if scope == DocumentScope::Full || !document.dialogue.lines.is_empty() {
            document.story = story::read(
                text,
                &document,
                &supplied_addressees,
                context.threads(text),
                scope == DocumentScope::Full,
            );
        }
    }
    if !renames.is_empty() {
        settle(&mut emitted, opts, &renames);
    }
    emitted.retain(|Emitted { candidate, .. }| relations::suits_title(candidate, &pack::ENGLISH));
    claims::attribute(text, &mut emitted, &document.dialogue.lines);
    if opts.selection == Selection::HighPrecision {
        emitted.retain(|fact| fact.selected(opts.selection));
    }
    if scope == DocumentScope::Evidence {
        document.timeline = emitted
            .iter()
            .filter(|fact| extraction::state_ending(fact.ends_state, fact.polarity))
            .map(Emitted::occurrence)
            .collect();
        emitted.retain(|fact| fact.selected(opts.selection));
        document.analysis.aggregates = relations::aggregate::aggregate(emitted).0;
    } else {
        if let Some(Extra::Section(rows)) = extra {
            *rows = emitted;
            dialogue::guesses::finish(&mut document, guess);
            return Ok(document);
        }
        document.timeline = emitted.iter().map(Emitted::occurrence).collect();
        emitted.retain(|fact| fact.selected(opts.selection));
        document.analysis = analysis_from_candidates(emitted);
    }
    dialogue::guesses::finish(&mut document, guess);
    if let Some(Extra::Reports(out)) = extra {
        *out = evidence.speaker_reports.unwrap_or_default();
    } else if let Some(Extra::Identities(out)) = extra {
        *out = evidence.observations.unwrap_or_default();
    }
    Ok(document)
}

/// Reconcile an external reader in one pass, retaining the subject of each reporting clause.
///
/// # Errors
///
/// Propagates analysis failures and invalid reader evidence, including stale quotation ranges.
pub fn analyze_reader_dialogue_in(
    text: &str,
    evidence: &crate::ReaderEvidence,
    opts: &Options,
    context: &Context,
) -> Result<crate::ReaderDialogue> {
    let mut reports = BTreeMap::new();
    let document = read_scoped(
        WordTable::new(text),
        opts,
        context,
        None,
        Resolution::default(),
        QuoteMerging::default(),
        false,
        None,
        DocumentScope::Full,
        Some(Extra::Reports(&mut reports)),
    )?;
    document.reconcile_with_reports(text, evidence, opts, &reports)
}

#[derive(Default)]
pub(crate) struct SpeakerCues {
    pub subject: Option<[usize; 2]>,
    pub mention: Option<[usize; 2]>,
}

pub(crate) type SpeakerReports = BTreeMap<[usize; 2], SpeakerCues>;

enum Extra<'a> {
    Reports(&'a mut SpeakerReports),
    Identities(&'a mut Vec<IdentityObservation>),
    Section(&'a mut Vec<Emitted>),
}

/// Put every name of one person under one identity, and report each identity that gave way.
fn join_names(
    words: &WordTable<'_>,
    opts: &Options,
    document: &mut DocumentAnalysis,
    lines: Option<&[crate::DialogueLine]>,
) -> BTreeMap<String, String> {
    let text = words.text();
    for character in &mut document.characters {
        let mut aliases: Vec<String> = Vec::with_capacity(character.aliases.len());
        for original in character.aliases.drain(..) {
            let alias = entities::surface(&original);
            if !alias.is_empty() && !aliases.iter().any(|a| a == alias.as_ref()) {
                aliases.push(if alias == original {
                    original
                } else {
                    alias.into_owned()
                });
            }
        }
        character.aliases = aliases;
    }
    if opts.language == Language::German {
        let genitives = entities::names::genitive_variants(text, document, &pack::GERMAN);
        entities::ids::rewrite_ids(document, &genitives, &BTreeSet::new());
    }
    let mut forced = entities::names::prefixed_variants(words, document);
    forced.extend(entities::names::unmentioned_variants(text, document));
    if opts.language == Language::English {
        forced.extend(entities::variants::of_one_person(
            text,
            document,
            lines.unwrap_or(&document.dialogue.lines),
        ));
    }
    entities::identities::join_forcing(document, opts, &forced)
}

/// The joins that [`join_names`] would make from what the resolver knows.
fn names_to_join(
    words: &WordTable<'_>,
    opts: &Options,
    document: &entities::coreference::Document<'_>,
    mentions: &[Vec<entities::EntityCandidate>],
    characters: &[CharacterProfile],
    dialogue: &Dialogue,
) -> BTreeMap<String, String> {
    let mentions = document
        .sentences
        .iter()
        .zip(mentions)
        .flat_map(|(sentence, mentions)| {
            mentions.iter().map(|mention| CharacterMention {
                id: mention.normalized.clone(),
                kind: mention_kind(sentence, mention),
                span: [sentence.start + mention.start, sentence.start + mention.end],
                confidence: None,
            })
        })
        .collect();
    let mut known = DocumentAnalysis {
        analysis: Analysis {
            candidates: Vec::new(),
            aggregates: Vec::new(),
            conflicts: Vec::new(),
        },
        characters: characters.to_vec(),
        mentions,
        timeline: Vec::new(),
        events: Vec::new(),
        propositions: Vec::new(),
        proposition_links: Vec::new(),
        story: Default::default(),
        knowledge: Vec::new(),
        dialogue: Dialogue::default(),
        locks: Vec::new(),
        transfers: Vec::new(),
        attributes: Vec::new(),
    };
    join_names(words, opts, &mut known, Some(&dialogue.lines))
}

/// The distinct triples among the claims that are asserted.
fn asserted(emitted: Vec<Emitted>) -> Vec<TripleCandidate> {
    let mut candidates = emitted
        .into_iter()
        .filter(|e| e.polarity == Polarity::Asserted)
        .map(|e| e.candidate)
        .collect();
    dedup_candidates(&mut candidates);
    candidates
}

/// The triples the caller has ruled out.
fn rejected(opts: &Options) -> BTreeSet<(&str, &str, &str)> {
    opts.rejections
        .iter()
        .map(|r| (r.subject.as_str(), r.relation.as_str(), r.object.as_str()))
        .collect()
}

fn analysis_from_candidates(emitted: Vec<Emitted>) -> Analysis {
    let mut candidates: Vec<TripleCandidate> = emitted
        .iter()
        .filter(|e| e.polarity == Polarity::Asserted)
        .map(|e| e.candidate.clone())
        .collect();
    dedup_candidates(&mut candidates);
    let (aggregates, single_filler) = relations::aggregate::aggregate(emitted);
    let conflicts = relations::aggregate::find_conflicts(&aggregates, &single_filler);
    Analysis {
        candidates,
        aggregates,
        conflicts,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Emitted {
    candidate: TripleCandidate,
    polarity: Polarity,
    single_filler: bool,
    state: Option<RelationshipState>,
    ends_state: bool,
    symmetric: bool,
    claim: claims::Claim,
    evidence: Option<FactEvidence>,
}

impl Emitted {
    fn selected(&self, selection: Selection) -> bool {
        match selection {
            Selection::HighPrecision => {
                self.claim.holds()
                    && self.claim.factuality == Factuality::Asserted
                    && self.candidate.rule != dialogue::TURN_RULE
            }
            Selection::Standard => self.claim.holds(),
            Selection::Discovery => true,
        }
    }

    fn occurrence(&self) -> FactOccurrence {
        let supplied = self
            .evidence
            .as_ref()
            .is_some_and(|e| e.subject.supplied.is_some() || e.object.supplied.is_some());
        FactOccurrence {
            candidate: self.candidate.clone(),
            polarity: self.polarity,
            state: self.state,
            ends_state: self.ends_state,
            calibrated_confidence: crate::rule_calibration(&self.candidate.rule)
                .filter(|_| self.claim.holds() && !supplied)
                .map(|calibration| calibration.estimate(self.candidate.confidence)),
            factuality: self.claim.factuality,
            modality: self.claim.modality,
            speaker: self.claim.speaker.clone(),
            evidence: self.evidence.clone(),
        }
    }
}

/// Apply identity renames, then restore what they can break: participants that are now one
/// person, the fixed order of symmetric pairs, and the caller's rejections.
fn settle(emitted: &mut Vec<Emitted>, opts: &Options, renames: &BTreeMap<String, String>) {
    let rejected = rejected(opts);
    emitted.retain_mut(|fact| {
        let triple = &mut fact.candidate;
        for id in [&mut triple.subject, &mut triple.object]
            .into_iter()
            .chain(&mut fact.claim.speaker)
        {
            if let Some(name) = renames.get(id.as_str()) {
                id.clone_from(name);
            }
        }
        if triple.subject == triple.object {
            return false;
        }
        if fact.symmetric && triple.object < triple.subject {
            std::mem::swap(&mut triple.subject, &mut triple.object);
            if let Some(evidence) = &mut fact.evidence {
                std::mem::swap(&mut evidence.subject, &mut evidence.object);
            }
        }
        let (subject, relation, object) = (
            triple.subject.as_str(),
            triple.relation.as_str(),
            triple.object.as_str(),
        );
        !rejected.contains(&(subject, relation, object))
            && !(fact.symmetric && rejected.contains(&(object, relation, subject)))
    });
}

fn collect_candidates(
    words: &WordTable<'_>,
    opts: &Options,
    context: &Context,
    evidence: Option<&mut DocumentEvidence>,
) -> Result<Vec<Emitted>> {
    let text = words.text();
    crate::error::check_text_len(text)?;
    let min_confidence = confidence_threshold(opts)?;
    context.validate(text)?;
    context.proceed()?;
    let opts = &*entities::identities::with_cast(opts);
    let documented = evidence.is_some();
    let names_only = evidence.as_ref().is_some_and(|e| e.scope.names_only());
    let found = if opts.language == Language::Chinese {
        chinese::read(text, opts, evidence)
            .into_iter()
            .map(Found::from)
            .collect()
    } else {
        read_sentences(words, opts, context, evidence)?
    };
    if names_only {
        return Ok(Vec::new());
    }
    let mut emitted = emit(found, min_confidence);
    settle(&mut emitted, opts, &BTreeMap::new());
    if !documented {
        emitted.retain(|fact| fact.selected(opts.selection));
    }
    Ok(emitted)
}

fn read_sentences(
    words: &WordTable<'_>,
    opts: &Options,
    context: &Context,
    mut evidence: Option<&mut DocumentEvidence>,
) -> Result<Vec<Found>> {
    let pack = language_pack(
        opts.language,
        evidence.as_ref().is_some_and(|e| e.trained_speech),
    );
    // The contextual resolver is English-only; the other packs use the original proposals.
    if let Some(e) = evidence.as_mut().filter(|_| {
        matches!(
            opts.language,
            Language::Spanish
                | Language::Portuguese
                | Language::Italian
                | Language::German
                | Language::French
        )
    }) {
        e.resolution = Resolution::Legacy;
    }
    let revised = evidence
        .as_ref()
        .is_some_and(|e| e.resolution != Resolution::Legacy);
    let document = entities::coreference::Document::read(words, opts, pack, context, revised)?;
    collect_document(words, opts, pack, &document, context, evidence)
}

/// A relation with the document offset of the text its spans are relative to.
struct Found {
    relation: relations::RelationCandidate,
    offset: usize,
    evidence: Option<FactEvidence>,
}

impl From<relations::RelationCandidate> for Found {
    fn from(relation: relations::RelationCandidate) -> Self {
        Self {
            relation,
            offset: 0,
            evidence: None,
        }
    }
}

fn mention_kind(
    sentence: &entities::coreference::Sentence<'_>,
    mention: &entities::EntityCandidate,
) -> MentionKind {
    if mention.pronoun {
        MentionKind::Pronoun
    } else if sentence
        .named()
        .binary_search_by_key(&mention.start, |m| m.start)
        .is_ok_and(|i| sentence.named()[i].end == mention.end)
    {
        MentionKind::Name
    } else {
        MentionKind::Description
    }
}

fn fact_evidence(
    sentence: &entities::coreference::Sentence<'_>,
    entities: &[entities::EntityCandidate],
    source: relations::Source,
) -> FactEvidence {
    let at = |[start, end]: [usize; 2]| [sentence.start + start, sentence.start + end];
    let mention = |span: [usize; 2]| MentionEvidence {
        span: at(span),
        kind: entities
            .iter()
            .find(|m| [m.start, m.end] == span)
            .map_or(MentionKind::Description, |m| mention_kind(sentence, m)),
        supplied: entities
            .iter()
            .find(|m| [m.start, m.end] == span)
            .and_then(|m| m.supplied),
    };
    FactEvidence {
        sentence: at([0, sentence.text.len()]),
        cue: at(source.cue),
        subject: mention(source.subject),
        object: mention(source.object),
    }
}

fn confidence_threshold(opts: &Options) -> Result<f32> {
    let min_confidence = opts.min_confidence.unwrap_or(0.0);
    if !(0.0..=1.0).contains(&min_confidence) {
        return Err(crate::NarrativeGraphError::InvalidConfidenceThreshold(
            min_confidence,
        ));
    }

    Ok(min_confidence)
}

#[derive(Default)]
struct DocumentEvidence {
    scope: DocumentScope,
    resolution: Resolution,
    merging: QuoteMerging,
    /// Read with the speaker model's training speech verbs.
    trained_speech: bool,
    hypotheses: Option<ResolutionTrace>,
    speaker_reports: Option<SpeakerReports>,
    observations: Option<Vec<IdentityObservation>>,
    characters: Vec<CharacterProfile>,
    /// Identities the resolver found to name a person under another identity.
    joins: BTreeMap<String, String>,
    /// The weighed speakers, until the listeners of the lines are weighed too.
    reading: Option<dialogue::resolver::reread::Reading>,
    /// Whether speakers, listeners and pronouns were weighed, each with its chance.
    weighed: bool,
    /// Lines whose tag or wording states whom they are spoken to.
    addressed: BTreeSet<[usize; 2]>,
    /// Lines spoken to several people at once.
    shared: BTreeSet<[usize; 2]>,
    /// Quotations inside the characters' speech.
    nested: Vec<[usize; 2]>,
    mentions: Vec<CharacterMention>,
    /// How likely each weighed pronoun means who it is linked to.
    chances: BTreeMap<[usize; 2], f32>,
    events: Vec<EventCandidate>,
    propositions: Vec<Proposition>,
    proposition_links: Vec<PropositionLink>,
    knowledge: Vec<KnowledgeFact>,
    dialogue: Dialogue,
    locks: Vec<LockEvidence>,
    transfers: Vec<TransferEvidence>,
    attributes: Vec<AttributeEvidence>,
}

impl DocumentEvidence {
    /// Add what a later run of sentences yields.
    fn absorb(&mut self, mut next: Self) {
        self.mentions.append(&mut next.mentions);
        self.events.append(&mut next.events);
        self.propositions.append(&mut next.propositions);
        self.proposition_links.append(&mut next.proposition_links);
        self.knowledge.append(&mut next.knowledge);
        self.locks.append(&mut next.locks);
        self.transfers.append(&mut next.transfers);
        self.attributes.append(&mut next.attributes);
    }
}

/// The pack that reads `language`; English for a language without one.
fn language_pack(language: Language, trained_speech: bool) -> &'static LanguagePack {
    match language {
        Language::Spanish => &pack::SPANISH,
        Language::Portuguese => &pack::PORTUGUESE,
        Language::Italian => &pack::ITALIAN,
        Language::German => &pack::GERMAN,
        Language::French => &pack::FRENCH,
        _ if trained_speech => &pack::ENGLISH_TRAINED,
        _ => &pack::ENGLISH,
    }
}

fn collect_document(
    words: &WordTable<'_>,
    opts: &Options,
    pack: &LanguagePack,
    document: &entities::coreference::Document<'_>,
    context: &Context,
    mut evidence: Option<&mut DocumentEvidence>,
) -> Result<Vec<Found>> {
    let text = words.text();
    let names_only = evidence.as_ref().is_some_and(|e| e.scope.names_only());
    if let Some(out) = evidence
        .as_deref_mut()
        .and_then(|e| e.observations.as_mut())
    {
        discovery::observe(out, document, opts, pack, context)?;
    }
    let mut recent = entities::coreference::Recent::default();
    let register = &document.register;
    let mut turn = dialogue::Turn::new(evidence.is_some(), &opts.cast);
    let mut spoken = Vec::new();
    let mut found = Vec::new();
    let read = |sentence: &entities::coreference::Sentence<'_>,
                turn: &mut dialogue::Turn,
                recent: &mut entities::coreference::Recent,
                spoken: &mut Vec<relations::RelationCandidate>| {
        if sentence.paragraph_start {
            spoken.extend(turn.finish(&opts.ontology, register, pack, false));
        }
        let entities = document.mentions(sentence, recent, pack);
        turn.observe(
            sentence.text,
            sentence.start,
            &entities,
            &sentence.quotes,
            sentence.opened,
            pack,
        );
        entities
    };

    let revised = evidence
        .as_ref()
        .is_some_and(|e| e.resolution != Resolution::Legacy);
    // Who a pronoun means depends on the sentences before it, so this pass goes in order.
    let mut mentions = document
        .sentences
        .iter()
        .map(|sentence| {
            context.proceed()?;
            Ok(read(sentence, &mut turn, &mut recent, &mut spoken))
        })
        .collect::<Result<Vec<_>>>()?;
    if let Some(evidence) = evidence.as_deref_mut().filter(|_| revised) {
        let baseline = close_dialogue(
            words,
            opts,
            pack,
            register,
            std::mem::take(&mut turn),
            &mut spoken,
        );
        evidence.characters = document.characters();
        evidence.dialogue = Dialogue::from_lines(dialogue::merge_interrupted(
            text,
            baseline.lines,
            pack,
            evidence.merging,
        ));
        dialogue::resolver::resolve(words, document, opts, context, &mut mentions, evidence)?;
        if evidence.scope != DocumentScope::NamesAndSpeech {
            let supplied = context.supplied(
                opts,
                || evidence.characters.clone(),
                mentions.iter().flatten(),
            );
            if opts.language == Language::English && evidence.merging.reconstructs() {
                read_people(
                    text,
                    opts,
                    document,
                    &mut mentions,
                    evidence,
                    &supplied,
                    pack,
                    context.threads(text),
                )?;
                read_speech_pronouns(text, document, &mut mentions, evidence, pack);
                evidence.weighed = true;
            } else {
                supplied.attribute(&mut evidence.dialogue.lines, &evidence.joins);
            }
        }
        if !names_only {
            let lines = &evidence.dialogue.lines;
            let mut last_end = 0;
            let ends: Vec<_> = lines
                .iter()
                .map(|line| {
                    last_end = last_end.max(line.span[1]);
                    last_end
                })
                .collect();
            spoken.retain(|relation| {
                let [a, b] = relation.span;
                let first = ends.partition_point(|&end| end <= a);
                lines[first..]
                    .iter()
                    .take_while(|line| line.span[0] < b)
                    .any(|line| {
                        line.span[1] > a
                            && line.speaker.as_deref() == Some(&relation.subject)
                            && line.listener.as_deref() == Some(&relation.object)
                    })
            });
            dialogue::relate_turns(&document.sentences, lines, &opts.ontology, &mut spoken);
        }
    }

    let recovered: Vec<_> = evidence
        .as_ref()
        .filter(|_| !names_only)
        .into_iter()
        .flat_map(|e| &e.dialogue.lines)
        .flat_map(|line| &line.spoken_spans)
        .copied()
        .filter(|&[a, b]| text[a..b].starts_with(['‘', '\'']) && text[a..b].ends_with(['’', '\'']))
        .collect();
    let supplied = context.supplied(
        opts,
        || match &evidence {
            Some(evidence) if revised => evidence.characters.clone(),
            _ => document.characters(),
        },
        document
            .sentences
            .iter()
            .enumerate()
            .flat_map(|(i, sentence)| {
                if revised {
                    mentions[i].as_slice()
                } else {
                    sentence.named()
                }
            }),
    );
    let reading = Reading {
        document,
        mentions: &mentions,
        supplied: &supplied,
        recovered: &recovered,
        opts,
        pack,
        context,
        documented: evidence.is_some(),
        weighed: evidence.as_ref().is_some_and(|evidence| evidence.weighed),
        ordinary: if names_only {
            BTreeMap::new()
        } else {
            ordinary_words(words, opts, document, &mentions)
        },
        names_only,
    };
    let parts = crate::parallel::ranges(mentions.len(), context.threads(text), |range| {
        reading.part(range)
    })?;
    let mut calendar = events::Calendar::default();
    for mut part in parts {
        found.append(&mut part.found);
        if let Some(evidence) = evidence.as_deref_mut() {
            calendar.append(part.calendar, &mut part.evidence.proposition_links);
            evidence.absorb(part.evidence);
        }
    }
    if !revised {
        let baseline = close_dialogue(words, opts, pack, register, turn, &mut spoken);
        if let Some(evidence) = evidence.as_deref_mut() {
            evidence.characters = document.characters();
            evidence.dialogue = Dialogue::from_lines(dialogue::merge_interrupted(
                text,
                baseline.lines,
                pack,
                QuoteMerging::Frozen,
            ));
        }
    }
    if let Some(evidence) = evidence {
        if !revised && evidence.scope != DocumentScope::NamesAndSpeech {
            supplied.attribute(&mut evidence.dialogue.lines, &evidence.joins);
        }
    }
    if names_only {
        return Ok(Vec::new());
    }
    found.extend(spoken.into_iter().map(Found::from));
    found.sort_by_key(|f| {
        [
            f.offset + f.relation.span[0],
            f.offset + f.relation.span[1],
            usize::from(dialogue::is_rule(&f.relation.rule)),
        ]
    });

    Ok(found)
}

fn ordinary_words(
    words: &WordTable<'_>,
    opts: &Options,
    document: &entities::coreference::Document<'_>,
    mentions: &[Vec<entities::EntityCandidate>],
) -> BTreeMap<String, bool> {
    let mut opens: BTreeMap<&str, bool> = BTreeMap::new();
    for (sentence, mentions) in document.sentences.iter().zip(mentions) {
        for m in mentions {
            if !m.pronoun && !opts.aliases.contains_key(&m.text) {
                *opens.entry(&m.normalized).or_insert(true) &=
                    entities::opens_at(sentence.text, m.start, true);
            }
        }
    }
    opens.retain(|id, _| {
        !entities::given::is_given_name(id) && !opts.cast.iter().any(|member| member.id == *id)
    });
    let common = words.common(opens.keys().copied());
    common
        .into_iter()
        .map(|id| {
            let always = opens[id.as_str()];
            (id, always)
        })
        .collect()
}

/// A pronoun less likely than this to mean someone is not linked to them.
const WORTH_LINKING: f32 = 0.5;
/// Facts rest on “he” or “she” only when its referent is at least this likely.
const WORTH_STATING: f32 = 0.8;
/// Facts rest on who speaks to whom, and on “I” and “you”, only when the speaker and the listener
/// are at least this likely. A line whose chance was not measured counts as sure.
pub const WORTH_QUOTING: f32 = 0.85;
/// How often “you” is the listener and not a group or people in general, where the listener is
/// right.
const MEANS_LISTENER: f32 = 0.95;

/// A listener less likely than this is not named.
const WORTH_HEARING: f32 = 0.5;

/// Everyone named or meant in the text, in its order, each under the name kept for them.
fn marks<'a>(
    document: &entities::coreference::Document<'_>,
    mentions: &'a [Vec<entities::EntityCandidate>],
    joins: &'a BTreeMap<String, String>,
) -> Vec<Mark<'a>> {
    let mut marks: Vec<_> = document
        .sentences
        .iter()
        .zip(mentions)
        .flat_map(|(sentence, mentions)| {
            mentions.iter().map(|m| Mark {
                span: [sentence.start + m.start, sentence.start + m.end],
                who: joins.get(&m.normalized).unwrap_or(&m.normalized),
                pronoun: m.pronoun,
            })
        })
        .collect();
    marks.sort_by_key(|m| (m.span[0], std::cmp::Reverse(m.span[1])));
    marks
}

/// Decide whom each line is spoken to, who says the lines beside it in that light, and who each “he”
/// and “she” means. A likely pronoun replaces
/// what the sentence rules chose, and the rest are only reported with their chance.
#[allow(clippy::too_many_arguments)]
fn read_people(
    text: &str,
    opts: &Options,
    document: &entities::coreference::Document<'_>,
    mentions: &mut [Vec<entities::EntityCandidate>],
    evidence: &mut DocumentEvidence,
    supplied: &context::Supplied<'_>,
    pack: &LanguagePack,
    threads: usize,
) -> Result<()> {
    let people = referents::People::gather(referents::Setting {
        text,
        document,
        mentions,
        characters: &evidence.characters,
        joins: &evidence.joins,
        given: &opts.aliases,
        pack,
    });
    let lines = &mut evidence.dialogue.lines;
    let reading = evidence.reading.take();
    let first = match reading {
        Some(_) => people.listeners(text, lines, &evidence.addressed, None, threads)?,
        None => Vec::new(),
    };
    let mut earlier = None;
    if let Some(reading) = &reading {
        let heard: Vec<BTreeMap<_, _>> = first
            .iter()
            .map(|possible| possible.iter().map(|h| (h.who.as_str(), h.chance)))
            .map(Iterator::collect)
            .collect();
        let trace = evidence.hypotheses.as_mut().map(|t| &mut t.rereading[..]);
        let marks = pack
            .is_english()
            .then(|| marks(document, mentions, &evidence.joins));
        let said = reading.reconsider(text, lines, marks.as_deref(), &heard, trace, threads)?;
        earlier = Some(referents::listeners::Earlier { said, heard });
    }
    supplied.decide(lines, earlier.as_mut().map(|earlier| &mut earlier.said));
    let own: Vec<_> = lines
        .iter()
        .map(|line| (line.speaker.clone(), line.confidence))
        .collect();
    supplied.attribute(lines, &evidence.joins);
    if let Some(earlier) = &mut earlier {
        for ((line, own), said) in lines.iter().zip(own).zip(&mut earlier.said) {
            let (Some(speaker), Some(chance)) = (&line.speaker, line.confidence) else {
                continue;
            };
            if own != (Some(speaker.clone()), Some(chance)) {
                let others: f32 =
                    said.values().sum::<f32>() - said.get(&speaker[..]).unwrap_or(&0.0);
                let left = ((1.0 - chance) / others.max(1.0 - chance).max(f32::EPSILON)).min(1.0);
                said.values_mut().for_each(|other| *other *= left);
                if let Some(said) = said.get_mut(&speaker[..]) {
                    *said = chance;
                }
            }
        }
    }
    let heard = people.listeners(text, lines, &evidence.addressed, earlier.as_ref(), threads)?;
    for (line, possible) in lines.iter_mut().zip(&heard) {
        let best = possible
            .iter()
            .max_by(|a, b| a.chance.total_cmp(&b.chance))
            .filter(|hearer| hearer.chance >= WORTH_HEARING)
            .filter(|_| !evidence.shared.contains(&line.span));
        line.listener = best.map(|hearer| hearer.who.clone());
        line.listener_confidence = best.map(|hearer| (hearer.chance * 1_000.0).round() / 1_000.0);
    }
    if let Some(trace) = &mut evidence.hypotheses {
        trace.listeners = lines
            .iter()
            .zip(heard)
            .map(|(line, possible)| dialogue::resolver::WeighedListener {
                span: line.span,
                possible: possible
                    .into_iter()
                    .map(|p| (p.who, p.evidence.to_vec(), p.chance))
                    .collect(),
            })
            .collect();
    }
    let referents = people.referents(lines, threads)?;
    for referent in &referents {
        let sentence = &document.sentences[referent.sentence];
        let [start, end] = referent.at.map(|at| at - sentence.start);
        let entities = &mut mentions[referent.sentence];
        let best = referent
            .best()
            .filter(|&(_, chance)| chance >= WORTH_LINKING);
        let stated = best.filter(|&(_, chance)| chance >= WORTH_STATING && !referent.quoted);
        match entities.iter().position(|m| m.start < end && start < m.end) {
            Some(at) if entities[at].pronoun && entities[at].start == start => match stated {
                Some((who, _)) => entities[at].normalized = who.to_string(),
                None => {
                    entities.remove(at);
                }
            },
            Some(_) => continue,
            None => {
                if let Some((who, _)) = stated {
                    let at = entities.partition_point(|m| m.start < start);
                    entities.insert(
                        at,
                        entities::Pronoun {
                            text: referent.text,
                            start,
                            end,
                        }
                        .mention(who),
                    );
                }
            }
        }
        if let Some((who, chance)) = best {
            evidence.chances.insert(referent.at, chance);
            if stated.is_none() {
                evidence.mentions.push(CharacterMention {
                    id: who.to_string(),
                    kind: MentionKind::Pronoun,
                    span: referent.at,
                    confidence: None,
                });
            }
        }
    }
    if let Some(trace) = &mut evidence.hypotheses {
        trace.referents = referents
            .into_iter()
            .map(|referent| dialogue::resolver::WeighedReferent {
                span: referent.at,
                possible: referent
                    .possible
                    .into_iter()
                    .map(|p| (p.who, p.described, p.last, p.evidence.to_vec(), p.chance))
                    .collect(),
            })
            .collect();
    }
    Ok(())
}

/// Link “I” and “you” in speech to the line's speaker and listener, as surely as those are known.
fn read_speech_pronouns(
    text: &str,
    document: &entities::coreference::Document<'_>,
    mentions: &mut [Vec<entities::EntityCandidate>],
    evidence: &mut DocumentEvidence,
    pack: &LanguagePack,
) {
    for line in &evidence.dialogue.lines {
        let speaker = line.speaker.as_deref().zip(line.confidence);
        let you = line
            .listener_confidence
            .map(|chance| (chance * MEANS_LISTENER * 1_000.0).round() / 1_000.0);
        let listener = line.listener.as_deref().zip(you);
        for &[from, to] in &line.spoken_spans {
            let own = retelling(&text[from..to]).map_or(to, |at| from + at);
            for word in text[from..own].split(|c: char| !c.is_alphabetic()) {
                let found = if pack::lists(pack.first_person_pronouns, word)
                    && !word.eq_ignore_ascii_case("our")
                {
                    speaker
                } else if pack::lists(dialogue::resolver::SECOND_PERSON, word) {
                    listener
                } else {
                    continue;
                };
                let start = word.as_ptr() as usize - text.as_ptr() as usize;
                let at = [start, start + word.len()];
                let first = evidence.nested.partition_point(|span| span[1] <= at[0]);
                let quoted = evidence.nested.get(first).filter(|span| span[0] <= at[0]);
                if quoted.is_some_and(|inner| from < inner[0]) {
                    continue;
                }
                let Some(i) = document
                    .sentences
                    .partition_point(|s| s.start <= at[0])
                    .checked_sub(1)
                else {
                    continue;
                };
                let [start, end] = at.map(|offset| offset - document.sentences[i].start);
                if end > document.sentences[i].text.len() {
                    continue;
                }
                let entities = &mut mentions[i];
                let place = entities.partition_point(|m| m.start < start);
                if entities
                    .get(place)
                    .is_some_and(|m| m.pronoun && m.start == start && m.end == end)
                {
                    entities.remove(place);
                }
                let taken = place
                    .checked_sub(1)
                    .is_some_and(|before| entities[before].end > start)
                    || entities.get(place).is_some_and(|m| m.start < end);
                let Some((who, chance)) = found.filter(|&(_, c)| c >= WORTH_LINKING && !taken)
                else {
                    continue;
                };
                evidence.chances.insert(at, chance);
                if chance >= WORTH_QUOTING {
                    entities.insert(
                        place,
                        entities::EntityCandidate {
                            text: word.to_string(),
                            normalized: who.to_string(),
                            start,
                            end,
                            pronoun: true,
                            quoted: true,
                            supplied: None,
                        },
                    );
                } else {
                    evidence.mentions.push(CharacterMention {
                        id: who.to_string(),
                        kind: MentionKind::Pronoun,
                        span: at,
                        confidence: None,
                    });
                }
            }
        }
    }
}

/// Where a speaker starts to repeat another's words without quotation marks, as in “and then she
/// says, I hate you”.
fn retelling(speech: &str) -> Option<usize> {
    let words: Vec<_> = speech.split_whitespace().collect();
    words.windows(3).find_map(|three| {
        let [before, who, verb] = three else {
            return None;
        };
        let end = verb.as_ptr() as usize - speech.as_ptr() as usize + verb.len();
        (["says,", "said,", "says:", "said:"].contains(verb)
            && ["he", "she", "they"].contains(who)
            && !["as", "what", "like"].contains(&before.to_lowercase().as_str()))
        .then_some(end)
    })
}

/// Everything the last pass over the sentences reads, settled before it starts.
struct Reading<'a> {
    document: &'a entities::coreference::Document<'a>,
    mentions: &'a [Vec<entities::EntityCandidate>],
    supplied: &'a context::Supplied<'a>,
    recovered: &'a [[usize; 2]],
    opts: &'a Options,
    pack: &'a LanguagePack,
    context: &'a Context,
    /// Whether to collect more than relations.
    documented: bool,
    names_only: bool,
    /// Whether every pronoun was weighed, and kept only where it is likely enough.
    weighed: bool,
    /// See [`relations::Scope::ordinary`].
    ordinary: BTreeMap<String, bool>,
}

/// What a run of sentences yields.
#[derive(Default)]
struct Part {
    found: Vec<Found>,
    evidence: DocumentEvidence,
    calendar: events::Calendar,
}

impl Reading<'_> {
    fn part(&self, range: std::ops::Range<usize>) -> Result<Part> {
        let mut part = Part::default();
        let mut propositions = events::Reader::new(self.recovered);
        let mut reread = 0;
        if let Some(before) = range
            .start
            .checked_sub(1)
            .filter(|_| self.documented && !self.names_only)
        {
            let entities = self.entities(before);
            self.propose(before, &entities, &mut propositions, &mut part.evidence);
            reread = part.evidence.propositions.len();
            part.evidence.proposition_links.clear();
            propositions.begin_calendar();
        }
        for i in range {
            self.context.proceed()?;
            self.sentence(i, &mut propositions, &mut part);
        }
        part.evidence.propositions.drain(..reread);
        part.calendar = propositions.into_calendar();
        Ok(part)
    }

    fn entities(&self, i: usize) -> Cow<'_, [entities::EntityCandidate]> {
        self.supplied
            .complete(&self.document.sentences[i], &self.mentions[i], self.pack)
    }

    fn propose<'t>(
        &'t self,
        i: usize,
        entities: &[entities::EntityCandidate],
        propositions: &mut events::Reader<'t>,
        evidence: &mut DocumentEvidence,
    ) {
        let sentence = &self.document.sentences[i];
        if sentence.paragraph_start {
            propositions.break_paragraph();
        }
        propositions.extract(
            sentence.text,
            sentence.start,
            entities,
            &sentence.quotes,
            &mut evidence.propositions,
            &mut evidence.proposition_links,
        );
    }

    fn sentence<'t>(&'t self, i: usize, propositions: &mut events::Reader<'t>, part: &mut Part) {
        let (opts, pack, register) = (self.opts, self.pack, &self.document.register);
        let sentence = &self.document.sentences[i];
        let scope = relations::Scope {
            register,
            quotes: &sentence.quotes,
            weighed: self.weighed,
            ordinary: &self.ordinary,
        };
        let entities = &*self.entities(i);
        let evidence = &mut part.evidence;
        let clauses = evidence.propositions.len();
        if self.documented && !self.names_only {
            self.propose(i, entities, propositions, evidence);
            let objects =
                relations::objects::extract(sentence.text, sentence.start, entities, pack, &scope);
            evidence.locks.extend(objects.locks);
            evidence.transfers.extend(objects.transfers);
            evidence.attributes.extend(relations::attributes::extract(
                sentence.text,
                sentence.start,
                entities,
                pack,
                &scope,
            ));
        }
        if entities.is_empty() {
            return;
        }

        if self.documented {
            evidence.mentions.extend(
                entities
                    .iter()
                    .chain(sentence.descriptions())
                    .filter(|mention| !(mention.pronoun && pack::is_shared_pronoun(&mention.text)))
                    .filter_map(|mention| {
                        let kind =
                            entities::kinds::classify(sentence.text, mention, register, pack);
                        if !matches!(
                            kind,
                            entities::kinds::Kind::Person | entities::kinds::Kind::Unknown
                        ) {
                            return None;
                        }
                        let kind = mention_kind(sentence, mention);
                        Some(CharacterMention {
                            id: mention.normalized.clone(),
                            kind,
                            span: [sentence.start + mention.start, sentence.start + mention.end],
                            confidence: None,
                        })
                    }),
            );
            if self.names_only {
                return;
            }
            evidence.events.extend(events::legacy::extract(
                sentence.text,
                sentence.start,
                entities,
                pack,
                &scope,
            ));
        }
        let mut stated =
            relations::extract_relations(sentence.text, entities, &opts.ontology, pack, &scope);
        stated.extend(relations::knowledge::extract(
            sentence.text,
            sentence.start,
            entities,
            pack,
            &scope,
            &opts.ontology,
            self.documented.then_some(&mut evidence.knowledge),
        ));
        relations::clauses::extract(
            sentence.text,
            sentence.start,
            entities,
            &evidence.propositions[clauses..],
            pack,
            &scope,
            &opts.ontology,
            &mut stated,
        );
        claims::read(sentence, entities, &mut stated);
        part.found.extend(stated.into_iter().map(|relation| {
            Found {
                offset: sentence.start,
                evidence: relation
                    .source
                    .map(|source| fact_evidence(sentence, entities, source)),
                relation,
            }
        }));
    }
}

fn close_dialogue(
    words: &WordTable<'_>,
    opts: &Options,
    pack: &LanguagePack,
    register: &entities::register::Register,
    mut turn: dialogue::Turn,
    spoken: &mut Vec<relations::RelationCandidate>,
) -> Dialogue {
    spoken.extend(turn.finish(&opts.ontology, register, pack, true));
    let common = words.common(
        spoken
            .iter()
            .flat_map(|r| [r.subject.as_str(), r.object.as_str()])
            .chain(turn.line_names()),
    );
    spoken.retain(|r| {
        dialogue::is_voice(&r.subject, 2, &turn, register)
            && dialogue::is_voice(&r.object, 1, &turn, register)
            && ![&r.subject, &r.object]
                .iter()
                .any(|n| common.contains(*n) || pack.sentence_openers.contains(&n.as_str()))
    });
    turn.into_dialogue(&common, register, pack, &opts.aliases)
}

// Sentence-relative spans carry their source offset. Paragraph candidates already have absolute spans.
fn emit(found: Vec<Found>, min_confidence: f32) -> Vec<Emitted> {
    let mut candidates = Vec::new();
    for Found {
        relation: rel,
        offset,
        evidence,
    } in found
    {
        let confidence = relations::cooccurrence::score_confidence(rel.base, rel.gap);
        if confidence >= min_confidence {
            let span = [offset + rel.span[0], offset + rel.span[1]];
            let polarity = match rel.stance {
                relations::Stance::Asserted => Polarity::Asserted,
                relations::Stance::Denied => Polarity::Denied,
                relations::Stance::Suspended => continue,
            };

            candidates.push(Emitted {
                candidate: TripleCandidate {
                    subject: rel.subject,
                    relation: rel.relation,
                    object: rel.object,
                    confidence,
                    span,
                    rule: rel.rule,
                },
                polarity,
                single_filler: rel.single_filler,
                state: rel.state,
                ends_state: rel.ends_state,
                symmetric: rel.symmetric,
                claim: rel.claim,
                evidence,
            });
        }
    }

    candidates
}

fn dedup_candidates(candidates: &mut Vec<TripleCandidate>) {
    struct Best {
        confidence: f32,
        span: [usize; 2],
        rule: String,
    }

    let mut best: BTreeMap<(String, String, String), Best> = BTreeMap::new();

    for candidate in candidates.drain(..) {
        let TripleCandidate {
            subject,
            relation,
            object,
            confidence,
            span,
            rule,
        } = candidate;
        let evidence = Best {
            confidence,
            span,
            rule,
        };
        match best.entry((subject, relation, object)) {
            Entry::Vacant(entry) => {
                entry.insert(evidence);
            }
            Entry::Occupied(mut entry) => {
                if evidence.confidence > entry.get().confidence {
                    entry.insert(evidence);
                }
            }
        }
    }

    candidates.extend(
        best.into_iter()
            .map(|((subject, relation, object), b)| TripleCandidate {
                subject,
                relation,
                object,
                confidence: b.confidence,
                span: b.span,
                rule: b.rule,
            }),
    );
}
