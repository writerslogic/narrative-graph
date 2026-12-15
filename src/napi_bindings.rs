//! Node ranges use UTF-16 code units for JavaScript string slicing. Rust ranges use UTF-8 bytes.

use napi::bindgen_prelude::{AsyncTask, External};
use napi::{Env, Task};
use napi_derive::napi;

use crate::heuristic::{
    analyze, analyze_document_in, extract_aggregates, extract_candidate_triples, find_conflicts,
    Context,
};
use crate::types::{
    AggregateTriple, Analysis, CastMember, CharacterProfile, Conflict, ConflictKind,
    DialogueResponseKind, DocumentAnalysis, EventKind, FactEvidence, FactOccurrence, Factuality,
    Gender, KnowledgeKind, Language, LockState, MentionEvidence, MentionKind, Modality, Options,
    Polarity, Proposition, PropositionArgument, PropositionKind, PropositionLinkKind,
    PropositionQualifierKind, PropositionRule, Rejection, RelationshipState, ResolvedMention,
    ResolvedSpeaker, Selection, SemanticRole, TripleCandidate,
};
use crate::{
    analyze_document_with_syntax, ChapterInput, ChapterPosition, Series, SeriesAggregate,
    SyntaxInference, SyntaxToken,
};
use std::collections::BTreeMap;

#[napi]
pub fn extract_candidate_triples_napi(
    text: String,
    opts: Option<NapiOptions>,
) -> napi::Result<Vec<NapiTripleCandidate>> {
    let options = to_options(opts)?;
    let offsets = Utf16Offsets::new(&text)?;
    Ok(extract_candidate_triples(&text, &options)
        .map_err(failure)?
        .into_iter()
        .map(|c| to_napi_candidate(c, &offsets))
        .collect())
}

/// Includes all supporting spans. Facts are ordered by their first occurrence.
#[napi]
pub fn extract_aggregates_napi(
    text: String,
    opts: Option<NapiOptions>,
) -> napi::Result<Vec<NapiAggregateTriple>> {
    let options = to_options(opts)?;
    let offsets = Utf16Offsets::new(&text)?;
    Ok(extract_aggregates(&text, &options)
        .map_err(failure)?
        .into_iter()
        .map(|a| to_napi_aggregate(a, &offsets))
        .collect())
}

/// Returns both claims and their spans for denials and single-subject cardinality conflicts.
#[napi]
pub fn find_conflicts_napi(
    text: String,
    opts: Option<NapiOptions>,
) -> napi::Result<Vec<NapiConflict>> {
    let options = to_options(opts)?;
    let offsets = Utf16Offsets::new(&text)?;
    Ok(find_conflicts(&text, &options)
        .map_err(failure)?
        .into_iter()
        .map(|c| to_napi_conflict(c, &offsets))
        .collect())
}

#[napi]
pub fn analyze_napi(text: String, opts: Option<NapiOptions>) -> napi::Result<NapiAnalysis> {
    let options = to_options(opts)?;
    let analysis = analyze(&text, &options).map_err(failure)?;
    to_napi_analysis(analysis, &text)
}

