use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct TripleCandidate {
    /// Entity ID normalized to lowercase, with underscores between words.
    pub subject: String,
    /// Controlled relation name after ontology mapping.
    pub relation: String,
    /// Same normalization as the subject.
    pub object: String,
    /// Score in [0, 1] from rule strength and entity proximity.
    pub confidence: f32,
    /// Half-open UTF-8 byte range in the input.
    pub span: [usize; 2],
    pub rule: String,
}

/// Suppresses this normalized triple throughout the document, including after edits.
/// Use the relation name after ontology mapping. Symmetric relations match in either order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Rejection {
    pub subject: String,
    pub relation: String,
    pub object: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum Language {
    #[default]
    English,
    /// Traditional or simplified Chinese.
    Chinese,
    /// Spanish prose: honorifics, speech verbs, kinship nouns and « » or quoted dialogue.
    Spanish,
    /// European and Brazilian Portuguese prose: honorifics, speech verbs, kinship nouns, travessão
    /// (—) dialogue and “ ” or « » quotes.
    Portuguese,
    /// Italian prose: honorifics, speech verbs, kinship nouns and « », “ ” or em-dash dialogue.
    Italian,
    /// German prose: capitalized nouns, honorifics, speech verbs, kinship nouns and „ “ or » « dialogue.
    German,
    /// French prose: honorifics, speech verbs, kinship nouns, elisions, « » or dash dialogue and
    /// inverted tags (“dit-il”).
    French,
}

impl Language {
    /// The language a BCP 47 tag names by its primary subtag, as in `es-419`, `zh-Hant` or
    /// `en_GB`, or one of the names `english`, `chinese`, `spanish`, `portuguese`, `italian`, `german` and `french`, ignoring case. `None` for a
    /// language without a reader.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag.split(['-', '_']).next().unwrap_or(tag);
        [
            (Self::English, "en", "english"),
            (Self::Chinese, "zh", "chinese"),
            (Self::Spanish, "es", "spanish"),
            (Self::Portuguese, "pt", "portuguese"),
            (Self::Italian, "it", "italian"),
            (Self::German, "de", "german"),
            (Self::French, "fr", "french"),
        ]
        .into_iter()
        .find(|(_, code, name)| {
            primary.eq_ignore_ascii_case(code) || tag.eq_ignore_ascii_case(name)
        })
        .map(|(language, ..)| language)
    }

    /// The primary BCP 47 language subtag.
    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh",
            Self::Spanish => "es",
            Self::Portuguese => "pt",
            Self::Italian => "it",
            Self::German => "de",
            Self::French => "fr",
        }
    }
}

/// Which statements become facts. The choice follows how the text states a relation, not a score;
/// combine it with `min_confidence` or `DocumentAnalysis::facts_at_least` for a numeric floor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum Selection {
    /// Only what the narration itself states. Characters' statements and speaker pairs inferred
    /// from turn order are left out.
    HighPrecision,
    /// Narration and characters' statements. Thoughts, wishes and possibilities appear only in
    /// `DocumentAnalysis::timeline`.
    #[default]
    Standard,
    /// Everything, including relations a character only believes, imagines or doubts.
    Discovery,
}

#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Options {
    /// Maps surface forms to canonical IDs. English keys containing uppercase letters match
    /// capitalized mentions exactly after period removal. Lowercase keys match case-insensitive
    /// whole phrases and add mentions only where they do not overlap an existing mention.
    /// These mentions participate in pronoun resolution.
    #[cfg_attr(feature = "serde", serde(default))]
    pub aliases: BTreeMap<String, String>,

    /// Inclusive confidence floor. Defaults to 0.
    #[cfg_attr(feature = "serde", serde(default))]
    pub min_confidence: Option<f32>,

    /// Per-call, caller-owned exclusions. Matching triples are omitted without changing other scores.
    #[cfg_attr(feature = "serde", serde(default))]
    pub rejections: Vec<Rejection>,

    /// Replaces recognized relation names. Unmapped relations retain their default names.
    #[cfg_attr(feature = "serde", serde(default))]
    pub ontology: BTreeMap<String, String>,

    /// Defaults to English. Chinese aliases match literal character sequences without word boundaries.
    #[cfg_attr(feature = "serde", serde(default))]
    pub language: Language,

    /// Restricts dialogue attribution to cast members. Character profiles outside the cast are retained.
    /// Alias matching supports titles and name variants. Explicit aliases take precedence, and a
    /// shared cast alias alone cannot select a character.
    #[cfg_attr(feature = "serde", serde(default))]
    pub cast: Vec<CastMember>,

    /// Prevents direct and transitive identity merges between paired names, ignoring case and periods.
    /// Explicit alias and cast assignments take precedence.
    #[cfg_attr(feature = "serde", serde(default))]
    pub separate: Vec<[String; 2]>,

    /// Which statements reach candidates, aggregates and conflicts.
    #[cfg_attr(feature = "serde", serde(default))]
    pub selection: Selection,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct CastMember {
    pub id: String,
    /// Names for this cast member. Lowercase English aliases follow the phrase rules in `Options::aliases`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum Polarity {
    Asserted,
    Denied,
}

