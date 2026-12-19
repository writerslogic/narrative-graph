mod calibration;
pub mod error;
mod evidence;
pub mod heuristic;
#[cfg(feature = "model")]
// The speaker model runs the raw-text path; the preparation that rebuilds the training data
// (layout recovery, the nominal lexicon, `MultiHead::speakers`) is reached only by the
// parity tests.
#[cfg_attr(not(test), allow(dead_code))]
mod joint;
pub mod narrative_model;
#[cfg(all(test, feature = "model"))]
mod onnx_test;
mod parallel;
#[cfg(feature = "pos")]
pub mod pos;
mod propositions;
mod questions;
mod series;
#[cfg(feature = "model")]
pub mod speaker_model;
pub mod syntax;
mod text;
pub mod types;
#[cfg(feature = "ud")]
pub mod ud;

pub use calibration::{rule_calibration, CalibrationGroup, RuleCalibration};
pub use error::{NarrativeGraphError, Result};
pub use evidence::{
    EarlierStateMatch, EvidenceAnchor, EvidenceCoverage, OwnedDialogueResponse, OwnedProposition,
    OwnedPropositionLink, PropositionEvidence, RelationEvidence, SourcePassage,
};
#[cfg(feature = "model")]
pub use heuristic::model::StudentModel;
pub use heuristic::{
    analyze, analyze_document, analyze_document_in, analyze_document_with_syntax,
    analyze_document_with_syntax_in, analyze_in, analyze_names_and_dialogue,
    analyze_names_and_dialogue_in, extract_aggregates, extract_aggregates_in,
    extract_candidate_triples, extract_candidate_triples_in, find_conflicts, find_conflicts_in,
    speech_spans, Context, WORTH_QUOTING,
};
#[cfg(feature = "model")]
pub use narrative_model::NarrativeModel;
pub use questions::{AskedLine, AskedPerson, SpeakerQuestion};
pub use series::{
    ChapterInput, ChapterPosition, ChapterSpan, Series, SeriesAggregate, SeriesDelta,
};
#[cfg(feature = "model")]
pub use speaker_model::{
    SpeakerAnalysis, SpeakerCharacter, SpeakerManifest, SpeakerModel, SpeakerPlan,
    SpeakerQuantization, SpeakerQuote, SpeakerWindow, WindowResult,
};
pub use syntax::{Dependency, SyntaxInference, SyntaxKind, SyntaxToken};
pub use types::{
    AggregateTriple, Analysis, AttributeEvidence, CastMember, CharacterMention, CharacterProfile,
    Conflict, ConflictKind, Dialogue, DialogueLine, DialogueResponse, DialogueResponseKind,
    DocumentAnalysis, EventCandidate, EventKind, FactEvidence, FactOccurrence, Factuality,
    FamilyLink, Gender, KnowledgeFact, KnowledgeKind, Language, LockEvidence, LockState,
    MentionEvidence, MentionKind, Modality, NamesDialogueAnalysis, Options, Polarity, Proposition,
    PropositionArgument, PropositionKind, PropositionLink, PropositionLinkKind,
    PropositionQualifier, PropositionQualifierKind, PropositionRule, Rejection, RelationshipState,
    ResolvedMention, ResolvedSpeaker, Selection, SemanticRole, TransferEvidence, TripleCandidate,
};

#[cfg(feature = "node-api")]
pub mod napi_bindings;

// `wasm` is independent of `model` (decision D15): the model stack is not built for wasm32.
#[cfg(feature = "wasm")]
pub mod wasm_bindings;
