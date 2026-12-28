use super::analysis::{convert_analysis, to_napi_candidate, NapiAnalysis, NapiTripleCandidate};
use super::evidence::{to_context, NapiResolvedEvidence};
use super::offsets::{Utf16Offsets, Utf16ToBytes};
use super::story::{to_napi_story, NapiStory};
use super::{failure, to_options, NapiOptions};
use crate::heuristic::{analyze_document_in, analyze_names_and_dialogue_in};
use crate::types::{
    CharacterMention, CharacterProfile, Dialogue, DocumentAnalysis, FactEvidence, FactOccurrence,
    MentionEvidence, NamesDialogueAnalysis, Proposition, PropositionArgument,
};
use crate::{
    analyze_document_with_syntax_in, AttributionSource, ReaderAnswer, ReaderEvidence,
    ReaderIdentity, ReaderQuote, SyntaxInference, SyntaxToken,
};
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Task};
use napi_derive::napi;

/// `evidence` fills what the text leaves unresolved and never replaces what it states.
#[napi]
pub fn analyze_document_napi(
    text: String,
    opts: Option<NapiOptions>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<NapiDocumentAnalysis> {
    DocumentTask::new(text, opts, evidence)?.compute()
}

#[napi(ts_return_type = "Promise<NapiDocumentAnalysis>")]
pub fn analyze_document_async_napi(
    text: String,
    opts: Option<NapiOptions>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<AsyncTask<DocumentTask>> {
    Ok(AsyncTask::new(DocumentTask::new(text, opts, evidence)?))
}

pub struct DocumentTask {
    text: String,
    options: crate::Options,
    evidence: Option<NapiResolvedEvidence>,
    #[cfg(feature = "model")]
    model: Option<std::sync::Arc<crate::DialogueModel>>,
    /// The npm package, for a task that looks for the installed model when it runs.
    #[cfg(feature = "model")]
    package: Option<std::path::PathBuf>,
}

impl DocumentTask {
    pub(super) fn new(
        text: String,
        opts: Option<NapiOptions>,
        evidence: Option<NapiResolvedEvidence>,
    ) -> napi::Result<Self> {
        crate::error::check_text_len(&text).map_err(failure)?;
        Ok(Self {
            text,
            options: to_options(opts)?,
            evidence,
            #[cfg(feature = "model")]
            model: None,
            #[cfg(feature = "model")]
            package: None,
        })
    }

    #[cfg(feature = "model")]
    pub(super) fn with_model(mut self, model: std::sync::Arc<crate::DialogueModel>) -> Self {
        self.model = Some(model);
        self
    }

    #[cfg(feature = "model")]
    pub(super) fn with_installed_model(mut self, package: std::path::PathBuf) -> Self {
        self.package = Some(package);
        self
    }
}

impl Task for DocumentTask {
    type Output = NapiDocumentAnalysis;
    type JsValue = NapiDocumentAnalysis;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        let context = to_context(&self.text, self.evidence.take())?;
        #[cfg(feature = "model")]
        if self.options.language == crate::Language::English {
            if let Some(package) = self.package.take() {
                self.model = crate::DialogueModel::installed_beside(Some(package))
                    .map_err(super::speaker::model_failure)?;
            }
        }
        #[cfg(feature = "model")]
        let context = match &self.model {
            Some(model) => model
                .read(&self.text, &self.options, context)
                .map_err(super::speaker::model_failure)?,
            None => context,
        };
        let document = analyze_document_in(&self.text, &self.options, &context).map_err(failure)?;
        let offsets = Utf16Offsets::new(&self.text)?;
        Ok(to_napi_document(document, &offsets))
    }

    fn resolve(&mut self, _: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output)
    }
}

#[napi(object)]
pub struct NapiReaderIdentity {
    pub id: String,
    pub aliases: Vec<String>,
}

#[napi(object)]
pub struct NapiReaderQuote {
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<f64>,
    pub quote: String,
    pub speaker: Option<String>,
}

#[napi(object)]
pub struct NapiReaderEvidence {
    pub identities: Vec<NapiReaderIdentity>,
    pub quotes: Vec<NapiReaderQuote>,
    /// Answers to `readerQuestionsNapi`, when they were asked.
    pub answers: Option<Vec<NapiReaderAnswer>>,
}

#[napi(object)]
pub struct NapiReaderAnswer {
    /// The range of the reader's quotation.
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<f64>,
    /// The log probability of Graph's speaker less that of the reader's own, averaged over both prompts.
    pub graph_over_reader: f64,
}

/// A numbered line of a question. In the first prompt answer A is Graph's speaker and B the reader's; in the second they change places. C is somebody else.
#[napi(object)]
pub struct NapiReaderChoice {
    pub number: u32,
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<u32>,
    pub graph: String,
    pub reader: String,
}