/// `evidence` fills what the text leaves unresolved and never replaces what it states.
#[napi]
pub fn analyze_document_napi(
    text: String,
    opts: Option<NapiOptions>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<NapiDocumentAnalysis> {
    let options = to_options(opts)?;
    let offsets = Utf16Offsets::new(&text)?;
    let context = to_context(&text, evidence)?;
    let document = analyze_document_in(&text, &options, &context).map_err(failure)?;
    Ok(to_napi_document(document, &offsets))
}

/// What the caller knows about one text, such as a coreference model's output.
#[napi(object)]
pub struct NapiResolvedEvidence {
    /// The canonical ID of a first-person narrator.
    pub narrator: Option<String>,
    pub mentions: Option<Vec<NapiResolvedMention>>,
    pub speakers: Option<Vec<NapiResolvedSpeaker>>,
}

#[napi(object)]
pub struct NapiResolvedMention {
    /// `[start, end)` in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<f64>,
    /// A canonical ID, or any name the text or options give to exactly one character.
    pub name: String,
    /// From 0 to 1.
    pub confidence: f64,
}

#[napi(object)]
pub struct NapiResolvedSpeaker {
    /// The quoted words, as `[start, end)` in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub quote: Vec<f64>,
    /// A canonical ID, or any name the text or options give to exactly one character.
    pub speaker: String,
    /// From 0 to 1.
    pub confidence: f64,
}

fn to_context(text: &str, evidence: Option<NapiResolvedEvidence>) -> napi::Result<Context> {
    let Some(NapiResolvedEvidence {
        narrator,
        mentions,
        speakers,
    }) = evidence
    else {
        return Ok(Context::default());
    };
    let mut context = Context::default();
    if let Some(narrator) = narrator {
        context = context.with_narrator(&narrator);
    }
    let (mentions, speakers) = (mentions.unwrap_or_default(), speakers.unwrap_or_default());
    if mentions.is_empty() && speakers.is_empty() {
        return Ok(context);
    }
    // The byte offset of each UTF-16 unit that starts a character.
    let mut bytes = Vec::with_capacity(text.len() + 1);
    for (byte, c) in text.char_indices() {
        bytes.push(Some(byte));
        if c.len_utf16() == 2 {
            bytes.push(None);
        }
    }
    bytes.push(Some(text.len()));
    let span = |units: &[f64]| {
        let byte = |unit: f64| {
            (unit >= 0.0 && unit.fract() == 0.0)
                .then(|| bytes.get(unit as usize).copied().flatten())
                .flatten()
        };
        match units {
            &[start, end] => byte(start).zip(byte(end)).map(|(start, end)| [start, end]),
            _ => None,
        }
        .ok_or_else(|| {
            napi::Error::new(
                napi::Status::InvalidArg,
                format!("Invalid evidence span {units:?}"),
            )
        })
    };
    Ok(context
        .with_resolved_mentions(
            mentions
                .into_iter()
                .map(|m| {
                    Ok(ResolvedMention {
                        span: span(&m.span)?,
                        name: m.name,
                        confidence: confidence_from_js(m.confidence, "Evidence confidence")?,
                    })
                })
                .collect::<napi::Result<_>>()?,
        )
        .with_resolved_speakers(
            speakers
                .into_iter()
                .map(|s| {
                    Ok(ResolvedSpeaker {
                        quote: span(&s.quote)?,
                        speaker: s.speaker,
                        confidence: confidence_from_js(s.confidence, "Evidence confidence")?,
                    })
                })
                .collect::<napi::Result<_>>()?,
        ))
}

/// A source token with a UTF-16 range and an index into the same token array.
#[napi(object)]
pub struct NapiSyntaxToken {
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<f64>,
    pub head: f64,
    #[napi(ts_type = "import('./bindings/SyntaxKind.js').SyntaxKind")]
    pub kind: String,
    #[napi(ts_type = "import('./bindings/Dependency.js').Dependency")]
    pub dependency: String,
}

#[napi]
pub fn analyze_document_with_syntax_napi(
    text: String,
    syntax: Vec<NapiSyntaxToken>,
    opts: Option<NapiOptions>,
) -> napi::Result<NapiDocumentAnalysis> {
    let options = to_options(opts)?;
    let offsets = Utf16Offsets::new(&text)?;
    let tokens = syntax_from_utf16(&text, syntax)?;
    let document = analyze_document_with_syntax(&text, &options, &tokens, SyntaxInference::Joint)
        .map_err(failure)?;
    Ok(to_napi_document(document, &offsets))
}

fn syntax_from_utf16(text: &str, syntax: Vec<NapiSyntaxToken>) -> napi::Result<Vec<SyntaxToken>> {
    let mut offsets = text
        .char_indices()
        .map(|(byte, ch)| (byte, ch.len_utf16()))
        .chain(std::iter::once((text.len(), 0)))
        .scan(0, |units, (byte, width)| {
            let at = *units;
            *units += width;
            Some((at, byte))
        })
        .peekable();
    let index = |value: f64| {
        (value >= 0.0 && value <= f64::from(u32::MAX) && value.fract() == 0.0)
            .then_some(value as usize)
    };
    let mut byte_at = |units| {
        let units = index(units)?;
        while offsets.peek().is_some_and(|&(at, _)| at < units) {
            offsets.next();
        }
        offsets
            .peek()
            .filter(|&&(at, _)| at == units)
            .map(|&(_, byte)| byte)
    };
    syntax
        .into_iter()
        .enumerate()
        .map(|(i, token)| {
            let invalid = || {
                napi::Error::new(
                    napi::Status::InvalidArg,
                    format!("Invalid syntax token at index {i}"),
                )
            };
            let [start, end] = token.span.as_slice() else {
                return Err(invalid());
            };
            Ok(SyntaxToken {
                span: [
                    byte_at(*start).ok_or_else(invalid)?,
                    byte_at(*end).ok_or_else(invalid)?,
                ],
                head: index(token.head).ok_or_else(invalid)?,
                kind: serde_json::from_value(serde_json::Value::String(token.kind))
                    .map_err(|_| invalid())?,
                dependency: serde_json::from_value(serde_json::Value::String(token.dependency))
                    .map_err(|_| invalid())?,
            })
        })
        .collect()
}

/// Runs on the libuv worker pool. Options are validated before queuing.
#[napi(ts_return_type = "Promise<NapiAnalysis>")]
pub fn analyze_async_napi(
    text: String,
    opts: Option<NapiOptions>,
) -> napi::Result<AsyncTask<AnalyzeTask>> {
    let options = to_options(opts)?;
    Ok(AsyncTask::new(AnalyzeTask { text, options }))
}

pub struct AnalyzeTask {
    text: String,
    options: Options,
}

impl Task for AnalyzeTask {
    type Output = NapiAnalysis;
    type JsValue = NapiAnalysis;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        let analysis = analyze(&self.text, &self.options).map_err(failure)?;
        to_napi_analysis(analysis, &self.text)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output)
    }
}

fn failure(e: impl std::fmt::Display) -> napi::Error {
    napi::Error::new(napi::Status::GenericFailure, e.to_string())
}

enum Utf16Offsets {
    Identity,
    /// Only character-boundary offsets have usable entries.
    Table(Vec<u32>),
    Sparse(BTreeMap<usize, u32>),
}

impl Utf16Offsets {
    fn new(text: &str) -> napi::Result<Self> {
        if u32::try_from(text.len()).is_err() {
            return Err(napi::Error::new(
                napi::Status::InvalidArg,
                "text exceeds 4 GiB",
            ));
        }
        if text.is_ascii() {
            return Ok(Self::Identity);
        }
        let mut table = vec![0u32; text.len() + 1];
        let mut units = 0u32;
        for (byte, c) in text.char_indices() {
            table[byte] = units;
            units += c.len_utf16() as u32;
        }
        table[text.len()] = units;
        Ok(Self::Table(table))
    }

    fn span(&self, span: [usize; 2]) -> Vec<u32> {
        span.iter()
            .map(|&offset| match self {
                Self::Identity => offset as u32,
                Self::Table(table) => table[offset],
                Self::Sparse(table) => table[&offset],
            })
            .collect()
    }

