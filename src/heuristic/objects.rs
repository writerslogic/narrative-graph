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

/// Copulas before a lock participle: "was locked", "had been bolted".
const COPULAS: &[&str] = &[
    "had been",
    "has been",
    "have been",
    "was",
    "were",
    "is",
    "are",
];
const NEGATED_COPULAS: &[&str] = &[
    "wasn't",
    "weren't",
    "isn't",
    "aren't",
    "wasn\u{2019}t",
    "weren\u{2019}t",
    "isn\u{2019}t",
    "aren\u{2019}t",
];
/// Words that may stand between the copula and the participle without
/// changing what it states: "was also bolted", "had been kept locked".
const STATE_WORDS: &[&str] = &[
    "again",
    "all",
    "already",
    "also",
    "always",
    "both",
    "carefully",
    "certainly",
    "clearly",
    "definitely",
    "evidently",
    "firmly",
    "kept",
    "left",
    "now",
    "obviously",
    "safely",
    "securely",
    "still",
    "then",
    "tightly",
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
    "had brought",
    "had delivered",
    "gave",
    "handed",
    "passed",
    "lent",
    "returned",
    "sent",
    "threw",
    "tossed",
    "slipped",
    "brought",
    "delivered",
];

/// Verbs whose subject gets the object from someone: "took the key from Elena".
const GETTING: &[&str] = &[
    "had taken",
    "had received",
    "had accepted",
    "had borrowed",
    "had stolen",
    "had snatched",
    "had got",
    "had obtained",
    "took",
    "received",
    "accepted",
    "borrowed",
    "stole",
    "snatched",
    "got",
    "obtained",
];

/// Passives whose subject gets the object: "Elena was given the key by Marco".
const RECEIVED: &[&str] = &[
    "had been given",
    "had been handed",
    "had been lent",
    "had been sent",
    "was given",
    "was handed",
    "was lent",
    "was sent",
    "were given",
    "were handed",
    "were sent",
];

/// Nouns English gives and takes without any object changing hands.
const NOT_OBJECTS: &[&str] = &[
    "account",
    "accounts",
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
    "description",
    "details",
    "embrace",
    "explanation",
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
    "history",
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
    "nudge",
    "opportunity",
    "order",
    "orders",
    "particulars",
    "pat",
    "permission",
    "pinch",
    "place",
    "pleasure",
    "poke",
    "promise",
    "push",
    "reply",
    "report",
    "rest",
    "ride",
    "salute",
    "satisfaction",
    "shake",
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
    "squeeze",
    "start",
    "strength",
    "summary",
    "support",
    "sympathy",
    "tap",
    "thanks",
    "thought",
    "time",
    "trouble",
    "turn",
    "version",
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
    "those", "some", "both", "several", "two", "three", "four", "five", "six",
];

/// Words after which a noun phrase is a complement, not a verb's object.
const PREPOSITIONS: &[&str] = &[
    "about", "across", "after", "against", "around", "at", "before", "behind", "beside", "by",
    "for", "from", "in", "inside", "into", "near", "of", "off", "on", "onto", "outside", "over",
    "round", "through", "to", "toward", "towards", "under", "upon", "with", "within", "without",
];

/// Adverbs a character and the verb may enclose: "Elena then locked".
const ADVERBS: &[&str] = &[
    "again", "also", "first", "just", "now", "once", "soon", "still", "then",
];

/// "-ly" words that hedge or deny what they qualify, so "Marco hardly gave"
/// and "Elena probably locked" state nothing.
const HEDGES: &[&str] = &[
    "allegedly",
    "apparently",
    "barely",
    "hardly",
    "likely",
    "nearly",
    "possibly",
    "presumably",
    "probably",
    "rarely",
    "scarcely",
    "seemingly",
    "supposedly",
    "unlikely",
];

/// Pronouns that never stand as a subject.
const NOT_SUBJECTS: &[&str] = &[
    "her", "him", "his", "its", "me", "my", "our", "their", "them", "us", "your",
];

