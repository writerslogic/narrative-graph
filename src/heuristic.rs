mod chinese;
mod claims;
mod context;
mod dialogue;
mod entities;
mod events;
#[cfg(feature = "model")]
pub mod model;
pub mod pack;
mod relations;
mod segment;
mod words;

use crate::types::{
    AggregateTriple, Analysis, AttributeEvidence, CharacterMention, CharacterProfile, Conflict,
    Dialogue, DocumentAnalysis, EventCandidate, FactEvidence, FactOccurrence, Factuality,
    KnowledgeFact, Language, LockEvidence, MentionEvidence, MentionKind, Options, Polarity,
    Proposition, PropositionLink, RelationshipState, Selection, TransferEvidence, TripleCandidate,
};
use crate::{NarrativeGraphError, Result, SyntaxInference, SyntaxToken};
pub(crate) use events::calendar_relation;
use pack::LanguagePack;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

pub use context::Context;
pub use dialogue::resolver::{Resolution, ResolutionTrace};
#[doc(hidden)]
pub use dialogue::QuoteMerging;
pub use entities::extract_entities;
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
    crate::error::check_text_len(text)?;
    if opts.language != Language::English {
        return Err(NarrativeGraphError::UnsupportedSyntaxLanguage);
    }
    let forest = events::DependencyForest::new(text, syntax)?;
    analyze_document_inner(
        text,
        opts,
        &Context::default(),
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
    let mut evidence = DocumentEvidence {
        resolution,
        merging,
        trained_speech,
        hypotheses: trace.is_some().then(ResolutionTrace::default),
        ..DocumentEvidence::default()
    };
    let words = WordTable::new(text);
    let mut emitted = collect_candidates(&words, opts, context, Some(&mut evidence))?;
    context.proceed()?;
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
        knowledge: evidence.knowledge,
        dialogue: evidence.dialogue,
        locks: evidence.locks,
        transfers: evidence.transfers,
        attributes: evidence.attributes,
    };
    for character in &mut document.characters {
        let mut aliases = Vec::new();
        for alias in character.aliases.iter().map(|a| entities::surface(a)) {
            if !alias.is_empty() && !aliases.contains(&alias) {
                aliases.push(alias);
            }
        }
        character.aliases = aliases;
    }
    let mut forced = entities::names::prefixed_variants(&words, &document);
    forced.extend(entities::names::unmentioned_variants(text, &document));
    if opts.language == Language::English {
        forced.extend(entities::variants::of_one_person(text, &document));
    }
    let renames = entities::identities::join_forcing(&mut document, opts, &forced);
    if let (Some(out), Some(mut hypotheses)) = (trace, evidence.hypotheses) {
        for id in hypotheses
            .quotes
            .iter_mut()
            .flat_map(|row| &mut row.candidates)
            .filter_map(|(id, _)| id.as_mut())
        {
            if let Some(rename) = renames.get(id.as_str()) {
                id.clone_from(rename);
            }
        }
        *out = hypotheses;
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
        dialogue::listeners::fill_speakers_from_alternation(text, &mut document);
        entities::names::note_articles(text, &mut document);
        entities::names::drop_unused(&mut document, opts, emitted.iter().map(|e| &e.candidate));
        dialogue::listeners::fill_from_turns(text, &mut document);
    }
    context.proceed()?;
    let joint_syntax = syntax
        .as_ref()
        .is_some_and(|(_, inference)| *inference == SyntaxInference::Joint);
    if let Some((forest, inference)) = syntax {
        forest.decode(&mut document, inference);
    }
    document.propositions.sort_by_key(|p| p.predicate);
    document.propositions.dedup_by_key(|p| p.predicate);
    events::attribute(
        text,
        reader_pack(trained_speech).speech_verbs,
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
        events::qualify_turns_and_propositions(text, &mut document);
    }
    // Joining identities above can rename either participant.
    if !renames.is_empty() {
        settle(&mut emitted, opts, &renames);
    }
    claims::attribute(text, &mut emitted, &document.dialogue.lines);
    if opts.selection == Selection::HighPrecision {
        emitted.retain(|fact| fact.selected(opts.selection));
    }
    document.timeline = emitted.iter().map(Emitted::occurrence).collect();
    emitted.retain(|fact| fact.selected(opts.selection));
    document.analysis = analysis_from_candidates(emitted);
    Ok(document)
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
    let found = if opts.language == Language::Chinese {
        chinese::read(text, opts, evidence)
            .into_iter()
            .map(Found::from)
            .collect()
    } else {
        read_sentences(words, opts, context, evidence)?
    };
    let mut emitted = emit(found, min_confidence);
    settle(&mut emitted, opts, &BTreeMap::new());
    // The document reader keeps every claim for its timeline.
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
    let pack = match opts.language {
        Language::Spanish => &pack::SPANISH,
        _ => reader_pack(evidence.as_ref().is_some_and(|e| e.trained_speech)),
    };
    // The contextual resolver is English-only; Spanish uses the original proposals.
    if let Some(e) = evidence
        .as_mut()
        .filter(|_| opts.language == Language::Spanish)
    {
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
    resolution: Resolution,
    merging: QuoteMerging,
    /// Read with the speaker model's training speech verbs.
    trained_speech: bool,
    hypotheses: Option<ResolutionTrace>,
    characters: Vec<CharacterProfile>,
    mentions: Vec<CharacterMention>,
    events: Vec<EventCandidate>,
    propositions: Vec<Proposition>,
    proposition_links: Vec<PropositionLink>,
    knowledge: Vec<KnowledgeFact>,
    dialogue: Dialogue,
    locks: Vec<LockEvidence>,
    transfers: Vec<TransferEvidence>,
    attributes: Vec<AttributeEvidence>,
}