    fn for_document(self, document: &DocumentAnalysis) -> Self {
        let Self::Table(table) = self else {
            return self;
        };
        // Keep this match exhaustive. Missing an offset would panic during sparse lookup.
        let DocumentAnalysis {
            analysis: _,
            characters: _,
            mentions,
            timeline,
            events,
            knowledge,
            dialogue,
            locks,
            transfers,
            attributes,
            propositions,
            proposition_links,
        } = document;
        let offsets = timeline
            .iter()
            .flat_map(|f| {
                let evidence = f
                    .evidence
                    .iter()
                    .flat_map(|e| [e.sentence, e.cue, e.subject.span, e.object.span]);
                evidence.chain([f.candidate.span]).flatten()
            })
            .chain(
                events
                    .iter()
                    .flat_map(|e| e.span.into_iter().chain(e.trigger)),
            )
            .chain(mentions.iter().flat_map(|m| m.span))
            .chain(dialogue.lines.iter().flat_map(|line| {
                line.spoken_spans
                    .iter()
                    .copied()
                    .chain([line.span])
                    .chain(line.tag_span)
                    .flatten()
            }))
            .chain(dialogue.responses.iter().flat_map(|response| {
                [response.utterance, response.antecedent, response.cue]
                    .into_iter()
                    .chain(response.replacement)
                    .chain(response.argument.as_ref().map(|a| a.span))
                    .flatten()
            }))
            .chain(
                knowledge
                    .iter()
                    .flat_map(|k| k.span.into_iter().chain(k.content)),
            )
            .chain(
                locks
                    .iter()
                    .flat_map(|l| [l.object_span, l.span, l.trigger].into_iter().flatten()),
            )
            .chain(
                transfers
                    .iter()
                    .flat_map(|t| [t.object_span, t.span, t.trigger].into_iter().flatten()),
            )
            .chain(
                attributes
                    .iter()
                    .flat_map(|a| [a.value_span, a.span].into_iter().flatten()),
            )
            .chain(propositions.iter().flat_map(|p| {
                [p.span, p.predicate]
                    .into_iter()
                    .chain(p.utterance)
                    .chain(p.arguments.iter().map(|a| a.span))
                    .chain(p.qualifiers.iter().map(|q| q.cue))
                    .flatten()
            }))
            .chain(
                proposition_links
                    .iter()
                    .flat_map(|l| [l.from, l.to, l.cue].into_iter().flatten()),
            );
        Self::Sparse(offsets.map(|byte| (byte, table[byte])).collect())
    }
}

/// Check the original float before rounding to f32 can bring an invalid value into range.
fn confidence_from_js(value: f64, name: &str) -> napi::Result<f32> {
    if !(0.0..=1.0).contains(&value) {
        return Err(napi::Error::new(
            napi::Status::InvalidArg,
            format!("{name} must be between 0.0 and 1.0, got {value}"),
        ));
    }
    Ok(value as f32)
}

fn to_options(opts: Option<NapiOptions>) -> napi::Result<Options> {
    let Some(napi_opts) = opts else {
        return Ok(Options::default());
    };
    Ok(Options {
        aliases: napi_opts.aliases.unwrap_or_default().into_iter().collect(),
        min_confidence: napi_opts
            .min_confidence
            .map(|value| confidence_from_js(value, "Confidence threshold"))
            .transpose()?,
        rejections: napi_opts
            .rejections
            .unwrap_or_default()
            .into_iter()
            .map(|r| Rejection {
                subject: r.subject,
                relation: r.relation,
                object: r.object,
            })
            .collect(),
        ontology: napi_opts.ontology.unwrap_or_default().into_iter().collect(),
        cast: napi_opts
            .cast
            .unwrap_or_default()
            .into_iter()
            .map(|member| CastMember {
                id: member.id,
                aliases: member.aliases.unwrap_or_default(),
            })
            .collect(),
        separate: napi_opts
            .separate
            .unwrap_or_default()
            .into_iter()
            .map(|pair| {
                <[String; 2]>::try_from(pair).map_err(|pair| {
                    napi::Error::new(
                        napi::Status::InvalidArg,
                        format!("Each separate entry names two characters, got {pair:?}"),
                    )
                })
            })
            .collect::<napi::Result<_>>()?,
        language: match napi_opts.language.as_deref() {
            None | Some("english") => Language::English,
            Some("chinese") => Language::Chinese,
            Some(other) => {
                return Err(napi::Error::new(
                    napi::Status::InvalidArg,
                    format!("Unknown language {other:?}; expected \"english\" or \"chinese\""),
                ))
            }
        },
        selection: match napi_opts.selection.as_deref() {
            None | Some("standard") => Selection::Standard,
            Some("high_precision") => Selection::HighPrecision,
            Some("discovery") => Selection::Discovery,
            Some(other) => {
                return Err(napi::Error::new(
                    napi::Status::InvalidArg,
                    format!(
                        "Unknown selection {other:?}; expected \"high_precision\", \"standard\" or \"discovery\""
                    ),
                ))
            }
        },
    })
}

fn to_napi_analysis(analysis: Analysis, text: &str) -> napi::Result<NapiAnalysis> {
    let offsets = Utf16Offsets::new(text)?;
    Ok(convert_analysis(analysis, &offsets))
}

fn convert_analysis(analysis: Analysis, offsets: &Utf16Offsets) -> NapiAnalysis {
    NapiAnalysis {
        candidates: analysis
            .candidates
            .into_iter()
            .map(|c| to_napi_candidate(c, offsets))
            .collect(),
        aggregates: analysis
            .aggregates
            .into_iter()
            .map(|a| to_napi_aggregate(a, offsets))
            .collect(),
        conflicts: analysis
            .conflicts
            .into_iter()
            .map(|c| to_napi_conflict(c, offsets))
            .collect(),
    }
}

fn polarity(polarity: Polarity) -> String {
    match polarity {
        Polarity::Asserted => "asserted",
        Polarity::Denied => "denied",
    }
    .to_string()
}

fn to_napi_candidate(c: TripleCandidate, offsets: &Utf16Offsets) -> NapiTripleCandidate {
    NapiTripleCandidate {
        span: offsets.span(c.span),
        subject: c.subject,
        relation: c.relation,
        object: c.object,
        confidence: c.confidence as f64,
        rule: c.rule,
    }
}

