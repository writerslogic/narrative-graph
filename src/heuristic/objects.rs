//! Lock and possession evidence: a thing locked or unlocked, and an object
//! passing from one character to another.
//!
//! IMPORTANT: every pattern reads only narration, with each word adjacent to
//! the next, so "did not lock", "never gave" and a character's quoted claim
//! state nothing here. The lists are closed: a lock needs a lockable noun, and
//! a transfer refuses the gestures and abstractions English gives and takes
//! ("gave him a look", "took comfort from her").

use super::coreference::genitive_head;
use super::entities::EntityCandidate;
use super::kinds::classify;
use super::pack::{LanguagePack, Slot};
use super::relations::{
    conditioned_before, ends_in_question, opens_possessive, pronoun_fits_phrase, Scope,
};
use crate::types::{LockEvidence, LockState, TransferEvidence};

/// Verbs whose subject locks or unlocks the object after them.
const LOCK_VERBS: &[(&str, LockState)] = &[
    ("had unlocked", LockState::Unlocked),
    ("had unbolted", LockState::Unlocked),
    ("unlocked", LockState::Unlocked),
    ("unbolted", LockState::Unlocked),
    ("had locked", LockState::Locked),
    ("had bolted", LockState::Locked),
    ("had padlocked", LockState::Locked),
    ("locked", LockState::Locked),
    ("bolted", LockState::Locked),
    ("padlocked", LockState::Locked),
];

/// A copula and participle stating the state of the noun phrase before them.
const LOCK_STATES: &[(&str, LockState)] = &[
    ("was not locked", LockState::Unlocked),
    ("were not locked", LockState::Unlocked),
    ("wasn't locked", LockState::Unlocked),
    ("weren't locked", LockState::Unlocked),
    ("wasn\u{2019}t locked", LockState::Unlocked),
    ("weren\u{2019}t locked", LockState::Unlocked),
    ("was unlocked", LockState::Unlocked),
    ("were unlocked", LockState::Unlocked),
    ("is unlocked", LockState::Unlocked),
    ("are unlocked", LockState::Unlocked),
    ("had been unlocked", LockState::Unlocked),
    ("was unbolted", LockState::Unlocked),
    ("was locked", LockState::Locked),
    ("were locked", LockState::Locked),
    ("is locked", LockState::Locked),
    ("are locked", LockState::Locked),
    ("had been locked", LockState::Locked),
    ("was bolted", LockState::Locked),
    ("were bolted", LockState::Locked),
    ("was padlocked", LockState::Locked),
];

/// Nouns a lock statement can be about.
const LOCKABLE: &[&str] = &[
    "attic",
    "bedroom",
    "box",
    "briefcase",
    "bureau",
    "cabin",
    "cabinet",
    "cage",
    "car",
    "case",
    "casket",
    "cell",
    "cellar",
    "chest",
    "closet",
    "coffer",
    "compartment",
    "cupboard",
    "desk",
    "diary",
    "door",
    "doors",
    "drawer",
    "drawers",
    "flat",
    "garage",
    "gate",
    "gates",
    "hatch",
    "house",
    "library",
    "lid",
    "locker",
    "office",
    "padlock",
    "portmanteau",
    "room",
    "safe",
    "shed",
    "shop",
    "shutters",
    "strongbox",
    "study",
    "suitcase",
    "trunk",
    "vault",
    "wardrobe",
    "window",
    "windows",
];

/// Verbs whose subject hands the object to someone: "gave Marco the key",
/// "gave the key to Marco".
const GIVING: &[&str] = &[
    "had given",
    "had handed",
    "had passed",
    "had lent",
    "had returned",
    "had sent",
    "had thrown",
    "had tossed",
    "had slipped",
    "gave",
    "handed",
    "passed",
    "lent",
    "returned",
    "sent",
    "threw",
    "tossed",
    "slipped",
];

/// Verbs whose subject gets the object from someone: "took the key from Elena".
const GETTING: &[&str] = &[
    "had taken",
    "had received",
    "had accepted",
    "had borrowed",
    "had stolen",
    "had snatched",
    "took",
    "received",
    "accepted",
    "borrowed",
    "stole",
    "snatched",
];