fn reader_pack(trained_speech: bool) -> &'static LanguagePack {
    if trained_speech {
        &pack::ENGLISH_TRAINED
    } else {
        &pack::ENGLISH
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
    let proposed = revised.then(|| {
        document
            .sentences
            .iter()
            .map(|sentence| {
                context.proceed()?;
                Ok(read(sentence, &mut turn, &mut recent, &mut spoken))
            })
            .collect::<Result<Vec<_>>>()
    });
    let mut proposed = proposed.transpose()?;
    if let (Some(evidence), Some(mentions)) = (evidence.as_deref_mut(), &mut proposed) {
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
        dialogue::resolver::resolve(words, document, opts, context, mentions, evidence)?;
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

    let recovered: Vec<_> = evidence
        .as_ref()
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
            .flat_map(|(i, sentence)| match &proposed {
                Some(mentions) => mentions[i].as_slice(),
                None => sentence.named(),
            }),
    );
    let mut propositions = events::Reader::new(&recovered);
    for (i, sentence) in document.sentences.iter().enumerate() {
        context.proceed()?;
        let original;
        let entities = if let Some(mentions) = &proposed {
            &mentions[i]
        } else {
            original = read(sentence, &mut turn, &mut recent, &mut spoken);
            &original
        };
        let entities = &*supplied.complete(sentence, entities, pack);
        if sentence.paragraph_start {
            propositions.break_paragraph();
        }
        let scope = relations::Scope {
            register,
            quotes: &sentence.quotes,
        };
        if let Some(evidence) = evidence.as_deref_mut() {
            propositions.extract(
                sentence.text,
                sentence.start,
                entities,
                &sentence.quotes,
                &mut evidence.propositions,
                &mut evidence.proposition_links,
            );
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
            continue;
        }

        if let Some(evidence) = evidence.as_deref_mut() {
            evidence
                .mentions
                .extend(
                    entities
                        .iter()
                        .chain(sentence.descriptions())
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
                                span: [
                                    sentence.start + mention.start,
                                    sentence.start + mention.end,
                                ],
                            })
                        }),
                );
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
            evidence.as_deref_mut().map(|e| &mut e.knowledge),
        ));
        claims::read(sentence, entities, &mut stated);
        found.extend(stated.into_iter().map(|relation| {
            Found {
                offset: sentence.start,
                evidence: relation
                    .source
                    .map(|source| fact_evidence(sentence, entities, source)),
                relation,
            }
        }));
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
        supplied.attribute(&mut evidence.dialogue.lines);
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