fn to_napi_aggregate(a: AggregateTriple, offsets: &Utf16Offsets) -> NapiAggregateTriple {
    NapiAggregateTriple {
        spans: a.spans.into_iter().map(|s| offsets.span(s)).collect(),
        subject: a.subject,
        relation: a.relation,
        object: a.object,
        polarity: polarity(a.polarity),
        confidence: a.confidence as f64,
        rules: a.rules,
        reported: a.reported,
    }
}

fn to_napi_conflict(c: Conflict, offsets: &Utf16Offsets) -> NapiConflict {
    NapiConflict {
        kind: match c.kind {
            ConflictKind::Denial => "denial".to_string(),
            ConflictKind::Cardinality => "cardinality".to_string(),
        },
        left: to_napi_aggregate(c.left, offsets),
        right: to_napi_aggregate(c.right, offsets),
    }
}

#[napi(object)]
pub struct NapiAnalysis {
    pub candidates: Vec<NapiTripleCandidate>,
    pub aggregates: Vec<NapiAggregateTriple>,
    pub conflicts: Vec<NapiConflict>,
}

#[napi(object)]
pub struct NapiAggregateTriple {
    pub subject: String,
    pub relation: String,
    pub object: String,
    /// "asserted" or "denied".
    pub polarity: String,
    pub confidence: f64,
    /// `[start, end)` in UTF-16 code units.
    pub spans: Vec<Vec<u32>>,
    pub rules: Vec<String>,
    /// Only characters state the fact, never the narration.
    pub reported: bool,
}

#[napi(object)]
pub struct NapiConflict {
    /// "denial" or "cardinality".
    pub kind: String,
    pub left: NapiAggregateTriple,
    pub right: NapiAggregateTriple,
}

#[napi(object)]
pub struct NapiTripleCandidate {
    pub subject: String,
    pub relation: String,
    pub object: String,
    pub confidence: f64,
    /// `[start, end)` in UTF-16 code units.
    pub span: Vec<u32>,
    pub rule: String,
}

#[napi(object)]
pub struct NapiOptions {
    pub aliases: Option<std::collections::HashMap<String, String>>,
    pub min_confidence: Option<f64>,
    pub rejections: Option<Vec<NapiRejection>>,
    pub ontology: Option<std::collections::HashMap<String, String>>,
    /// `"english"` (the default) or `"chinese"`.
    pub language: Option<String>,
    /// The known characters; dialogue is attributed within them.
    pub cast: Option<Vec<NapiCastMember>>,
    /// Pairs of names, by id or alias, that are different people.
    pub separate: Option<Vec<Vec<String>>>,
    /// Which statements reach candidates, aggregates and conflicts. Defaults to `"standard"`.
    #[napi(ts_type = "import('./bindings/Selection.js').Selection")]
    pub selection: Option<String>,
}

#[napi(object)]
pub struct NapiCastMember {
    pub id: String,
    pub aliases: Option<Vec<String>>,
}

#[napi(object)]
pub struct NapiRejection {
    pub subject: String,
    pub relation: String,
    pub object: String,
}

#[napi(object)]
pub struct NapiDocumentAnalysis {
    pub analysis: NapiAnalysis,
    pub characters: Vec<NapiCharacterProfile>,
    pub mentions: Vec<NapiCharacterMention>,
    pub timeline: Vec<NapiFactOccurrence>,
    pub events: Vec<NapiEventCandidate>,
    pub knowledge: Vec<NapiKnowledgeFact>,
    pub dialogue: NapiDialogue,
    pub locks: Vec<NapiLockEvidence>,
    pub transfers: Vec<NapiTransferEvidence>,
    pub attributes: Vec<NapiAttributeEvidence>,
    pub propositions: Vec<NapiProposition>,
    pub proposition_links: Vec<NapiPropositionLink>,
}

#[napi(object)]
pub struct NapiProposition {
    #[napi(ts_type = "import('./bindings/PropositionKind.js').PropositionKind")]
    pub kind: String,
    #[napi(ts_type = "import('./bindings/PropositionRule.js').PropositionRule")]
    pub rule: String,
    /// Source clause in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<u32>,
    /// Predicate anchor in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub predicate: Vec<u32>,
    pub arguments: Vec<NapiPropositionArgument>,
    pub qualifiers: Vec<NapiPropositionQualifier>,
    #[napi(ts_type = "import('./bindings/Polarity.js').Polarity")]
    pub polarity: String,
    #[napi(ts_type = "import('./bindings/Factuality.js').Factuality")]
    pub factuality: String,
    #[napi(ts_type = "import('./bindings/Modality.js').Modality")]
    pub modality: String,
    pub speaker: Option<String>,
    pub listener: Option<String>,
    /// Associated utterance in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub utterance: Option<Vec<u32>>,
}

#[napi(object)]
pub struct NapiPropositionQualifier {
    #[napi(ts_type = "import('./bindings/PropositionQualifierKind.js').PropositionQualifierKind")]
    pub kind: String,
    /// Qualifying expression in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub cue: Vec<u32>,
}

#[napi(object)]
pub struct NapiPropositionArgument {
    #[napi(ts_type = "import('./bindings/SemanticRole.js').SemanticRole")]
    pub role: String,
    /// Argument phrase in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<u32>,
    pub entity: Option<String>,
}

#[napi(object)]
pub struct NapiPropositionLink {
    #[napi(ts_type = "import('./bindings/PropositionLinkKind.js').PropositionLinkKind")]
    pub kind: String,
    /// Source predicate anchor in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub from: Vec<u32>,
    /// Target predicate anchor in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub to: Vec<u32>,
    /// Link cue in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub cue: Vec<u32>,
}