/// Nouns English gives and takes without any object changing hands.
const NOT_OBJECTS: &[&str] = &[
    "advice",
    "answer",
    "apology",
    "arm",
    "arms",
    "attention",
    "blessing",
    "blow",
    "bow",
    "break",
    "call",
    "chance",
    "cheek",
    "choice",
    "comfort",
    "command",
    "compliment",
    "consent",
    "courage",
    "credit",
    "embrace",
    "eye",
    "eyes",
    "face",
    "feeling",
    "finger",
    "fingers",
    "frown",
    "glance",
    "grin",
    "hand",
    "hands",
    "head",
    "help",
    "hint",
    "hope",
    "hug",
    "idea",
    "impression",
    "information",
    "instructions",
    "kick",
    "kiss",
    "laugh",
    "leave",
    "lesson",
    "lift",
    "lips",
    "look",
    "message",
    "mind",
    "moment",
    "news",
    "nod",
    "notice",
    "opportunity",
    "order",
    "orders",
    "pat",
    "permission",
    "place",
    "pleasure",
    "promise",
    "push",
    "reply",
    "rest",
    "ride",
    "salute",
    "satisfaction",
    "shock",
    "shoulder",
    "shove",
    "shrug",
    "sigh",
    "sign",
    "signal",
    "slap",
    "slip",
    "smile",
    "start",
    "strength",
    "support",
    "sympathy",
    "thanks",
    "thought",
    "time",
    "trouble",
    "turn",
    "visit",
    "warning",
    "wave",
    "way",
    "welcome",
    "wink",
    "word",
    "words",
];

const DETERMINERS: &[&str] = &[
    "a", "an", "the", "his", "her", "their", "my", "your", "our", "its", "this", "that", "these",
    "those", "some",
];

/// Words that end a noun phrase.
const PHRASE_ENDS: &[&str] = &[
    "to", "from", "back", "and", "or", "but", "with", "in", "into", "on", "onto", "at", "for",
    "before", "after", "as", "then", "while", "when", "which", "that", "who", "across", "over",
    "under", "through", "without", "behind", "away", "up", "down", "out",
];

const OBJECT_PRONOUNS: &[&str] = &["him", "her", "them", "me", "us"];

pub(super) struct Evidence {
    pub locks: Vec<LockEvidence>,
    pub transfers: Vec<TransferEvidence>,
}

