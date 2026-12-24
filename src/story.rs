//! What a scene shows beyond who speaks: what an utterance does, how it is said and whom it addresses.

type Span = [usize; 2];

/// What a speaker does with an utterance, as its own words or its tag show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum SpeechAct {
    Question,
    Request,
    Order,
    Offer,
    Promise,
    Threat,
    Refusal,
    Agreement,
    Denial,
    Accusation,
    Apology,
    Thanks,
    Greeting,
    Farewell,
}

impl SpeechAct {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Question => "question",
            Self::Request => "request",
            Self::Order => "order",
            Self::Offer => "offer",
            Self::Promise => "promise",
            Self::Threat => "threat",
            Self::Refusal => "refusal",
            Self::Agreement => "agreement",
            Self::Denial => "denial",
            Self::Accusation => "accusation",
            Self::Apology => "apology",
            Self::Thanks => "thanks",
            Self::Greeting => "greeting",
            Self::Farewell => "farewell",
        }
    }
}

/// Words inside speech that call on the person spoken to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct AddressTerm {
    pub span: Span,
    /// The character addressed: the one the term names, or else the line's listener.
    pub character: Option<String>,
    /// Whether the term itself names `character`.
    pub named: bool,
}

/// What one line of dialogue does. A line with nothing to report is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct TurnEvidence {
    /// The [`DialogueLine::span`](crate::DialogueLine::span) of the line.
    pub utterance: Span,
    /// Absent for a plain statement and wherever the text gives no clear sign.
    pub act: Option<SpeechAct>,
    /// The word, phrase or punctuation that shows `act`.
    pub act_cue: Option<Span>,
    /// How the line is said, in the words of its tag: "whispered", "angrily", "in a low voice".
    pub manner: Vec<Span>,
    pub addressed: Vec<AddressTerm>,
}

/// Somebody physically there in a scene.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Presence {
    pub character: String,
    /// The first words that show it: a line spoken by or to them, a movement or an act.
    pub evidence: Span,
}

/// A run of paragraphs in one place and time.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Scene {
    pub span: Span,
    /// The words that move the story to this time.
    pub time: Option<Span>,
    /// The first place its narration names.
    pub place: Option<Span>,
    /// The character whose mind the narration follows, where one stands out.
    pub viewpoint: Option<String>,
    pub present: Vec<Presence>,
}

/// Whether somebody comes into a scene or goes out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum MovementKind {
    Enters,
    Leaves,
}

impl MovementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enters => "enters",
            Self::Leaves => "leaves",
        }
    }
}

/// Somebody comes into a scene or goes out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Movement {
    pub character: String,
    pub kind: MovementKind,
    pub trigger: Span,
    pub span: Span,
}

/// Narration that gives what a character thinks, without quotation marks.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Thought {
    pub character: String,
    /// The thought itself.
    pub span: Span,
    /// The verb that reports it ("wondered"). Absent when the narration speaks in the character's voice.
    pub cue: Option<Span>,
}

/// A feeling the text puts into words.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Feeling {
    pub character: String,
    /// A common noun: "fear", "anger", "delight".
    pub emotion: String,
    pub trigger: Span,
    pub toward: Option<String>,
    /// Somebody says so; otherwise the narration does.
    pub spoken: bool,
}

/// How a character stands to a fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum KnowledgeStep {
    Learns,
    Knows,
    Unaware,
    Hides,
}

impl KnowledgeStep {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Learns => "learns",
            Self::Knows => "knows",
            Self::Unaware => "unaware",
            Self::Hides => "hides",
        }
    }
}

/// A character learns, knows, lacks or hides a fact.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct KnowledgeChange {
    pub character: String,
    pub step: KnowledgeStep,
    pub cue: Span,
    /// The clause that states the fact.
    pub content: Span,
}

/// What a lasting quality concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum TraitKind {
    Age,
    Looks,
    Job,
    Wealth,
    Health,
    Character,
}

impl TraitKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Age => "age",
            Self::Looks => "looks",
            Self::Job => "job",
            Self::Wealth => "wealth",
            Self::Health => "health",
            Self::Character => "character",
        }
    }
}

/// A lasting quality of a character.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct CharacterTrait {
    pub character: String,
    pub kind: TraitKind,
    pub value: Span,
    /// Somebody says so; otherwise the narration does.
    pub spoken: bool,
}

/// What happens to a thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum PossessionKind {
    Has,
    Takes,
    Gives,
    Loses,
    Finds,
    Buys,
    Sells,
    Hides,
    Breaks,
}