#[napi(object)]
pub struct NapiLockEvidence {
    /// `"locked"` or `"unlocked"`.
    pub state: String,
    pub actor: Option<String>,
    pub object: String,
    /// The object phrase in UTF-16 code units.
    pub object_span: Vec<u32>,
    pub span: Vec<u32>,
    pub trigger: Vec<u32>,
}

#[napi(object)]
pub struct NapiTransferEvidence {
    pub giver: String,
    pub receiver: String,
    pub object: String,
    /// The object phrase in UTF-16 code units.
    pub object_span: Vec<u32>,
    pub span: Vec<u32>,
    pub trigger: Vec<u32>,
}

#[napi(object)]
pub struct NapiAttributeEvidence {
    pub subject: String,
    pub attribute: String,
    pub value: String,
    /// The value in UTF-16 code units.
    pub value_span: Vec<u32>,
    pub span: Vec<u32>,
}

#[napi(object)]
pub struct NapiDialogue {
    pub lines: Vec<NapiDialogueLine>,
    pub responses: Vec<NapiDialogueResponse>,
    /// Lines with an unknown speaker or listener.
    pub unattributed: u32,
}

#[napi(object)]
pub struct NapiDialogueResponse {
    #[napi(ts_type = "import('./bindings/DialogueResponseKind.js').DialogueResponseKind")]
    pub kind: String,
    #[napi(ts_type = "[number, number]")]
    pub utterance: Vec<u32>,
    #[napi(ts_type = "[number, number]")]
    pub antecedent: Vec<u32>,
    #[napi(ts_type = "[number, number]")]
    pub cue: Vec<u32>,
    pub argument: Option<NapiPropositionArgument>,
    #[napi(ts_type = "[number, number]")]
    pub replacement: Option<Vec<u32>>,
}

#[napi(object)]
pub struct NapiDialogueLine {
    pub speaker: Option<String>,
    pub listener: Option<String>,
    /// The utterance's bounding span in UTF-16 code units.
    pub span: Vec<u32>,
    /// Quoted spans in UTF-16 code units.
    pub spoken_spans: Vec<Vec<u32>>,
    /// The speech tag naming the speaker, in UTF-16 code units.
    pub tag_span: Option<Vec<u32>>,
    /// The speaker came from the caller's evidence, not from the text.
    pub supplied: bool,
}

#[napi(object)]
pub struct NapiKnowledgeFact {
    pub kind: String,
    pub actor: String,
    pub recipient: Option<String>,
    pub topic: Option<String>,
    /// Full statement in UTF-16 code units.
    pub span: Vec<u32>,
    /// Topic or proposition in UTF-16 code units.
    pub content: Vec<u32>,
}

#[napi(object)]
pub struct NapiCharacterMention {
    pub id: String,
    pub kind: String,
    /// `[start, end)` in UTF-16 code units.
    pub span: Vec<u32>,
}

#[napi(object)]
pub struct NapiCharacterProfile {
    pub id: String,
    pub aliases: Vec<String>,
    pub gender: Option<String>,
    pub family: Vec<NapiFamilyLink>,
}

#[napi(object)]
pub struct NapiFamilyLink {
    pub role: String,
    pub relative: String,
}

#[napi(object)]
pub struct NapiFactOccurrence {
    pub candidate: NapiTripleCandidate,
    pub polarity: String,
    pub state: Option<String>,
    pub ends_state: bool,
    pub calibrated_confidence: Option<f64>,
    #[napi(ts_type = "import('./bindings/Factuality.js').Factuality")]
    pub factuality: String,
    #[napi(ts_type = "import('./bindings/Modality.js').Modality")]
    pub modality: String,
    /// The character who makes the claim, when it is not the narration's.
    pub speaker: Option<String>,
    pub evidence: Option<NapiFactEvidence>,
}

/// The source text behind one relation, in UTF-16 code units.
#[napi(object)]
pub struct NapiFactEvidence {
    #[napi(ts_type = "[number, number]")]
    pub sentence: Vec<u32>,
    /// The words that state the relation.
    #[napi(ts_type = "[number, number]")]
    pub cue: Vec<u32>,
    pub subject: NapiMentionEvidence,
    pub object: NapiMentionEvidence,
}

#[napi(object)]
pub struct NapiMentionEvidence {
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<u32>,
    #[napi(ts_type = "import('./bindings/MentionKind.js').MentionKind")]
    pub kind: String,
    /// The caller's confidence when its evidence identified this mention.
    pub supplied: Option<f64>,
}

#[napi(object)]
pub struct NapiEventCandidate {
    pub kind: String,
    pub actor: String,
    pub target: Option<String>,
    pub location: Option<String>,
    /// `[start, end)` in UTF-16 code units.
    pub span: Vec<u32>,
    /// Trigger words in UTF-16 code units.
    pub trigger: Vec<u32>,
}

fn to_napi_profile(person: CharacterProfile) -> NapiCharacterProfile {
    NapiCharacterProfile {
        id: person.id,
        aliases: person.aliases,
        gender: person.gender.map(|g| {
            match g {
                Gender::Feminine => "feminine",
                Gender::Masculine => "masculine",
            }
            .to_string()
        }),
        family: person
            .family
            .into_iter()
            .map(|link| NapiFamilyLink {
                role: link.role,
                relative: link.relative,
            })
            .collect(),
    }
}

