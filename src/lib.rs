mod calibration;
#[cfg(feature = "model")]
pub mod dialogue_model;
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
pub mod prose;
mod questions;
mod reader_attribution;
mod series;
#[cfg(feature = "model")]
pub mod speaker_model;
mod story;
pub mod syntax;
mod text;
pub mod types;
#[cfg(feature = "ud")]
pub mod ud;
mod voice;

pub use calibration::{rule_calibration, CalibrationGroup, RuleCalibration};
#[cfg(feature = "model")]
pub use dialogue_model::{read_document, DialogueManifest, DialogueModel, JoinWeights};
pub use error::{NarrativeGraphError, Result};
pub use evidence::{
    BindingBasis, ClaimContext, EarlierStateMatch, EvidenceAnchor, EvidenceCoverage,
    IdentityDecision, OwnedDialogueResponse, OwnedProposition, OwnedPropositionLink,
    PropositionEvidence, RelationEvidence, SourcePassage,
};
#[cfg(feature = "model")]
pub use heuristic::model::StudentModel;
#[cfg(feature = "serde")]
pub use heuristic::SceneEvidence;
pub use heuristic::{
    analyze, analyze_document, analyze_document_in, analyze_document_with_syntax,
    analyze_document_with_syntax_in, analyze_in, analyze_long_document_in,
    analyze_long_document_with_feedback, analyze_names_and_dialogue, analyze_names_and_dialogue_in,
    analyze_names_and_speech, analyze_names_and_speech_in, analyze_reader_dialogue_in,
    analyze_with_identities_in, extract_aggregates, extract_aggregates_in,
    extract_candidate_triples, extract_candidate_triples_in, extract_evidence, extract_evidence_in,
    find_conflicts, find_conflicts_in, group_mentions, has_dialogue_cues, identity_tokens,
    section_ranges, speech_spans, CandidateKind, CastMention, CastReader, CastReading, Context,
    Extraction, GapKind, IdentityCandidate, IdentityEvidence, IdentityObservation, LinkBasis,
    LongDocument, LongReader, MentionGroup, PronounObservation, PronounShape, ReadGap, ReadLimits,
    SupportedAddress, SupportedTurn, WORTH_QUOTING,
};
#[cfg(feature = "model")]
pub use narrative_model::NarrativeModel;
pub use questions::{AskedLine, AskedPerson, SpeakerQuestion};
pub use reader_attribution::{
    AttributionSource, ReaderAnswer, ReaderAttribution, ReaderChoice, ReaderDialogue,
    ReaderEvidence, ReaderIdentity, ReaderQuestion, ReaderQuote,
};
pub use series::{
    ChapterInput, ChapterPosition, ChapterSpan, Series, SeriesAggregate, SeriesDelta,
};
#[cfg(feature = "model")]
pub use speaker_model::{
    SpeakerAnalysis, SpeakerCharacter, SpeakerManifest, SpeakerModel, SpeakerPlan,
    SpeakerQuantization, SpeakerQuote, SpeakerWindow, WindowResult,
};
pub use story::{
    AddressTerm, CharacterTrait, Feeling, KnowledgeChange, KnowledgeStep, Movement, MovementKind,
    Possession, PossessionKind, Presence, Scene, SpeechAct, Story, Thought, TraitKind,
    TurnEvidence, Untruth, UntruthKind,
};
pub use syntax::{Dependency, SyntaxInference, SyntaxKind, SyntaxToken};
pub use text::WordBoundaries;
pub use types::{
    AggregateTriple, Analysis, AttributeEvidence, CastMember, CharacterMention, CharacterProfile,
    Conflict, ConflictKind, Dialogue, DialogueLine, DialogueResponse, DialogueResponseKind,
    DocumentAnalysis, EventCandidate, EventKind, FactEvidence, FactOccurrence, Factuality,
    FamilyLink, Gender, KnowledgeFact, KnowledgeKind, Language, LockEvidence, LockState,
    MentionEvidence, MentionKind, Modality, NamesAndSpeech, NamesDialogueAnalysis, Options,
    Polarity, PossibleSpeaker, Proposition, PropositionArgument, PropositionKind, PropositionLink,
    PropositionLinkKind, PropositionQualifier, PropositionQualifierKind, PropositionRule,
    Rejection, RelationshipState, ResolvedAddressee, ResolvedMention, ResolvedSpeaker, Selection,
    SemanticRole, TransferEvidence, TripleCandidate,
};
pub use voice::{VoiceEvidence, VoiceMode, VoiceResolution, VoiceRole, VoiceRoleKind};

#[cfg(feature = "node-api")]
pub mod napi_bindings;

// `wasm` is independent of `model`: the model stack is not built for wasm32.
#[cfg(feature = "wasm")]
pub mod wasm_bindings;