/// Words that end a noun phrase.
const PHRASE_ENDS: &[&str] = &[
    "to", "from", "back", "and", "or", "but", "with", "in", "into", "on", "onto", "at", "for",
    "before", "after", "as", "then", "while", "when", "which", "that", "who", "across", "over",
    "under", "through", "without", "behind", "away", "up", "down", "out", "by", "upon", "toward",
    "towards", "beside", "near", "against", "around", "round", "off", "inside", "outside",
    "within",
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
    let eligible = |actor: &EntityCandidate| {
        person(actor)
            && pronoun_fits_phrase(text, actor, pack, true)
            && !opens_possessive(text, actor.end, pack)
            && genitive_head(text, actor.start, pack).is_none()
            && !conditioned_before(text, actor.start, pack)
    };
    // Each predicate with its subject: the character right before the verb,
    // or, for a verb coordinated by "and" or "then", the nearest character
    // before it that opens a clause ("Marco took the lamp and handed it").
    let mut predicates: Vec<(&EntityCandidate, usize)> = Vec::new();
    for actor in mentions.iter().filter(|m| eligible(m)) {
        let after = skip_space(text, actor.end);
        if after > actor.end {
            predicates.push((actor, past_adverb(text, after)));
        }
    }
    for (start, end) in all_words(text) {
        let word = &text[start..end];
        if word != "and" && word != "then" {
            continue;
        }
        let after = skip_space(text, end);
        let verb = past_adverb(text, after);
        if after == end || !opens_predicate(text, verb) {
            continue;
        }
        let subject = mentions
            .iter()
            .rev()
            .find(|m| m.end <= start && opens_clause(text, m, pack));
        if let Some(actor) = subject.filter(|m| eligible(m)) {
            predicates.push((actor, verb));
        }
    }
    for (actor, verb_start) in predicates {
        let later = || mentions.iter().filter(move |m| m.start >= verb_start);
        // A character the phrase ends with: "to Marco", "from her".
        let mention_at = |at: usize| {
            later().find(|m| {
                m.start == at
                    && m.normalized != actor.normalized
                    && person(m)
                    && !opens_possessive(text, m.end, pack)
                    && pronoun_fits_phrase(text, m, pack, false)
            })
        };
        // The thing that changes hands, never a character: "brought the
        // doctor to her" moves no object.
        let thing = |at: usize| {
            object_at(text, at, &[], NOT_OBJECTS)
                .map(|object| {
                    let end = object.end;
                    (object, end)
                })
                .or_else(|| referent(text, at, &[], NOT_OBJECTS))
                .filter(|(object, _)| {
                    !scope.quotes.inside(object.start)
                        && !mentions
                            .iter()
                            .any(|m| m.start >= object.start && m.end <= object.end && person(m))
                })
        };
        let mut transfer = |giver: &EntityCandidate,
                            receiver: &EntityCandidate,
                            object: Phrase,
                            end: usize,
                            verb_end: usize| {
            if narrated(actor.start, end) {
                evidence.transfers.push(TransferEvidence {
                    giver: giver.normalized.clone(),
                    receiver: receiver.normalized.clone(),
                    object: object.words,
                    object_span: span([object.start, object.end]),
                    span: span([actor.start.min(object.start), end]),
                    trigger: span([verb_start, verb_end]),
                });
            }
        };
        if let Some((state, verb_end)) = phrase_at(text, verb_start, LOCK_VERBS) {
            let at = word_after(text, verb_end, "up").unwrap_or(verb_end);
            let object = object_at(text, at, LOCKABLE, &[])
                .map(|object| {
                    let end = object.end;
                    (object, end)
                })
                .or_else(|| referent(text, at, LOCKABLE, &[]));
            if let Some((object, end)) = object {
                if !scope.quotes.inside(object.start) && narrated(actor.start, end) {
                    evidence.locks.push(LockEvidence {
                        state,
                        actor: Some(actor.normalized.clone()),
                        object: object.words,
                        object_span: span([object.start, object.end]),
                        span: span([actor.start.min(object.start), end]),
                        trigger: span([verb_start, verb_end]),
                    });
                }
            }
            continue;
        }
        if let Some(verb_end) = verb_at(text, verb_start, RECEIVED) {
            // "Elena was given the key by Marco".
            if let Some((object, end)) = thing(verb_end) {
                if let Some(giver) =
                    word_after(text, end, "by").and_then(|at| mention_at(skip_space(text, at)))
                {
                    transfer(giver, actor, object, giver.end, verb_end);
                }
            }
            continue;
        }
        if let Some(verb_end) = verb_at(text, verb_start, GIVING) {
            let after = skip_space(text, verb_end);
            // "gave Marco the key": the receiver, then the object.
            let first = later().find(|m| {
                m.start == after
                    && m.normalized != actor.normalized
                    && person(m)
                    && !opens_possessive(text, m.end, pack)
                    && (!m.pronoun || OBJECT_PRONOUNS.contains(&m.text.to_lowercase().as_str()))
            });
            if let Some(receiver) = first {
                if let Some(object) = object_at(text, receiver.end, &[], NOT_OBJECTS) {
                    let end = object.end;
                    transfer(actor, receiver, object, end, verb_end);
                    continue;
                }
            }
            // "gave the key to Marco", "handed the letter back to Nora",
            // "passed it over to her".
            if let Some((object, end)) = thing(verb_end) {
                let to = ["back", "over"]
                    .iter()
                    .find_map(|word| word_after(text, end, word))
                    .unwrap_or(end);
                if let Some(receiver) =
                    word_after(text, to, "to").and_then(|at| mention_at(skip_space(text, at)))
                {
                    transfer(actor, receiver, object, receiver.end, verb_end);
                }
            }
            continue;
        }
        if let Some(verb_end) = verb_at(text, verb_start, GETTING) {
            let Some((object, end)) = thing(verb_end) else {
                continue;
            };
            let from = word_after(text, end, "back").unwrap_or(end);
            if let Some(giver) =
                word_after(text, from, "from").and_then(|at| mention_at(skip_space(text, at)))
            {
                transfer(giver, actor, object, giver.end, verb_end);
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
        let Some((state, end)) = lock_state_at(text, at) else {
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

/// Whether a verb this module reads opens at `at`.
fn opens_predicate(text: &str, at: usize) -> bool {
    phrase_at(text, at, LOCK_VERBS).is_some()
        || [RECEIVED, GIVING, GETTING]
            .iter()
            .any(|verbs| verb_at(text, at, verbs).is_some())
}

/// Whether `m` opens a clause, and so can be its subject: it starts the
/// sentence or follows punctuation or a conjunction, and is no object or
/// possessive pronoun.
fn opens_clause(text: &str, m: &EntityCandidate, pack: &LanguagePack) -> bool {
    if m.pronoun && NOT_SUBJECTS.contains(&m.text.to_lowercase().as_str()) {
        return false;
    }
    let before = text[..m.start].trim_end();
    let previous = before
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    before.is_empty()
        || before.ends_with([',', ';', ':', '\u{2014}', '\u{2013}'])
        || pack
            .clause_openers
            .iter()
            .any(|w| previous.eq_ignore_ascii_case(w) && before.ends_with(previous))
}

/// Past one adverb at `at`: "quietly handed", "then locked". A hedge is no
/// adverb here, so the verb it qualifies is never reached.
fn past_adverb(text: &str, at: usize) -> usize {
    let Some(&(start, end)) = words_after(text, at, 1).first() else {
        return at;
    };
    let word = &text[start..end];
    let adverb = start == at
        && word.chars().all(char::is_lowercase)
        && !HEDGES.contains(&word)
        && (ADVERBS.contains(&word) || (word.len() > 4 && word.ends_with("ly")));
    let next = skip_space(text, end);
    if adverb && next > end {
        next
    } else {
        at
    }
}

/// A lock state stated at `at` by a copula and participle, with its end:
/// "was locked", "had been kept locked", "was also locked or bolted", "was
/// not locked". A hedge between them ("was apparently locked") states nothing.
fn lock_state_at(text: &str, at: usize) -> Option<(LockState, usize)> {
    let (mut negated, mut end) = match verb_at(text, at, NEGATED_COPULAS) {
        Some(end) => (true, end),
        None => (false, verb_at(text, at, COPULAS)?),
    };
    if let Some(not) = word_after(text, end, "not") {
        if negated {
            return None;
        }
        (negated, end) = (true, not);
    }
    for _ in 0..2 {
        match STATE_WORDS
            .iter()
            .find_map(|word| word_after(text, end, word))
        {
            Some(next) => end = next,
            None => break,
        }
    }
    let participle = |at: usize| {
        let &(start, end) = words_after(text, at, 1).first()?;
        let state = match text[start..end].to_lowercase().as_str() {
            "locked" | "bolted" | "padlocked" => LockState::Locked,
            "unlocked" | "unbolted" => LockState::Unlocked,
            _ => return None,
        };
        (start > at).then_some((state, end))
    };
    let (state, mut end) = participle(end)?;
    let state = match (state, negated) {
        (state, false) => state,
        (LockState::Locked, true) => LockState::Unlocked,
        (LockState::Unlocked, true) => return None,
    };
    if let Some((LockState::Locked, next)) = ["or", "and"]
        .iter()
        .find_map(|word| word_after(text, end, word))
        .and_then(participle)
    {
        if state == LockState::Locked {
            end = next;
        }
    }
    Some((state, word_after(text, end, "up").unwrap_or(end)))
}

/// "it" or "them" after `at`, with the noun phrase it stands for and the
/// pronoun's end: the nearest earlier phrase in the sentence that agrees in
/// number and is no preposition's complement ("took the lamp from the table
/// and handed it").
fn referent(text: &str, at: usize, heads: &[&str], refused: &[&str]) -> Option<(Phrase, usize)> {
    let &(start, end) = words_after(text, at, 1).first()?;
    let plural = match &text[start..end] {
        "it" => false,
        "them" => true,
        _ => return None,
    };
    if start == at {
        return None;
    }
    let words = all_words(&text[..start]);
    words.iter().enumerate().rev().find_map(|(i, &(s, e))| {
        if !is_determiner(&text[s..e]) {
            return None;
        }
        if let Some(&(ps, pe)) = i.checked_sub(1).map(|j| &words[j]) {
            if PREPOSITIONS
                .iter()
                .any(|p| text[ps..pe].eq_ignore_ascii_case(p))
            {
                return None;
            }
        }
        let phrase = object_at(text, s, heads, refused).filter(|p| p.end <= start)?;
        let head = phrase.words.rsplit(' ').next().unwrap_or("");
        (is_plural(head) == plural).then_some((phrase, end))
    })
}

fn is_plural(noun: &str) -> bool {
    noun.ends_with('s') && !noun.ends_with("ss")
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
    (text
        .get(at..end)
        .is_some_and(|s| s.eq_ignore_ascii_case(phrase))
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

/// Every word of `text`, with its byte range.
fn all_words(text: &str) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (is_word_char(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                words.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        words.push((s, text.len()));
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
    let mut before_of = "";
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
            before_of = head;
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
    // "an account of the trip" is an account whatever it is of.
    ((heads.is_empty() || heads.contains(&head))
        && !refused.contains(&head)
        && !refused.contains(&before_of))
    .then(|| phrase(text, start, det_end, end))
}

/// The lockable noun phrase ending before `at`: a determiner and up to three
/// lowercase words. A phrase that is the complement of "of" stands for the
/// phrase before it: "the door of the study was locked" is about the door.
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
    if previous.eq_ignore_ascii_case("of") {
        let of = text[..start].trim_end().len() - previous.len();
        return object_before(text, of);
    }
    (is_determiner(&text[start..det_end])
        && !nouns
            .iter()
            .any(|&(s, _)| text[s..].starts_with(char::is_uppercase))
        && LOCKABLE.contains(&text[head_start..head_end].to_lowercase().as_str()))
    .then(|| phrase(text, start, det_end, end))
}