fn to_napi_document(document: DocumentAnalysis, offsets: &Utf16Offsets) -> NapiDocumentAnalysis {
    let DocumentAnalysis {
        analysis,
        characters,
        mentions,
        timeline,
        events,
        knowledge,
        dialogue,
        locks,
        transfers,
        attributes,
        propositions,
        proposition_links,
    } = document;
    NapiDocumentAnalysis {
        analysis: convert_analysis(analysis, offsets),
        characters: characters.into_iter().map(to_napi_profile).collect(),
        mentions: mentions
            .into_iter()
            .map(|m| NapiCharacterMention {
                id: m.id,
                kind: mention_kind(m.kind),
                span: offsets.span(m.span),
            })
            .collect(),
        timeline: timeline
            .into_iter()
            .map(|f| to_napi_fact(f, offsets))
            .collect(),
        events: events
            .into_iter()
            .map(|e| NapiEventCandidate {
                kind: match e.kind {
                    EventKind::Duel => "duel",
                    EventKind::Proposal => "proposal",
                    EventKind::Journey => "journey",
                    EventKind::Death => "death",
                }
                .to_string(),
                actor: e.actor,
                target: e.target,
                location: e.location,
                span: offsets.span(e.span),
                trigger: offsets.span(e.trigger),
            })
            .collect(),
        knowledge: knowledge
            .into_iter()
            .map(|k| NapiKnowledgeFact {
                kind: match k.kind {
                    KnowledgeKind::Learned => "learned",
                    KnowledgeKind::Known => "known",
                    KnowledgeKind::Told => "told",
                }
                .to_string(),
                actor: k.actor,
                recipient: k.recipient,
                topic: k.topic,
                span: offsets.span(k.span),
                content: offsets.span(k.content),
            })
            .collect(),
        dialogue: NapiDialogue {
            responses: dialogue
                .responses
                .into_iter()
                .map(|r| NapiDialogueResponse {
                    kind: match r.kind {
                        DialogueResponseKind::Answer => "answer",
                        DialogueResponseKind::Rejection => "rejection",
                        DialogueResponseKind::Correction => "correction",
                    }
                    .into(),
                    utterance: offsets.span(r.utterance),
                    antecedent: offsets.span(r.antecedent),
                    cue: offsets.span(r.cue),
                    argument: r.argument.map(|a| to_napi_argument(a, offsets)),
                    replacement: r.replacement.map(|span| offsets.span(span)),
                })
                .collect(),
            unattributed: dialogue.unattributed as u32,
            lines: dialogue
                .lines
                .into_iter()
                .map(|line| NapiDialogueLine {
                    span: offsets.span(line.span),
                    spoken_spans: line
                        .spoken_spans
                        .into_iter()
                        .map(|span| offsets.span(span))
                        .collect(),
                    speaker: line.speaker,
                    listener: line.listener,
                    tag_span: line.tag_span.map(|span| offsets.span(span)),
                    supplied: line.supplied,
                })
                .collect(),
        },
        locks: locks
            .into_iter()
            .map(|l| NapiLockEvidence {
                state: match l.state {
                    LockState::Locked => "locked",
                    LockState::Unlocked => "unlocked",
                }
                .to_string(),
                actor: l.actor,
                object: l.object,
                object_span: offsets.span(l.object_span),
                span: offsets.span(l.span),
                trigger: offsets.span(l.trigger),
            })
            .collect(),
        transfers: transfers
            .into_iter()
            .map(|t| NapiTransferEvidence {
                giver: t.giver,
                receiver: t.receiver,
                object: t.object,
                object_span: offsets.span(t.object_span),
                span: offsets.span(t.span),
                trigger: offsets.span(t.trigger),
            })
            .collect(),
        attributes: attributes
            .into_iter()
            .map(|a| NapiAttributeEvidence {
                subject: a.subject,
                attribute: a.attribute,
                value: a.value,
                value_span: offsets.span(a.value_span),
                span: offsets.span(a.span),
            })
            .collect(),
        propositions: propositions
            .into_iter()
            .map(|p| to_napi_proposition(p, offsets))
            .collect(),
        proposition_links: proposition_links
            .into_iter()
            .map(|l| NapiPropositionLink {
                kind: match l.kind {
                    PropositionLinkKind::Cause => "cause",
                    PropositionLinkKind::Condition => "condition",
                    PropositionLinkKind::Prerequisite => "prerequisite",
                    PropositionLinkKind::Before => "before",
                    PropositionLinkKind::Overlap => "overlap",
                    PropositionLinkKind::Content => "content",
                    PropositionLinkKind::Purpose => "purpose",
                }
                .into(),
                from: offsets.span(l.from),
                to: offsets.span(l.to),
                cue: offsets.span(l.cue),
            })
            .collect(),
    }
}

fn to_napi_argument(
    PropositionArgument { role, span, entity }: PropositionArgument,
    offsets: &Utf16Offsets,
) -> NapiPropositionArgument {
    NapiPropositionArgument {
        role: match role {
            SemanticRole::Agent => "agent",
            SemanticRole::Patient => "patient",
            SemanticRole::Theme => "theme",
            SemanticRole::Experiencer => "experiencer",
            SemanticRole::Speaker => "speaker",
            SemanticRole::Recipient => "recipient",
            SemanticRole::Instrument => "instrument",
            SemanticRole::Source => "source",
            SemanticRole::Destination => "destination",
            SemanticRole::Location => "location",
            SemanticRole::Time => "time",
            SemanticRole::Content => "content",
            SemanticRole::State => "state",
            SemanticRole::Subject => "subject",
        }
        .into(),
        span: offsets.span(span),
        entity,
    }
}