/// Retains all supporting spans for a triple and polarity. Assertions and denials form separate aggregates.
/// Symmetric relations such as `friend_of` list the two IDs alphabetically.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct AggregateTriple {
    pub subject: String,
    pub relation: String,
    pub object: String,
    pub polarity: Polarity,
    /// Maximum supporting confidence. Repetition is recorded in `spans`.
    pub confidence: f32,
    /// Every span the fact was found at, in document order. Never empty.
    pub spans: Vec<[usize; 2]>,
    /// Distinct supporting rules in order of first occurrence.
    pub rules: Vec<String>,
    /// Every supporting span is a character's statement. The narration never states the fact.
    #[cfg_attr(feature = "serde", serde(default))]
    pub reported: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum ConflictKind {
    Denial,
    /// Multiple subjects for a relation that admits one subject per object.
    Cardinality,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Conflict {
    pub kind: ConflictKind,
    /// Both claims are in source order, independent of which is true.
    pub left: AggregateTriple,
    pub right: AggregateTriple,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Analysis {
    pub candidates: Vec<TripleCandidate>,
    pub aggregates: Vec<AggregateTriple>,
    pub conflicts: Vec<Conflict>,
}

/// The document's agreeing gender cues for a named character, when available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum Gender {
    Feminine,
    Masculine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct FamilyLink {
    pub role: String,
    pub relative: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct CharacterProfile {
    pub id: String,
    pub aliases: Vec<String>,
    pub gender: Option<Gender>,
    pub family: Vec<FamilyLink>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum MentionKind {
    Name,
    Pronoun,
    Description,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct CharacterMention {
    pub id: String,
    pub kind: MentionKind,
    pub span: [usize; 2],
    /// How likely the words mean this person, from 0 to 1, where the reader weighed it: for “he”,
    /// “she” and their forms. `None` elsewhere.
    pub confidence: Option<f32>,
}

/// Document evidence in source order. Timeline entries include repeated observations.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct DocumentAnalysis {
    pub analysis: Analysis,
    pub characters: Vec<CharacterProfile>,
    pub mentions: Vec<CharacterMention>,
    pub timeline: Vec<FactOccurrence>,
    pub events: Vec<EventCandidate>,
    pub knowledge: Vec<KnowledgeFact>,
    pub dialogue: Dialogue,
    #[cfg_attr(feature = "serde", serde(default))]
    pub locks: Vec<LockEvidence>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub transfers: Vec<TransferEvidence>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub attributes: Vec<AttributeEvidence>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub propositions: Vec<Proposition>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub proposition_links: Vec<PropositionLink>,
    /// What turns and scenes show beyond who speaks. English only.
    #[cfg_attr(feature = "serde", serde(default))]
    pub story: crate::Story,
}

/// Character mentions and attributed dialogue lines without relation or event extraction.
/// `dialogue.responses` is empty because response inference needs propositions.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct NamesDialogueAnalysis {
    pub mentions: Vec<CharacterMention>,
    pub dialogue: Dialogue,
}

/// Name mentions and the spoken parts of quotations, in source order.
/// Ranges are half-open UTF-8 byte offsets, excluding intervening speech tags.
/// This projection carries no identity or attribution decisions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct NamesAndSpeech {
    pub names: Vec<[usize; 2]>,
    pub spoken: Vec<[usize; 2]>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct DialogueLine {
    pub speaker: Option<String>,
    pub listener: Option<String>,
    /// Byte range covering the utterance in the input.
    pub span: [usize; 2],
    /// Quoted byte ranges, excluding any interleaved attribution.
    pub spoken_spans: Vec<[usize; 2]>,
    /// Byte range of an explicit speaker tag. Absent for inferred or unknown speakers.
    #[cfg_attr(feature = "serde", serde(default))]
    pub tag_span: Option<[usize; 2]>,
    /// The speaker came from the caller's [`ResolvedSpeaker`] evidence, not from the text.
    #[cfg_attr(feature = "serde", serde(default))]
    pub supplied: bool,
    /// The chance, from 0 to 1, that `speaker` is right. Lines at 0.85 or more are right about nine
    /// times in ten. A speaker the caller supplied carries the caller's confidence, weighed against
    /// what the text shows. Absent without a speaker, and where the chance has not been measured:
    /// scripts, quotations inside speech, and languages other than English.
    #[cfg_attr(feature = "serde", serde(default))]
    pub confidence: Option<f32>,
    /// How likely `listener` is right, from 0 to 1, where the reader weighed it.
    pub listener_confidence: Option<f32>,
    /// `speaker` and the next likeliest person, where the text leaves it open between the two.
    /// Empty on every other line.
    #[cfg_attr(feature = "serde", serde(default))]
    pub possible_speakers: Vec<PossibleSpeaker>,
}

/// Someone who may say a line, and the chance from 0 to 1 that they do.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct PossibleSpeaker {
    pub speaker: String,
    pub confidence: f32,
}

impl DialogueLine {
    /// Whether `speaker` is only the likeliest person, with a chance under 0.35. About two guesses in
    /// five are right. Facts, propositions, listeners and the story never rest on a guess.
    pub fn is_guess(&self) -> bool {
        self.speaker.is_some()
            && !self.supplied
            && self
                .confidence
                .is_some_and(|chance| chance < crate::heuristic::WORTH_NAMING)
    }

    /// Whether both measured attribution chances meet the bar for dialogue evidence.
    /// An unmeasured chance counts as sure.
    pub fn is_surely_attributed(&self) -> bool {
        [self.confidence, self.listener_confidence]
            .into_iter()
            .all(|chance| chance.map_or(true, |chance| chance >= crate::WORTH_QUOTING))
    }
}

/// Dialogue lines in source order, including lines with incomplete attribution.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Dialogue {
    pub lines: Vec<DialogueLine>,
    /// Number of lines with an unknown speaker or listener.
    pub unattributed: usize,
    #[cfg_attr(feature = "serde", serde(default))]
    pub responses: Vec<DialogueResponse>,
}

impl Dialogue {
    /// Spoken pieces paired with their turn, excluding tags in interrupted speech.
    /// All offsets are half-open byte ranges in the original input.
    pub fn spoken_passages(&self) -> impl Iterator<Item = ([usize; 2], &DialogueLine)> {
        self.lines
            .iter()
            .flat_map(|line| line.spoken_spans.iter().map(move |&span| (span, line)))
    }

    pub(crate) fn from_lines(mut lines: Vec<DialogueLine>) -> Self {
        lines.sort_by_key(|line| line.span);
        let unattributed = lines
            .iter()
            .filter(|line| line.speaker.is_none() || line.listener.is_none())
            .count();
        Self {
            lines,
            unattributed,
            responses: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum DialogueResponseKind {
    Answer,
    Rejection,
    Correction,
}

/// A relation between a responding turn and a proposition in the preceding turn.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct DialogueResponse {
    pub kind: DialogueResponseKind,
    /// The responding dialogue line's bounding source span.
    pub utterance: [usize; 2],
    /// The predicate anchor of the proposition being answered or challenged.
    pub antecedent: [usize; 2],
    pub cue: [usize; 2],
    /// The explicit phrase filling a question's missing argument, when present.
    pub argument: Option<PropositionArgument>,
    /// The predicate anchor of an explicit correction in the responding turn.
    pub replacement: Option<[usize; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum RelationshipState {
    Engaged,
    Married,
    Widowed,
    Divorced,
    Friends,
    Enemies,
    Allies,
}

impl RelationshipState {
    pub(crate) fn from_relation(relation: &str) -> Option<Self> {
        Some(match relation {
            "engaged_to" | "fiance_of" => Self::Engaged,
            "spouse_of" | "wife_of" | "husband_of" => Self::Married,
            "widow_of" => Self::Widowed,
            "divorced" | "ex_wife_of" | "ex_husband_of" => Self::Divorced,
            "friend_of" => Self::Friends,
            "enemy_of" => Self::Enemies,
            "ally_of" => Self::Allies,
            _ => return None,
        })
    }
}

/// How the text refers to a participant.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct MentionEvidence {
    /// Half-open UTF-8 byte range of the words naming the participant.
    pub span: [usize; 2],
    pub kind: MentionKind,
    /// The caller's confidence when its resolved evidence identified this mention.
    pub supplied: Option<f32>,
}

/// Who some words refer to, as resolved outside this crate, such as by a coreference model.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ResolvedMention {
    /// Half-open UTF-8 byte range in the input.
    pub span: [usize; 2],
    /// A canonical ID, or any name the text or options give to exactly one character.
    pub name: String,
    /// The caller's confidence, from 0 to 1.
    pub confidence: f32,
}

/// Who speaks a quotation, as resolved outside this crate.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ResolvedSpeaker {
    /// Half-open UTF-8 byte range of the quoted words in the input.
    pub quote: [usize; 2],
    /// A canonical ID, or any name the text or options give to exactly one character.
    pub speaker: String,
    /// The caller's confidence, from 0 to 1.
    pub confidence: f32,
}

/// An externally resolved addressee for an exact spoken range.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ResolvedAddressee {
    pub quote: [usize; 2],
    pub addressee: String,
    pub confidence: f32,
}

/// The source text behind one relation.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct FactEvidence {
    pub sentence: [usize; 2],
    /// The words that state the relation, such as "loved" or "brother".
    pub cue: [usize; 2],
    pub subject: MentionEvidence,
    pub object: MentionEvidence,
}

