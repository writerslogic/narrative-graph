use napi_derive::napi;

use super::offsets::Utf16Offsets;
use crate::{
    CharacterTrait, Feeling, KnowledgeChange, Movement, Possession, Presence, Scene, Story,
    Thought, Untruth,
};

/// Words inside speech that call on the person spoken to.
#[napi(object)]
pub struct NapiAddressTerm {
    pub span: Vec<u32>,
    pub character: Option<String>,
    /// Whether the term itself names `character`; otherwise it is the line's listener.
    pub named: bool,
}

/// What one line of dialogue does and how it is said.
#[napi(object)]
pub struct NapiTurnEvidence {
    /// The span of the dialogue line, in UTF-16 code units.
    pub utterance: Vec<u32>,
    /// "question", "request", "order", "offer", "promise", "threat", "refusal", "agreement", "denial",
    /// "accusation", "apology", "thanks", "greeting" or "farewell".
    pub act: Option<String>,
    pub act_cue: Option<Vec<u32>>,
    pub manner: Vec<Vec<u32>>,
    pub addressed: Vec<NapiAddressTerm>,
}

/// Somebody physically there in a scene.
#[napi(object)]
pub struct NapiPresence {
    pub character: String,
    /// The first words that show it: a line spoken, a movement or an act.
    pub evidence: Vec<u32>,
}

/// A run of paragraphs in one place and time.
#[napi(object)]
pub struct NapiScene {
    pub span: Vec<u32>,
    /// The words that move the story to this time.
    pub time: Option<Vec<u32>>,
    /// The first place its narration names.
    pub place: Option<Vec<u32>>,
    /// The character whose mind the narration follows, where one stands out.
    pub viewpoint: Option<String>,
    pub present: Vec<NapiPresence>,
}

/// Somebody comes into a scene or goes out of it.
#[napi(object)]
pub struct NapiMovement {
    pub character: String,
    /// "enters" or "leaves".
    pub kind: String,
    pub trigger: Vec<u32>,
    pub span: Vec<u32>,
}

/// Narration that gives what a character thinks, without quotation marks.
#[napi(object)]
pub struct NapiThought {
    pub character: String,
    /// The thought itself.
    pub span: Vec<u32>,
    /// The verb that reports it ("wondered"). Absent when the narration speaks in the character's voice.
    pub cue: Option<Vec<u32>>,
}

/// A feeling the text puts into words.
#[napi(object)]
pub struct NapiFeeling {
    pub character: String,
    /// A common noun: "fear", "anger", "delight".
    pub emotion: String,
    pub trigger: Vec<u32>,
    pub toward: Option<String>,
    /// Somebody says so; otherwise the narration does.
    pub spoken: bool,
}

/// A character learns, knows, lacks or hides a fact.
#[napi(object)]
pub struct NapiKnowledgeChange {
    pub character: String,
    /// "learns", "knows", "unaware" or "hides".
    pub step: String,
    pub cue: Vec<u32>,
    /// The clause that states the fact.
    pub content: Vec<u32>,
}

/// A lasting quality of a character.
#[napi(object)]
pub struct NapiCharacterTrait {
    pub character: String,
    /// "age", "looks", "job", "wealth", "health" or "character".
    pub kind: String,
    pub value: Vec<u32>,
    /// Somebody says so; otherwise the narration does.
    pub spoken: bool,
}

/// A thing somebody has, gets or loses.
#[napi(object)]
pub struct NapiPossession {
    pub thing: Vec<u32>,
    /// "has", "takes", "gives", "loses", "finds", "buys", "sells", "hides" or "breaks".
    pub kind: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub trigger: Vec<u32>,
}

/// Something the text itself marks as untrue.
#[napi(object)]
pub struct NapiUntruth {
    pub character: String,
    /// "lie", "pretence" or "joke".
    pub kind: String,
    /// The word that marks it: "lied", "pretended".
    pub cue: Vec<u32>,
    /// What is said or pretended.
    pub content: Vec<u32>,
}

/// What turns and scenes show beyond who speaks.
#[napi(object)]
pub struct NapiStory {
    pub turns: Vec<NapiTurnEvidence>,
    pub scenes: Vec<NapiScene>,
    pub movements: Vec<NapiMovement>,
    pub thoughts: Vec<NapiThought>,
    pub feelings: Vec<NapiFeeling>,
    pub knowledge: Vec<NapiKnowledgeChange>,
    pub traits: Vec<NapiCharacterTrait>,
    pub possessions: Vec<NapiPossession>,
    pub untruths: Vec<NapiUntruth>,
    #[napi(ts_type = "Array<import('./bindings/VoiceEvidence.js').VoiceEvidence>")]
    pub voices: Vec<serde_json::Value>,
}