fn to_napi_proposition(proposition: Proposition, offsets: &Utf16Offsets) -> NapiProposition {
    let Proposition {
        kind,
        rule,
        span,
        predicate,
        arguments,
        qualifiers,
        polarity: predicate_polarity,
        factuality,
        modality,
        speaker,
        listener,
        utterance,
    } = proposition;
    NapiProposition {
        kind: match kind {
            PropositionKind::Action => "action",
            PropositionKind::State => "state",
            PropositionKind::StateChange => "state_change",
            PropositionKind::Communication => "communication",
            PropositionKind::Knowledge => "knowledge",
            PropositionKind::Belief => "belief",
            PropositionKind::Intention => "intention",
            PropositionKind::Goal => "goal",
            PropositionKind::Commitment => "commitment",
            PropositionKind::Resolution => "resolution",
        }
        .into(),
        rule: match rule {
            PropositionRule::Finite => "finite",
            PropositionRule::Auxiliary => "auxiliary",
            PropositionRule::Copular => "copular",
            PropositionRule::Coordinated => "coordinated",
            PropositionRule::Complement => "complement",
            PropositionRule::Inverted => "inverted",
            PropositionRule::Imperative => "imperative",
            PropositionRule::SpeechTag => "speech_tag",
        }
        .into(),
        span: offsets.span(span),
        predicate: offsets.span(predicate),
        arguments: arguments
            .into_iter()
            .map(|a| to_napi_argument(a, offsets))
            .collect(),
        qualifiers: qualifiers
            .into_iter()
            .map(|q| NapiPropositionQualifier {
                kind: match q.kind {
                    PropositionQualifierKind::Habitual => "habitual",
                    PropositionQualifierKind::PastPerfect => "past_perfect",
                    PropositionQualifierKind::Retrospective => "retrospective",
                    PropositionQualifierKind::Prospective => "prospective",
                    PropositionQualifierKind::UnresolvedPerspective => "unresolved_perspective",
                }
                .into(),
                cue: offsets.span(q.cue),
            })
            .collect(),
        polarity: polarity(predicate_polarity),
        factuality: factuality_name(factuality),
        modality: modality_name(modality),
        speaker,
        listener,
        utterance: utterance.map(|span| offsets.span(span)),
    }
}

fn factuality_name(factuality: Factuality) -> String {
    match factuality {
        Factuality::Asserted => "asserted",
        Factuality::Reported => "reported",
        Factuality::Embedded => "embedded",
        Factuality::Hypothetical => "hypothetical",
        Factuality::Question => "question",
        Factuality::Directive => "directive",
    }
    .to_string()
}

fn modality_name(modality: Modality) -> String {
    match modality {
        Modality::Actual => "actual",
        Modality::Possible => "possible",
        Modality::Necessary => "necessary",
        Modality::Future => "future",
        Modality::Conditional => "conditional",
        Modality::Intended => "intended",
    }
    .to_string()
}

fn mention_kind(kind: MentionKind) -> String {
    match kind {
        MentionKind::Name => "name",
        MentionKind::Pronoun => "pronoun",
        MentionKind::Description => "description",
    }
    .to_string()
}

fn to_napi_evidence(evidence: FactEvidence, offsets: &Utf16Offsets) -> NapiFactEvidence {
    let mention = |m: MentionEvidence| NapiMentionEvidence {
        span: offsets.span(m.span),
        kind: mention_kind(m.kind),
        supplied: m.supplied.map(f64::from),
    };
    NapiFactEvidence {
        sentence: offsets.span(evidence.sentence),
        cue: offsets.span(evidence.cue),
        subject: mention(evidence.subject),
        object: mention(evidence.object),
    }
}

fn to_napi_fact(f: FactOccurrence, offsets: &Utf16Offsets) -> NapiFactOccurrence {
    NapiFactOccurrence {
        candidate: to_napi_candidate(f.candidate, offsets),
        polarity: polarity(f.polarity),
        state: f.state.map(|state| {
            match state {
                RelationshipState::Engaged => "engaged",
                RelationshipState::Married => "married",
                RelationshipState::Widowed => "widowed",
                RelationshipState::Divorced => "divorced",
                RelationshipState::Friends => "friends",
                RelationshipState::Enemies => "enemies",
                RelationshipState::Allies => "allies",
            }
            .to_string()
        }),
        ends_state: f.ends_state,
        calibrated_confidence: f.calibrated_confidence.map(f64::from),
        factuality: factuality_name(f.factuality),
        modality: modality_name(f.modality),
        speaker: f.speaker,
        evidence: f.evidence.map(|e| to_napi_evidence(e, offsets)),
    }
}

pub struct SeriesBinding {
    series: Series,
    offsets: BTreeMap<ChapterPosition, Utf16Offsets>,
}

#[napi(ts_return_type = "unknown")]
pub fn create_series(opts: Option<NapiOptions>) -> napi::Result<External<SeriesBinding>> {
    Ok(External::new(SeriesBinding {
        series: Series::new(to_options(opts)?),
        offsets: BTreeMap::new(),
    }))
}

#[napi]
pub fn update_series_chapter(
    #[napi(ts_arg_type = "unknown")] binding: &mut External<SeriesBinding>,
    book: f64,
    chapter: f64,
    revision: f64,
    text: String,
) -> napi::Result<bool> {
    let position = chapter_position(book, chapter)?;
    let revision = bounded_integer(revision, (1u64 << 53) - 1, "revision")?;
    if binding.series.chapter_revision(position) == Some(revision) {
        return Ok(false);
    }
    let offsets = Utf16Offsets::new(&text)?;
    let updated = binding
        .series
        .update_chapter(position, revision, &text)
        .map_err(failure)?;
    if updated {
        let document = binding
            .series
            .chapter(position)
            .expect("updated chapter is indexed");
        let offsets = offsets.for_document(document);
        binding.offsets.insert(position, offsets);
    }
    Ok(updated)
}

#[napi]
pub fn remove_series_chapter(
    #[napi(ts_arg_type = "unknown")] binding: &mut External<SeriesBinding>,
    book: f64,
    chapter: f64,
) -> napi::Result<bool> {
    let position = chapter_position(book, chapter)?;
    binding.offsets.remove(&position);
    Ok(binding.series.remove_chapter(position))
}

#[napi]
pub fn series_chapter(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
    book: f64,
    chapter: f64,
) -> napi::Result<Option<NapiDocumentAnalysis>> {
    let position = chapter_position(book, chapter)?;
    Ok(binding
        .series
        .chapter(position)
        .map(|document| to_napi_document(document.clone(), &binding.offsets[&position])))
}

#[napi]
pub fn series_aggregates(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
) -> Vec<NapiSeriesAggregate> {
    binding
        .series
        .aggregates()
        .into_iter()
        .map(|a| to_napi_series_aggregate(a, &binding.offsets))
        .collect()
}