#[cfg(feature = "serde")]
fn asserted() -> Factuality {
    Factuality::Asserted
}

#[cfg(feature = "serde")]
fn actual() -> Modality {
    Modality::Actual
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct FactOccurrence {
    pub candidate: TripleCandidate,
    pub polarity: Polarity,
    pub state: Option<RelationshipState>,
    /// An explicit end to a state, such as "no longer friends".
    pub ends_state: bool,
    /// Observed correctness of comparable predictions in the public calibration set.
    /// Absent for thoughts and possibilities, and when the caller resolved a participant.
    pub calibrated_confidence: Option<f32>,
    /// `Asserted` for narration, `Reported` for a character's statement, and `Embedded` for what
    /// a character only thinks, wishes or denies.
    #[cfg_attr(feature = "serde", serde(default = "asserted"))]
    pub factuality: Factuality,
    #[cfg_attr(feature = "serde", serde(default = "actual"))]
    pub modality: Modality,
    /// The character who makes a reported statement, when known.
    #[cfg_attr(feature = "serde", serde(default))]
    pub speaker: Option<String>,
    /// Absent for relations read from conversation structure and for Chinese.
    #[cfg_attr(feature = "serde", serde(default))]
    pub evidence: Option<FactEvidence>,
}

impl DocumentAnalysis {
    /// All state observations about this pair, in source order.
    pub fn relationship_history<'a>(
        &'a self,
        person: &'a str,
        other: &'a str,
    ) -> impl Iterator<Item = &'a FactOccurrence> {
        self.timeline.iter().filter(move |entry| {
            let c = &entry.candidate;
            entry.state.is_some()
                && ((c.subject == person && c.object == other)
                    || (c.subject == other && c.object == person))
        })
    }

    /// Observations with a supported estimate at or above the requested probability.
    pub fn facts_at_least(
        &self,
        probability: f32,
    ) -> crate::Result<impl Iterator<Item = &FactOccurrence>> {
        if !(0.0..=1.0).contains(&probability) {
            return Err(crate::NarrativeGraphError::InvalidConfidenceThreshold(
                probability,
            ));
        }
        Ok(self.timeline.iter().filter(move |entry| {
            entry
                .calibrated_confidence
                .is_some_and(|estimate| estimate >= probability)
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum EventKind {
    Duel,
    Proposal,
    Journey,
    Death,
}

/// One event stated in the text, with canonical participants and a byte span.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct EventCandidate {
    pub kind: EventKind,
    pub actor: String,
    pub target: Option<String>,
    pub location: Option<String>,
    pub span: [usize; 2],
    /// The words that name the event in the source text.
    pub trigger: [usize; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum PropositionKind {
    Action,
    State,
    StateChange,
    Communication,
    Knowledge,
    Belief,
    Intention,
    Goal,
    Commitment,
    Resolution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum PropositionRule {
    Finite,
    Auxiliary,
    Copular,
    Coordinated,
    Complement,
    Inverted,
    Imperative,
    SpeechTag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum Factuality {
    Asserted,
    Reported,
    Embedded,
    Hypothetical,
    /// A past conditional construction; the opposite truth is not established by this label.
    Counterfactual,
    Question,
    Directive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum Modality {
    Actual,
    Possible,
    Necessary,
    Future,
    Conditional,
    Intended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum SemanticRole {
    Agent,
    Patient,
    Theme,
    Experiencer,
    Speaker,
    Recipient,
    Instrument,
    Source,
    Destination,
    Location,
    Time,
    Content,
    State,
    Subject,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct PropositionArgument {
    pub role: SemanticRole,
    /// Half-open UTF-8 byte range of the source phrase.
    pub span: [usize; 2],
    /// Canonical character ID when supported by mention or dialogue evidence.
    pub entity: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum PropositionQualifierKind {
    Habitual,
    PastPerfect,
    Retrospective,
    Prospective,
    UnresolvedPerspective,
    /// A stated lower bound on when this proposition applies, grounded in a time argument.
    AppliesFrom,
    /// A stated upper bound on when this proposition applies, grounded in a time argument.
    AppliesUntil,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct PropositionQualifier {
    pub kind: PropositionQualifierKind,
    /// Half-open UTF-8 byte range of the source expression.
    pub cue: [usize; 2],
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Proposition {
    pub kind: PropositionKind,
    pub rule: PropositionRule,
    /// Half-open UTF-8 byte range of the proposition's source clause.
    pub span: [usize; 2],
    /// Half-open UTF-8 byte range of the predicate anchor in this document.
    pub predicate: [usize; 2],
    pub arguments: Vec<PropositionArgument>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub qualifiers: Vec<PropositionQualifier>,
    pub polarity: Polarity,
    pub factuality: Factuality,
    pub modality: Modality,
    /// Canonical character ID of the speaker for quoted content.
    pub speaker: Option<String>,
    /// Canonical character ID of the listener for quoted content.
    pub listener: Option<String>,
    /// Half-open UTF-8 byte range of the associated utterance.
    pub utterance: Option<[usize; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum PropositionLinkKind {
    Cause,
    /// The source event makes the target possible without asserting that it occurred.
    Enables,
    /// The source event blocks the target; the target remains an embedded proposition.
    Prevents,
    Condition,
    Prerequisite,
    Before,
    Overlap,
    Content,
    Purpose,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct PropositionLink {
    pub kind: PropositionLinkKind,
    /// Predicate anchor of the cause, condition, prerequisite, earlier clause,
    /// or governing clause.
    pub from: [usize; 2],
    /// Predicate anchor of the effect, dependent clause, later clause,
    /// or subordinate clause.
    pub to: [usize; 2],
    /// Half-open UTF-8 byte range of the expression supporting the link.
    pub cue: [usize; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum KnowledgeKind {
    Learned,
    Known,
    Told,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct KnowledgeFact {
    pub kind: KnowledgeKind,
    pub actor: String,
    pub recipient: Option<String>,
    pub topic: Option<String>,
    pub span: [usize; 2],
    /// The proposition or topic phrase in the original text.
    pub content: [usize; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum LockState {
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct LockEvidence {
    pub state: LockState,
    /// Absent when the source states only the object’s condition.
    pub actor: Option<String>,
    /// Lowercased object phrase without its determiner. Equal phrases can name different objects.
    pub object: String,
    /// Byte range of the object phrase, determiner included.
    pub object_span: [usize; 2],
    pub span: [usize; 2],
    pub trigger: [usize; 2],
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct TransferEvidence {
    pub giver: String,
    pub receiver: String,
    /// The object's words, lowercased and without the determiner.
    pub object: String,
    /// Byte range of the object phrase, determiner included.
    pub object_span: [usize; 2],
    pub span: [usize; 2],
    pub trigger: [usize; 2],
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct AttributeEvidence {
    pub subject: String,
    /// One of "eyes", "hair", "beard", "moustache", "complexion", "skin" or
    /// "age".
    pub attribute: String,
    /// Lowercased source wording.
    pub value: String,
    pub value_span: [usize; 2],
    pub span: [usize; 2],
}

macro_rules! wire_names {
    ($($ty:ident { $($variant:ident => $name:literal),+ $(,)? })+) => {
        $(
            impl $ty {
                /// The variant's name in JSON, TypeScript and Node outputs.
                pub const fn as_str(self) -> &'static str {
                    match self {
                        $(Self::$variant => $name,)+
                    }
                }
            }
        )+

        #[cfg(all(test, feature = "json"))]
        #[test]
        fn wire_names_match_serde() {
            $($(
                assert_eq!(serde_json::to_value($ty::$variant).unwrap(), $name);
            )+)+
        }
    };
}

wire_names! {
    Polarity {
        Asserted => "asserted",
        Denied => "denied",
    }
    ConflictKind {
        Denial => "denial",
        Cardinality => "cardinality",
    }
    Gender {
        Feminine => "feminine",
        Masculine => "masculine",
    }
    MentionKind {
        Name => "name",
        Pronoun => "pronoun",
        Description => "description",
    }
    EventKind {
        Duel => "duel",
        Proposal => "proposal",
        Journey => "journey",
        Death => "death",
    }
    KnowledgeKind {
        Learned => "learned",
        Known => "known",
        Told => "told",
    }
    DialogueResponseKind {
        Answer => "answer",
        Rejection => "rejection",
        Correction => "correction",
    }
    LockState {
        Locked => "locked",
        Unlocked => "unlocked",
    }
    PropositionLinkKind {
        Cause => "cause",
        Enables => "enables",
        Prevents => "prevents",
        Condition => "condition",
        Prerequisite => "prerequisite",
        Before => "before",
        Overlap => "overlap",
        Content => "content",
        Purpose => "purpose",
    }
    SemanticRole {
        Agent => "agent",
        Patient => "patient",
        Theme => "theme",
        Experiencer => "experiencer",
        Speaker => "speaker",
        Recipient => "recipient",
        Instrument => "instrument",
        Source => "source",
        Destination => "destination",
        Location => "location",
        Time => "time",
        Content => "content",
        State => "state",
        Subject => "subject",
    }
    PropositionKind {
        Action => "action",
        State => "state",
        StateChange => "state_change",
        Communication => "communication",
        Knowledge => "knowledge",
        Belief => "belief",
        Intention => "intention",
        Goal => "goal",
        Commitment => "commitment",
        Resolution => "resolution",
    }
    PropositionRule {
        Finite => "finite",
        Auxiliary => "auxiliary",
        Copular => "copular",
        Coordinated => "coordinated",
        Complement => "complement",
        Inverted => "inverted",
        Imperative => "imperative",
        SpeechTag => "speech_tag",
    }
    PropositionQualifierKind {
        Habitual => "habitual",
        PastPerfect => "past_perfect",
        Retrospective => "retrospective",
        Prospective => "prospective",
        UnresolvedPerspective => "unresolved_perspective",
        AppliesFrom => "applies_from",
        AppliesUntil => "applies_until",
    }
    Factuality {
        Asserted => "asserted",
        Reported => "reported",
        Embedded => "embedded",
        Hypothetical => "hypothetical",
        Counterfactual => "counterfactual",
        Question => "question",
        Directive => "directive",
    }
    Modality {
        Actual => "actual",
        Possible => "possible",
        Necessary => "necessary",
        Future => "future",
        Conditional => "conditional",
        Intended => "intended",
    }
    RelationshipState {
        Engaged => "engaged",
        Married => "married",
        Widowed => "widowed",
        Divorced => "divorced",
        Friends => "friends",
        Enemies => "enemies",
        Allies => "allies",
    }
}