impl PossessionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Has => "has",
            Self::Takes => "takes",
            Self::Gives => "gives",
            Self::Loses => "loses",
            Self::Finds => "finds",
            Self::Buys => "buys",
            Self::Sells => "sells",
            Self::Hides => "hides",
            Self::Breaks => "breaks",
        }
    }
}

/// A thing somebody has, gets or loses.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Possession {
    pub thing: Span,
    pub kind: PossessionKind,
    pub from: Option<String>,
    pub to: Option<String>,
    pub trigger: Span,
}

/// Why something said is not so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum UntruthKind {
    Lie,
    Pretence,
    Joke,
}

impl UntruthKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lie => "lie",
            Self::Pretence => "pretence",
            Self::Joke => "joke",
        }
    }
}

/// Something the text itself marks as untrue.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Untruth {
    pub character: String,
    pub kind: UntruthKind,
    /// The word that marks it: "lied", "pretended".
    pub cue: Span,
    /// What is said or pretended.
    pub content: Span,
}

/// Evidence about scenes and turns, read from the finished document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct Story {
    pub turns: Vec<TurnEvidence>,
    pub scenes: Vec<Scene>,
    pub movements: Vec<Movement>,
    pub thoughts: Vec<Thought>,
    pub feelings: Vec<Feeling>,
    pub knowledge: Vec<KnowledgeChange>,
    pub traits: Vec<CharacterTrait>,
    pub possessions: Vec<Possession>,
    pub untruths: Vec<Untruth>,
    pub voices: Vec<crate::VoiceEvidence>,
}

impl Story {
    /// Every span the evidence points at.
    pub fn spans(&self) -> impl Iterator<Item = Span> + '_ {
        let turns = self.turns.iter().flat_map(|t| {
            std::iter::once(t.utterance)
                .chain(t.act_cue)
                .chain(t.manner.iter().copied())
                .chain(t.addressed.iter().map(|a| a.span))
        });
        let scenes = self.scenes.iter().flat_map(|s| {
            std::iter::once(s.span)
                .chain(s.time)
                .chain(s.place)
                .chain(s.present.iter().map(|p| p.evidence))
        });
        turns
            .chain(scenes)
            .chain(self.movements.iter().flat_map(|m| [m.trigger, m.span]))
            .chain(
                self.thoughts
                    .iter()
                    .flat_map(|t| std::iter::once(t.span).chain(t.cue)),
            )
            .chain(self.feelings.iter().map(|f| f.trigger))
            .chain(self.knowledge.iter().flat_map(|k| [k.cue, k.content]))
            .chain(self.traits.iter().map(|t| t.value))
            .chain(self.possessions.iter().flat_map(|p| [p.thing, p.trigger]))
            .chain(self.untruths.iter().flat_map(|u| [u.cue, u.content]))
            .chain(self.voices.iter().flat_map(crate::VoiceEvidence::spans))
    }

    /// Heap bytes retained by the structured evidence, excluding the inline `Story` value.
    pub fn retained_bytes(&self) -> usize {
        fn storage<T>(items: &Vec<T>) -> usize {
            items.capacity() * std::mem::size_of::<T>()
        }
        fn optional(value: &Option<String>) -> usize {
            value.as_ref().map_or(0, String::capacity)
        }
        fn retained<T>(items: &Vec<T>, children: impl Fn(&T) -> usize) -> usize {
            storage(items) + items.iter().map(children).sum::<usize>()
        }
        retained(&self.turns, |turn| {
            storage(&turn.manner) + retained(&turn.addressed, |term| optional(&term.character))
        }) + retained(&self.scenes, |scene| {
            optional(&scene.viewpoint)
                + retained(&scene.present, |person| person.character.capacity())
        }) + retained(&self.movements, |movement| movement.character.capacity())
            + retained(&self.thoughts, |thought| thought.character.capacity())
            + retained(&self.feelings, |feeling| {
                feeling.character.capacity()
                    + feeling.emotion.capacity()
                    + optional(&feeling.toward)
            })
            + retained(&self.knowledge, |knowledge| knowledge.character.capacity())
            + retained(&self.traits, |item| item.character.capacity())
            + retained(&self.possessions, |item| {
                optional(&item.from) + optional(&item.to)
            })
            + retained(&self.untruths, |item| item.character.capacity())
            + retained(&self.voices, |voice| {
                storage(&voice.content)
                    + retained(&voice.roles, |role| {
                        use crate::VoiceResolution::*;
                        storage(&role.evidence)
                            + match &role.resolution {
                                Known { characters } => retained(characters, String::capacity),
                                Ambiguous { alternatives } => {
                                    retained(alternatives, |set| retained(set, String::capacity))
                                }
                                Unknown | Absent | NotApplicable => 0,
                            }
                    })
            })
    }
}