fn to_napi_series_aggregate(
    aggregate: SeriesAggregate,
    offsets: &BTreeMap<ChapterPosition, Utf16Offsets>,
) -> NapiSeriesAggregate {
    NapiSeriesAggregate {
        subject: aggregate.subject,
        relation: aggregate.relation,
        object: aggregate.object,
        polarity: polarity(aggregate.polarity),
        confidence: f64::from(aggregate.confidence),
        rules: aggregate.rules,
        reported: aggregate.reported,
        spans: aggregate
            .spans
            .into_iter()
            .map(|s| NapiChapterSpan {
                book: s.position.book,
                chapter: s.position.chapter,
                span: offsets[&s.position].span(s.span),
            })
            .collect(),
    }
}

/// Reads each chapter whose text or evidence changed, on at most `workers` threads, and returns
/// how the graph changed. An error leaves the series unchanged.
#[napi]
pub fn refresh_series_chapters(
    #[napi(ts_arg_type = "unknown")] binding: &mut External<SeriesBinding>,
    chapters: Vec<NapiChapterInput>,
    workers: Option<f64>,
) -> napi::Result<NapiSeriesDelta> {
    let workers = bounded_integer(workers.unwrap_or(1.0), MAX_WORKERS, "workers")? as usize;
    let mut inputs = Vec::with_capacity(chapters.len());
    let mut tables = BTreeMap::new();
    for chapter in chapters {
        let position = chapter_position(chapter.book, chapter.chapter)?;
        let context = to_context(&chapter.text, chapter.evidence)?;
        tables.insert(position, Utf16Offsets::new(&chapter.text)?);
        inputs.push((position, chapter.text, context));
    }
    let inputs: Vec<_> = inputs
        .iter()
        .map(|(position, text, context)| ChapterInput {
            position: *position,
            text,
            context,
        })
        .collect();
    let binding = &mut **binding;
    let delta = binding
        .series
        .refresh_all(&inputs, workers)
        .map_err(failure)?;
    // A removed fact was stated only by the replaced texts, so their offsets still apply to it.
    let removed = delta
        .removed
        .into_iter()
        .map(|a| to_napi_series_aggregate(a, &binding.offsets))
        .collect();
    for &position in &delta.read {
        if let (Some(table), Some(document)) =
            (tables.remove(&position), binding.series.chapter(position))
        {
            binding
                .offsets
                .insert(position, table.for_document(document));
        }
    }
    let converted = |facts: Vec<SeriesAggregate>| {
        facts
            .into_iter()
            .map(|a| to_napi_series_aggregate(a, &binding.offsets))
            .collect()
    };
    Ok(NapiSeriesDelta {
        read: delta
            .read
            .iter()
            .map(|p| NapiChapterPosition {
                book: p.book,
                chapter: p.chapter,
            })
            .collect(),
        added: converted(delta.added),
        changed: converted(delta.changed),
        removed,
    })
}

const MAX_WORKERS: u64 = 256;

#[napi(object)]
pub struct NapiChapterInput {
    pub book: f64,
    pub chapter: f64,
    pub text: String,
    pub evidence: Option<NapiResolvedEvidence>,
}

#[napi(object)]
pub struct NapiChapterPosition {
    pub book: u32,
    pub chapter: u32,
}

#[napi(object)]
pub struct NapiSeriesDelta {
    /// Chapters that were read. Chapters with unchanged input are skipped.
    pub read: Vec<NapiChapterPosition>,
    pub added: Vec<NapiSeriesAggregate>,
    /// Facts whose evidence, confidence or source positions differ, as they now stand.
    pub changed: Vec<NapiSeriesAggregate>,
    /// Facts that no chapter supports any longer, as they last stood.
    pub removed: Vec<NapiSeriesAggregate>,
}

#[napi]
pub fn series_relationship_history(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
    person: String,
    other: String,
) -> Vec<NapiChapterFactOccurrence> {
    binding
        .series
        .relationship_history(&person, &other)
        .map(|(position, fact)| NapiChapterFactOccurrence {
            book: position.book,
            chapter: position.chapter,
            fact: to_napi_fact(fact.clone(), &binding.offsets[&position]),
        })
        .collect()
}

#[napi]
pub fn series_characters(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
) -> Vec<NapiCharacterProfile> {
    binding
        .series
        .characters()
        .into_iter()
        .map(to_napi_profile)
        .collect()
}

fn chapter_position(book: f64, chapter: f64) -> napi::Result<ChapterPosition> {
    Ok(ChapterPosition {
        book: bounded_integer(book, u32::MAX.into(), "book")? as u32,
        chapter: bounded_integer(chapter, u32::MAX.into(), "chapter")? as u32,
    })
}

fn bounded_integer(value: f64, max: u64, name: &str) -> napi::Result<u64> {
    if (0.0..=max as f64).contains(&value) && value.fract() == 0.0 {
        Ok(value as u64)
    } else {
        Err(napi::Error::new(
            napi::Status::InvalidArg,
            format!("{name} must be an integer from 0 through {max}"),
        ))
    }
}

#[napi(object)]
pub struct NapiSeriesAggregate {
    pub subject: String,
    pub relation: String,
    pub object: String,
    pub polarity: String,
    pub confidence: f64,
    pub spans: Vec<NapiChapterSpan>,
    pub rules: Vec<String>,
    /// No chapter's narration states the fact.
    pub reported: bool,
}

#[napi(object)]
pub struct NapiChapterSpan {
    pub book: u32,
    pub chapter: u32,
    /// `[start, end)` in the chapter's UTF-16 code units.
    pub span: Vec<u32>,
}

#[napi(object)]
pub struct NapiChapterFactOccurrence {
    pub book: u32,
    pub chapter: u32,
    pub fact: NapiFactOccurrence,
}