pub(super) fn extract(
    text: &str,
    offset: usize,
    mentions: &[EntityCandidate],
    pack: &LanguagePack,
    scope: &Scope<'_>,
) -> Evidence {
    let mut evidence = Evidence {
        locks: Vec::new(),
        transfers: Vec::new(),
    };
    let person = |m: &EntityCandidate| Slot::Person.admits(classify(text, m, scope.register, pack));
    let narrated = |start: usize, end: usize| {
        !scope.quotes.inside(start)
            && scope.quotes.contains_span(text, start, end)
            && !ends_in_question(text, end)
    };
    let span = |[start, end]: [usize; 2]| [offset + start, offset + end];
    for (i, actor) in mentions.iter().enumerate() {
        if !person(actor)
            || !pronoun_fits_phrase(text, actor, pack, true)
            || opens_possessive(text, actor.end, pack)
            || genitive_head(text, actor.start, pack).is_some()
            || conditioned_before(text, actor.start, pack)
        {
            continue;
        }
        let verb_start = skip_space(text, actor.end);
        if verb_start == actor.end {
            continue;
        }
        let later = &mentions[i + 1..];
        // A character the phrase ends with: "to Marco", "from her".
        let mention_at = |at: usize| {
            later.iter().find(|m| {
                m.start == at
                    && m.normalized != actor.normalized
                    && person(m)
                    && !opens_possessive(text, m.end, pack)
                    && pronoun_fits_phrase(text, m, pack, false)
            })
        };
        if let Some((state, verb_end)) = phrase_at(text, verb_start, LOCK_VERBS) {
            let at = word_after(text, verb_end, "up").unwrap_or(verb_end);
            if let Some(object) = object_at(text, at, LOCKABLE, &[]) {
                if narrated(actor.start, object.end) {
                    evidence.locks.push(LockEvidence {
                        state,
                        actor: Some(actor.normalized.clone()),
                        object: object.words,
                        object_span: span([object.start, object.end]),
                        span: span([actor.start, object.end]),
                        trigger: span([verb_start, verb_end]),
                    });
                }
            }
            continue;
        }
        if let Some(verb_end) = verb_at(text, verb_start, GIVING) {
            let after = skip_space(text, verb_end);
            // "gave Marco the key": the receiver, then the object.
            let first = later.iter().find(|m| {
                m.start == after
                    && m.normalized != actor.normalized
                    && person(m)
                    && !opens_possessive(text, m.end, pack)
                    && (!m.pronoun || OBJECT_PRONOUNS.contains(&m.text.to_lowercase().as_str()))
            });
            if let Some(receiver) = first {
                if let Some(object) = object_at(text, receiver.end, &[], NOT_OBJECTS) {
                    if narrated(actor.start, object.end) {
                        evidence.transfers.push(TransferEvidence {
                            giver: actor.normalized.clone(),
                            receiver: receiver.normalized.clone(),
                            object: object.words,
                            object_span: span([object.start, object.end]),
                            span: span([actor.start, object.end]),
                            trigger: span([verb_start, verb_end]),
                        });
                    }
                    continue;
                }
            }
            // "gave the key to Marco", "handed the letter back to Nora".
            if let Some(object) = object_at(text, verb_end, &[], NOT_OBJECTS) {
                let to = word_after(text, object.end, "back").unwrap_or(object.end);
                if let Some(receiver) =
                    word_after(text, to, "to").and_then(|at| mention_at(skip_space(text, at)))
                {
                    if narrated(actor.start, receiver.end) {
                        evidence.transfers.push(TransferEvidence {
                            giver: actor.normalized.clone(),
                            receiver: receiver.normalized.clone(),
                            object: object.words,
                            object_span: span([object.start, object.end]),
                            span: span([actor.start, receiver.end]),
                            trigger: span([verb_start, verb_end]),
                        });
                    }
                }
            }
            continue;
        }
        if let Some(verb_end) = verb_at(text, verb_start, GETTING) {
            let Some(object) = object_at(text, verb_end, &[], NOT_OBJECTS) else {
                continue;
            };
            let from = word_after(text, object.end, "back").unwrap_or(object.end);
            if let Some(giver) =
                word_after(text, from, "from").and_then(|at| mention_at(skip_space(text, at)))
            {
                if narrated(actor.start, giver.end) {
                    evidence.transfers.push(TransferEvidence {
                        giver: giver.normalized.clone(),
                        receiver: actor.normalized.clone(),
                        object: object.words,
                        object_span: span([object.start, object.end]),
                        span: span([actor.start, giver.end]),
                        trigger: span([verb_start, verb_end]),
                    });
                }
            }
        }
    }
    evidence
        .locks
        .extend(stated_locks(text, offset, mentions, pack, scope, &narrated));
    evidence.locks.sort_by_key(|lock| lock.span);
    evidence
}

/// "The door was locked", "the drawer was not locked by Nora".
fn stated_locks(
    text: &str,
    offset: usize,
    mentions: &[EntityCandidate],
    pack: &LanguagePack,
    scope: &Scope<'_>,
    narrated: &dyn Fn(usize, usize) -> bool,
) -> Vec<LockEvidence> {
    let mut locks = Vec::new();
    for (at, c) in text.char_indices() {
        if !matches!(c, 'w' | 'W' | 'i' | 'I' | 'a' | 'A' | 'h' | 'H')
            || text[..at].ends_with(char::is_alphanumeric)
        {
            continue;
        }
        let Some((state, end)) = phrase_at(text, at, LOCK_STATES) else {
            continue;
        };
        let Some(object) = object_before(text, at) else {
            continue;
        };
        if conditioned_before(text, object.start, pack) {
            continue;
        }
        let actor = word_after(text, end, "by").and_then(|by| {
            let by = skip_space(text, by);
            mentions.iter().find(|m| {
                m.start == by
                    && Slot::Person.admits(classify(text, m, scope.register, pack))
                    && pronoun_fits_phrase(text, m, pack, false)
            })
        });
        let last = actor.map_or(end, |m| m.end);
        if !narrated(object.start, last) {
            continue;
        }
        locks.push(LockEvidence {
            state,
            actor: actor.map(|m| m.normalized.clone()),
            object: object.words,
            object_span: [offset + object.start, offset + object.end],
            span: [offset + object.start, offset + last],
            trigger: [offset + at, offset + end],
        });
    }
    locks
}

struct Phrase {
    start: usize,
    end: usize,
    /// The words after the determiner, lowercased.
    words: String,
}

fn skip_space(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start().len()
}

/// The end of `phrase` when `text` spells it at `at` as whole words,
/// ignoring ASCII case.
fn spelled(text: &str, at: usize, phrase: &str) -> Option<usize> {
    let end = at + phrase.len();
    (text.get(at..end).is_some_and(|s| s.eq_ignore_ascii_case(phrase))
        && !text[end..].starts_with(char::is_alphanumeric))
    .then_some(end)
}