/// A stretch of the text with the speakers that Graph and the reader agree on written in, and numbered lines to choose a speaker for.
#[napi(object)]
pub struct NapiReaderQuestion {
    pub instructions: String,
    #[napi(ts_type = "[string, string]")]
    pub prompts: Vec<String>,
    pub lines: Vec<NapiReaderChoice>,
}

#[napi(object)]
pub struct NapiReaderAttribution {
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<u32>,
    pub speaker: Option<String>,
    pub confidence: Option<f64>,
    #[napi(ts_type = "'graph' | 'reader'")]
    pub source: String,
}

#[napi(object)]
pub struct NapiReaderDialogue {
    pub identities: Vec<NapiReaderIdentity>,
    pub lines: Vec<NapiReaderAttribution>,
}

pub struct ReaderDialogueTask {
    text: String,
    options: crate::Options,
    reader: NapiReaderEvidence,
}

impl Task for ReaderDialogueTask {
    type Output = NapiReaderDialogue;
    type JsValue = NapiReaderDialogue;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        let reader = reader_from_utf16(&self.text, &mut self.reader)?;
        let graph = crate::analyze_document(&self.text, &self.options).map_err(failure)?;
        let result = graph
            .reconcile_reader_dialogue_with(&self.text, &reader, &self.options)
            .map_err(failure)?;
        let offsets = Utf16Offsets::new(&self.text)?;
        Ok(NapiReaderDialogue {
            identities: result
                .identities
                .into_iter()
                .map(|person| NapiReaderIdentity {
                    id: person.id,
                    aliases: person.aliases,
                })
                .collect(),
            lines: result
                .lines
                .into_iter()
                .map(|line| NapiReaderAttribution {
                    span: offsets.span(line.span),
                    speaker: line.speaker,
                    confidence: line.confidence.map(f64::from),
                    source: match line.source {
                        AttributionSource::Graph => "graph",
                        AttributionSource::Reader => "reader",
                    }
                    .into(),
                })
                .collect(),
        })
    }

    fn resolve(&mut self, _: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output)
    }
}

/// Reconcile an external reader's dialogue with Graph on the worker pool. All ranges use UTF-16.
#[napi(ts_return_type = "Promise<NapiReaderDialogue>")]
pub fn analyze_reader_dialogue_napi(
    text: String,
    reader: NapiReaderEvidence,
    opts: Option<NapiOptions>,
) -> napi::Result<AsyncTask<ReaderDialogueTask>> {
    crate::error::check_text_len(&text).map_err(failure)?;
    Ok(AsyncTask::new(ReaderDialogueTask {
        text,
        options: to_options(opts)?,
        reader,
    }))
}

pub struct ReaderQuestionsTask {
    text: String,
    options: crate::Options,
    reader: NapiReaderEvidence,
}

impl Task for ReaderQuestionsTask {
    type Output = Vec<NapiReaderQuestion>;
    type JsValue = Vec<NapiReaderQuestion>;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        let reader = reader_from_utf16(&self.text, &mut self.reader)?;
        let graph = crate::analyze_document(&self.text, &self.options).map_err(failure)?;
        let questions = graph
            .reader_questions(&self.text, &reader, &self.options)
            .map_err(failure)?;
        let offsets = Utf16Offsets::new(&self.text)?;
        Ok(questions
            .into_iter()
            .map(|question| NapiReaderQuestion {
                instructions: question.instructions,
                prompts: question.prompts.into(),
                lines: question
                    .lines
                    .into_iter()
                    .map(|line| NapiReaderChoice {
                        number: line.number as u32,
                        span: offsets.span(line.span),
                        graph: line.graph,
                        reader: line.reader,
                    })
                    .collect(),
            })
            .collect())
    }

    fn resolve(&mut self, _: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output)
    }
}

/// What to ask an external reader about the lines whose speaker it and Graph disagree on. Put its choices in `answers` and call `analyzeReaderDialogueNapi` with the same evidence. All ranges use UTF-16.
#[napi(ts_return_type = "Promise<Array<NapiReaderQuestion>>")]
pub fn reader_questions_napi(
    text: String,
    reader: NapiReaderEvidence,
    opts: Option<NapiOptions>,
) -> napi::Result<AsyncTask<ReaderQuestionsTask>> {
    crate::error::check_text_len(&text).map_err(failure)?;
    Ok(AsyncTask::new(ReaderQuestionsTask {
        text,
        options: to_options(opts)?,
        reader,
    }))
}