pub(super) fn to_napi_story(story: Story, offsets: &Utf16Offsets) -> NapiStory {
    let Story {
        turns,
        scenes,
        movements,
        thoughts,
        feelings,
        knowledge,
        traits,
        possessions,
        untruths,
        voices,
    } = story;
    NapiStory {
        turns: turns
            .into_iter()
            .map(|t| NapiTurnEvidence {
                utterance: offsets.span(t.utterance),
                act: t.act.map(|act| act.as_str().into()),
                act_cue: t.act_cue.map(|cue| offsets.span(cue)),
                manner: t.manner.into_iter().map(|m| offsets.span(m)).collect(),
                addressed: t
                    .addressed
                    .into_iter()
                    .map(|a| NapiAddressTerm {
                        span: offsets.span(a.span),
                        character: a.character,
                        named: a.named,
                    })
                    .collect(),
            })
            .collect(),
        scenes: scenes
            .into_iter()
            .map(|item| scene(item, offsets))
            .collect(),
        movements: movements
            .into_iter()
            .map(|item| movement(item, offsets))
            .collect(),
        thoughts: thoughts
            .into_iter()
            .map(|item| thought(item, offsets))
            .collect(),
        feelings: feelings
            .into_iter()
            .map(|item| feeling(item, offsets))
            .collect(),
        knowledge: knowledge
            .into_iter()
            .map(|item| knowledge_change(item, offsets))
            .collect(),
        traits: traits
            .into_iter()
            .map(|item| character_trait(item, offsets))
            .collect(),
        possessions: possessions
            .into_iter()
            .map(|item| possession(item, offsets))
            .collect(),
        voices: voices
            .into_iter()
            .map(|mut voice| {
                voice.convert_spans(|span| offsets.pair(span).map(|unit| unit as usize));
                serde_json::to_value(voice).expect("voice evidence contains serializable fields")
            })
            .collect(),
        untruths: untruths
            .into_iter()
            .map(|item| untruth(item, offsets))
            .collect(),
    }
}

fn presence(item: Presence, offsets: &Utf16Offsets) -> NapiPresence {
    NapiPresence {
        character: item.character,
        evidence: offsets.span(item.evidence),
    }
}

fn scene(item: Scene, offsets: &Utf16Offsets) -> NapiScene {
    NapiScene {
        span: offsets.span(item.span),
        time: item.time.map(|span| offsets.span(span)),
        place: item.place.map(|span| offsets.span(span)),
        viewpoint: item.viewpoint,
        present: item
            .present
            .into_iter()
            .map(|p| presence(p, offsets))
            .collect(),
    }
}

fn movement(item: Movement, offsets: &Utf16Offsets) -> NapiMovement {
    NapiMovement {
        character: item.character,
        kind: item.kind.as_str().into(),
        trigger: offsets.span(item.trigger),
        span: offsets.span(item.span),
    }
}

fn thought(item: Thought, offsets: &Utf16Offsets) -> NapiThought {
    NapiThought {
        character: item.character,
        span: offsets.span(item.span),
        cue: item.cue.map(|span| offsets.span(span)),
    }
}

fn feeling(item: Feeling, offsets: &Utf16Offsets) -> NapiFeeling {
    NapiFeeling {
        character: item.character,
        emotion: item.emotion,
        trigger: offsets.span(item.trigger),
        toward: item.toward,
        spoken: item.spoken,
    }
}

fn knowledge_change(item: KnowledgeChange, offsets: &Utf16Offsets) -> NapiKnowledgeChange {
    NapiKnowledgeChange {
        character: item.character,
        step: item.step.as_str().into(),
        cue: offsets.span(item.cue),
        content: offsets.span(item.content),
    }
}

fn character_trait(item: CharacterTrait, offsets: &Utf16Offsets) -> NapiCharacterTrait {
    NapiCharacterTrait {
        character: item.character,
        kind: item.kind.as_str().into(),
        value: offsets.span(item.value),
        spoken: item.spoken,
    }
}

fn possession(item: Possession, offsets: &Utf16Offsets) -> NapiPossession {
    NapiPossession {
        thing: offsets.span(item.thing),
        kind: item.kind.as_str().into(),
        from: item.from,
        to: item.to,
        trigger: offsets.span(item.trigger),
    }
}

fn untruth(item: Untruth, offsets: &Utf16Offsets) -> NapiUntruth {
    NapiUntruth {
        character: item.character,
        kind: item.kind.as_str().into(),
        cue: offsets.span(item.cue),
        content: offsets.span(item.content),
    }
}