/// The first phrase of `phrases` spelled at `at`, with its value and end.
fn phrase_at<T: Copy>(text: &str, at: usize, phrases: &[(&str, T)]) -> Option<(T, usize)> {
    phrases
        .iter()
        .find_map(|&(phrase, value)| spelled(text, at, phrase).map(|end| (value, end)))
}

/// The end of the first of `phrases` spelled at `at`.
fn verb_at(text: &str, at: usize, phrases: &[&str]) -> Option<usize> {
    phrases.iter().find_map(|phrase| spelled(text, at, phrase))
}

/// The end of `word` when it is the next word after `at`, past whitespace.
fn word_after(text: &str, at: usize, word: &str) -> Option<usize> {
    let start = skip_space(text, at);
    (start > at).then(|| spelled(text, start, word)).flatten()
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c == '-' || c == '\'' || c == '\u{2019}'
}

/// The words after `at` separated only by whitespace, at most `limit` of them.
fn words_after(text: &str, mut at: usize, limit: usize) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    while words.len() < limit {
        let start = skip_space(text, at);
        if start == at && !words.is_empty() {
            break;
        }
        let len = text[start..]
            .find(|c: char| !is_word_char(c))
            .unwrap_or(text.len() - start);
        if len == 0 {
            break;
        }
        words.push((start, start + len));
        at = start + len;
    }
    words
}

fn is_determiner(word: &str) -> bool {
    DETERMINERS.iter().any(|d| word.eq_ignore_ascii_case(d))
}

fn phrase(text: &str, start: usize, det_end: usize, end: usize) -> Phrase {
    Phrase {
        start,
        end,
        words: text[det_end..end]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    }
}

/// The noun phrase opening at `at` with a determiner: lowercase words up to a
/// phrase boundary, optionally continued by "of" and a second phrase ("a
/// bunch of flowers"). Its last word is in `heads` when that is non-empty and
/// never in `refused`.
fn object_at(text: &str, at: usize, heads: &[&str], refused: &[&str]) -> Option<Phrase> {
    let words = words_after(text, at, 8);
    let (&(start, det_end), rest) = words.split_first()?;
    if !is_determiner(&text[start..det_end]) {
        return None;
    }
    let (mut end, mut head) = (None, "");
    let (mut seen_of, mut after_of) = (false, false);
    for &(word_start, word_end) in rest {
        let word = &text[word_start..word_end];
        if word.starts_with(char::is_uppercase) || PHRASE_ENDS.contains(&word) {
            break;
        }
        if word == "of" {
            if seen_of || end.is_none() {
                break;
            }
            (seen_of, after_of) = (true, true);
            continue;
        }
        if is_determiner(word) {
            if !after_of {
                break;
            }
            after_of = false;
            continue;
        }
        after_of = false;
        (end, head) = (Some(word_end), word);
    }
    let end = end?;
    ((heads.is_empty() || heads.contains(&head)) && !refused.contains(&head))
        .then(|| phrase(text, start, det_end, end))
}

/// The lockable noun phrase ending before `at`: a determiner and up to three
/// lowercase words, and not the complement of "of" ("the door of the study
/// was locked" is about the door).
fn object_before(text: &str, at: usize) -> Option<Phrase> {
    let end = text[..at].trim_end().len();
    if end == at {
        return None;
    }
    let mut words = Vec::new();
    let mut cursor = end;
    while words.len() < 4 {
        let start = text[..cursor]
            .char_indices()
            .rev()
            .take_while(|&(_, c)| is_word_char(c))
            .last()
            .map_or(cursor, |(i, _)| i);
        if start == cursor {
            break;
        }
        words.push((start, cursor));
        if is_determiner(&text[start..cursor]) {
            break;
        }
        let before = text[..start].trim_end().len();
        if before == start {
            break;
        }
        cursor = before;
    }
    let (&(start, det_end), nouns) = words.split_last()?;
    let &(head_start, head_end) = nouns.first()?;
    let previous = text[..start]
        .trim_end()
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    (is_determiner(&text[start..det_end])
        && !nouns
            .iter()
            .any(|&(s, _)| text[s..].starts_with(char::is_uppercase))
        && !previous.eq_ignore_ascii_case("of")
        && LOCKABLE.contains(&text[head_start..head_end].to_lowercase().as_str()))
    .then(|| phrase(text, start, det_end, end))
}