fn reader_from_utf16(
    text: &str,
    evidence: &mut NapiReaderEvidence,
) -> napi::Result<ReaderEvidence> {
    let offsets = Utf16ToBytes::new(text);
    let identities = std::mem::take(&mut evidence.identities);
    let answers = evidence
        .answers
        .take()
        .into_iter()
        .flatten()
        .map(|answer| {
            let span = offsets.span(&answer.span).ok_or_else(|| {
                napi::Error::new(
                    napi::Status::InvalidArg,
                    "Reader answer is outside the source",
                )
            })?;
            Ok(ReaderAnswer {
                span,
                graph_over_reader: answer.graph_over_reader as f32,
            })
        })
        .collect::<napi::Result<_>>()?;
    let quotes = std::mem::take(&mut evidence.quotes)
        .into_iter()
        .map(|quote| {
            let span = offsets.span(&quote.span).ok_or_else(|| {
                napi::Error::new(
                    napi::Status::InvalidArg,
                    "Reader quote is outside the source",
                )
            })?;
            Ok(ReaderQuote {
                span,
                quote: quote.quote,
                speaker: quote.speaker,
            })
        })
        .collect::<napi::Result<_>>()?;
    let identities = identities
        .into_iter()
        .map(|person| ReaderIdentity {
            id: person.id,
            aliases: person.aliases,
        })
        .collect();
    Ok(ReaderEvidence {
        identities,
        quotes,
        answers,
    })
}

/// Read character mentions and attributed dialogue lines without events or relations.
#[napi]
pub fn analyze_names_and_dialogue_napi(
    text: String,
    opts: Option<NapiOptions>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<NapiNamesDialogueAnalysis> {
    let options = to_options(opts)?;
    let context = to_context(&text, evidence)?;
    let result = analyze_names_and_dialogue_in(&text, &options, &context).map_err(failure)?;
    let offsets = Utf16Offsets::new(&text)?;
    Ok(to_napi_names_dialogue(result, &offsets))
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
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<NapiDocumentAnalysis> {
    let options = to_options(opts)?;
    crate::error::check_text_len(&text).map_err(failure)?;
    let tokens = syntax_from_utf16(&text, syntax)?;
    let context = to_context(&text, evidence)?;
    let document =
        analyze_document_with_syntax_in(&text, &options, &context, &tokens, SyntaxInference::Joint)
            .map_err(failure)?;
    let offsets = Utf16Offsets::new(&text)?;
    Ok(to_napi_document(document, &offsets))
}

fn syntax_from_utf16(text: &str, syntax: Vec<NapiSyntaxToken>) -> napi::Result<Vec<SyntaxToken>> {
    let offsets = Utf16ToBytes::new(text);
    let index = |value: f64| {
        (value >= 0.0 && value <= f64::from(u32::MAX) && value.fract() == 0.0)
            .then_some(value as usize)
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
            Ok(SyntaxToken {
                span: offsets.span(&token.span).ok_or_else(invalid)?,
                head: index(token.head).ok_or_else(invalid)?,
                kind: serde_json::from_value(serde_json::Value::String(token.kind))
                    .map_err(|_| invalid())?,
                dependency: serde_json::from_value(serde_json::Value::String(token.dependency))
                    .map_err(|_| invalid())?,
            })
        })
        .collect()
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
    /// What turns and scenes show beyond who speaks. English only.
    pub story: NapiStory,
}

#[napi(object)]
pub struct NapiNamesDialogueAnalysis {
    pub mentions: Vec<NapiCharacterMention>,
    pub dialogue: NapiDialogue,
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
    /// The chance, from 0 to 1, that `speaker` is right, where it has been measured.
    pub confidence: Option<f64>,
    /// How likely `listener` is right, where the reader weighed it.
    pub listener_confidence: Option<f64>,
    /// `speaker` and the next likeliest person, where the text leaves it open between the two.
    /// Empty on every other line.
    pub possible_speakers: Vec<NapiPossibleSpeaker>,
}

/// Someone who may say a line, and the chance from 0 to 1 that they do.
#[napi(object)]
pub struct NapiPossibleSpeaker {
    pub speaker: String,
    pub confidence: f64,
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
    /// How likely the words mean this person, where the reader weighed it.
    pub confidence: Option<f64>,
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

pub(super) fn to_napi_profile(person: CharacterProfile) -> NapiCharacterProfile {
    NapiCharacterProfile {
        id: person.id,
        aliases: person.aliases,
        gender: person.gender.map(|g| g.as_str().to_string()),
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

pub(super) fn to_napi_document(
    document: DocumentAnalysis,
    offsets: &Utf16Offsets,
) -> NapiDocumentAnalysis {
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
        story,
    } = document;
    NapiDocumentAnalysis {
        analysis: convert_analysis(analysis, offsets),
        characters: characters.into_iter().map(to_napi_profile).collect(),
        mentions: to_napi_mentions(mentions, offsets),
        timeline: timeline
            .into_iter()
            .map(|f| to_napi_fact(f, offsets))
            .collect(),
        events: events
            .into_iter()
            .map(|e| NapiEventCandidate {
                kind: e.kind.as_str().to_string(),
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
                kind: k.kind.as_str().to_string(),
                actor: k.actor,
                recipient: k.recipient,
                topic: k.topic,
                span: offsets.span(k.span),
                content: offsets.span(k.content),
            })
            .collect(),
        dialogue: to_napi_dialogue(dialogue, offsets),
        locks: locks
            .into_iter()
            .map(|l| NapiLockEvidence {
                state: l.state.as_str().to_string(),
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
                kind: l.kind.as_str().into(),
                from: offsets.span(l.from),
                to: offsets.span(l.to),
                cue: offsets.span(l.cue),
            })
            .collect(),
        story: to_napi_story(story, offsets),
    }
}

fn to_napi_names_dialogue(
    result: NamesDialogueAnalysis,
    offsets: &Utf16Offsets,
) -> NapiNamesDialogueAnalysis {
    NapiNamesDialogueAnalysis {
        mentions: to_napi_mentions(result.mentions, offsets),
        dialogue: to_napi_dialogue(result.dialogue, offsets),
    }
}

fn to_napi_mentions(
    mentions: Vec<CharacterMention>,
    offsets: &Utf16Offsets,
) -> Vec<NapiCharacterMention> {
    mentions
        .into_iter()
        .map(|m| NapiCharacterMention {
            id: m.id,
            kind: m.kind.as_str().to_string(),
            span: offsets.span(m.span),
            confidence: m.confidence.map(f64::from),
        })
        .collect()
}

fn to_napi_dialogue(dialogue: Dialogue, offsets: &Utf16Offsets) -> NapiDialogue {
    NapiDialogue {
        responses: dialogue
            .responses
            .into_iter()
            .map(|r| NapiDialogueResponse {
                kind: r.kind.as_str().into(),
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
                confidence: line.confidence.map(f64::from),
                listener_confidence: line.listener_confidence.map(f64::from),
                possible_speakers: line
                    .possible_speakers
                    .into_iter()
                    .map(|possible| NapiPossibleSpeaker {
                        speaker: possible.speaker,
                        confidence: possible.confidence.into(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn to_napi_argument(
    PropositionArgument { role, span, entity }: PropositionArgument,
    offsets: &Utf16Offsets,
) -> NapiPropositionArgument {
    NapiPropositionArgument {
        role: role.as_str().into(),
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
        kind: kind.as_str().into(),
        rule: rule.as_str().into(),
        span: offsets.span(span),
        predicate: offsets.span(predicate),
        arguments: arguments
            .into_iter()
            .map(|a| to_napi_argument(a, offsets))
            .collect(),
        qualifiers: qualifiers
            .into_iter()
            .map(|q| NapiPropositionQualifier {
                kind: q.kind.as_str().into(),
                cue: offsets.span(q.cue),
            })
            .collect(),
        polarity: predicate_polarity.as_str().to_string(),
        factuality: factuality.as_str().into(),
        modality: modality.as_str().into(),
        speaker,
        listener,
        utterance: utterance.map(|span| offsets.span(span)),
    }
}

pub(super) fn to_napi_fact(f: FactOccurrence, offsets: &Utf16Offsets) -> NapiFactOccurrence {
    NapiFactOccurrence {
        candidate: to_napi_candidate(f.candidate, offsets),
        polarity: f.polarity.as_str().to_string(),
        state: f.state.map(|state| state.as_str().to_string()),
        ends_state: f.ends_state,
        calibrated_confidence: f.calibrated_confidence.map(f64::from),
        factuality: f.factuality.as_str().into(),
        modality: f.modality.as_str().into(),
        speaker: f.speaker,
        evidence: f.evidence.map(|e| to_napi_evidence(e, offsets)),
    }
}

fn to_napi_evidence(evidence: FactEvidence, offsets: &Utf16Offsets) -> NapiFactEvidence {
    let mention = |m: MentionEvidence| NapiMentionEvidence {
        span: offsets.span(m.span),
        kind: m.kind.as_str().to_string(),
        supplied: m.supplied.map(f64::from),
    };
    NapiFactEvidence {
        sentence: offsets.span(evidence.sentence),
        cue: offsets.span(evidence.cue),
        subject: mention(evidence.subject),
        object: mention(evidence.object),
    }
}
