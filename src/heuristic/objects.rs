use super::coreference::genitive_head;
use super::entities::EntityCandidate;
use super::kinds::classify;
use super::pack::{LanguagePack, Slot};
use super::relations::{
    conditioned_before, ends_in_question, opens_possessive, pronoun_fits_phrase, Scope,
};
use crate::types::{LockEvidence, LockState, TransferEvidence};
use std::cell::RefCell;
use std::collections::BTreeSet;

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

const PREPOSITIONS: &[&str] = &[
    "about", "across", "after", "against", "around", "at", "before", "behind", "beside", "by",
    "for", "from", "in", "inside", "into", "near", "of", "off", "on", "onto", "outside", "over",
    "round", "through", "to", "toward", "towards", "under", "upon", "with", "within", "without",
];

const ADVERBS: &[&str] = &[
    "again", "also", "first", "just", "now", "once", "soon", "still", "then",
];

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

const NOT_SUBJECTS: &[&str] = &[
    "her", "him", "his", "its", "me", "my", "our", "their", "them", "us", "your",
];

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
    let index = MentionIndex::new(mentions);
    let anaphora = Anaphora::new(text);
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
        let subject = index
            .ending_by(start)
            .iter()
            .rev()
            .find(|m| m.end <= start && opens_clause(text, m, pack));
        if let Some(actor) = subject.filter(|m| eligible(m)) {
            predicates.push((actor, verb));
        }
    }
    // A subject before "then" or "and" reaches the same verb from both loops above.
    let mut seen = BTreeSet::new();
    predicates.retain(|&(actor, verb_start)| seen.insert((actor.start, actor.end, verb_start)));
    for (actor, verb_start) in predicates {
        let mention_at = |at: usize| {
            index.starting_at(verb_start, at).find(|m| {
                m.normalized != actor.normalized
                    && person(m)
                    && !opens_possessive(text, m.end, pack)
                    && pronoun_fits_phrase(text, m, pack, false)
            })
        };
        let thing = |at: usize| {
            object_at(text, at, &[], NOT_OBJECTS)
                .map(|object| {
                    let end = object.end;
                    (object, end)
                })
                .or_else(|| anaphora.referent(at, &[], NOT_OBJECTS))
                .filter(|(object, _)| {
                    !scope.quotes.inside(object.start)
                        && !index.within(object.start, object.end).any(&person)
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
                .or_else(|| anaphora.referent(at, LOCKABLE, &[]));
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
            let first = index.starting_at(verb_start, after).find(|m| {
                m.normalized != actor.normalized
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

fn opens_predicate(text: &str, at: usize) -> bool {
    phrase_at(text, at, LOCK_VERBS).is_some()
        || [RECEIVED, GIVING, GETTING]
            .iter()
            .any(|verbs| verb_at(text, at, verbs).is_some())
}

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

/// Position lookups over a sentence's mentions. Lookups search by position only when the slice is
/// ordered by start with no inverted span; any other slice keeps the exhaustive scan.
struct MentionIndex<'a> {
    all: &'a [EntityCandidate],
    ordered: bool,
}

impl<'a> MentionIndex<'a> {
    fn new(all: &'a [EntityCandidate]) -> Self {
        let ordered = all.iter().all(|m| m.start <= m.end)
            && all.windows(2).all(|w| w[0].start <= w[1].start);
        Self { all, ordered }
    }

    /// A superset, in order, of the mentions that end at or before `at`.
    fn ending_by(&self, at: usize) -> &'a [EntityCandidate] {
        if self.ordered {
            &self.all[..self.all.partition_point(|m| m.start <= at)]
        } else {
            self.all
        }
    }

    /// Mentions beginning exactly at `at`, provided `at` is not before `floor`.
    fn starting_at(&self, floor: usize, at: usize) -> impl Iterator<Item = &'a EntityCandidate> {
        let ordered = self.ordered;
        let from = if ordered {
            self.all.partition_point(|m| m.start < at)
        } else {
            0
        };
        self.all[from..]
            .iter()
            .take_while(move |m| !ordered || m.start == at)
            .filter(move |m| at >= floor && m.start == at)
    }

    /// Mentions lying wholly inside `[start, end]`.
    fn within(&self, start: usize, end: usize) -> impl Iterator<Item = &'a EntityCandidate> {
        let ordered = self.ordered;
        let from = if ordered {
            self.all.partition_point(|m| m.start < start)
        } else {
            0
        };
        self.all[from..]
            .iter()
            .take_while(move |m| !ordered || m.start <= end)
            .filter(move |m| m.start >= start && m.end <= end)
    }
}

/// A determiner that opens a noun phrase, with the phrase it opens.
struct Opener {
    word: usize,
    phrase: Phrase,
}

struct Openers {
    heads: &'static [&'static str],
    refused: &'static [&'static str],
    /// Indexed by whether the phrase head is plural, ordered by word position.
    by_number: [Vec<Opener>; 2],
}

/// The words of one sentence and, per kind of lookup, the noun phrases its determiners open.
struct Anaphora<'t> {
    text: &'t str,
    words: Vec<(usize, usize)>,
    openers: RefCell<Vec<Openers>>,
}

impl<'t> Anaphora<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            words: all_words(text),
            openers: RefCell::new(Vec::new()),
        }
    }

    fn build(&self, heads: &'static [&'static str], refused: &'static [&'static str]) -> Openers {
        let text = self.text;
        let mut by_number = [Vec::new(), Vec::new()];
        for (word, &(s, e)) in self.words.iter().enumerate() {
            if !is_determiner(&text[s..e]) {
                continue;
            }
            if let Some(&(ps, pe)) = word.checked_sub(1).map(|j| &self.words[j]) {
                if PREPOSITIONS
                    .iter()
                    .any(|p| text[ps..pe].eq_ignore_ascii_case(p))
                {
                    continue;
                }
            }
            let Some(phrase) = object_at(text, s, heads, refused) else {
                continue;
            };
            let head = phrase.words.rsplit(' ').next().unwrap_or("");
            by_number[usize::from(is_plural(head))].push(Opener { word, phrase });
        }
        Openers {
            heads,
            refused,
            by_number,
        }
    }

    // An anaphoric object needs a preceding source noun phrase to establish what changed hands.
    fn referent(
        &self,
        at: usize,
        heads: &'static [&'static str],
        refused: &'static [&'static str],
    ) -> Option<(Phrase, usize)> {
        let text = self.text;
        let &(start, end) = words_after(text, at, 1).first()?;
        let plural = match &text[start..end] {
            "it" => false,
            "them" => true,
            _ => return None,
        };
        if start == at {
            return None;
        }
        let mut cache = self.openers.borrow_mut();
        let position = match cache
            .iter()
            .position(|o| o.heads == heads && o.refused == refused)
        {
            Some(position) => position,
            None => {
                cache.push(self.build(heads, refused));
                cache.len() - 1
            }
        };
        let openers = &cache[position].by_number[usize::from(plural)];
        let before = self.words.partition_point(|&(_, e)| e <= start);
        let upto = openers.partition_point(|o| o.word < before);
        openers[..upto]
            .iter()
            .rev()
            .find(|o| o.phrase.end <= start)
            .map(|o| (o.phrase.clone(), end))
    }
}

fn is_plural(noun: &str) -> bool {
    noun.ends_with('s') && !noun.ends_with("ss")
}

#[derive(Clone)]
struct Phrase {
    start: usize,
    end: usize,
    words: String,
}

fn skip_space(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start().len()
}

fn spelled(text: &str, at: usize, phrase: &str) -> Option<usize> {
    let end = at + phrase.len();
    (text
        .get(at..end)
        .is_some_and(|s| s.eq_ignore_ascii_case(phrase))
        && !text[end..].starts_with(char::is_alphanumeric))
    .then_some(end)
}

fn phrase_at<T: Copy>(text: &str, at: usize, phrases: &[(&str, T)]) -> Option<(T, usize)> {
    phrases
        .iter()
        .find_map(|&(phrase, value)| spelled(text, at, phrase).map(|end| (value, end)))
}

fn verb_at(text: &str, at: usize, phrases: &[&str]) -> Option<usize> {
    phrases.iter().find_map(|phrase| spelled(text, at, phrase))
}

fn word_after(text: &str, at: usize, word: &str) -> Option<usize> {
    let start = skip_space(text, at);
    (start > at).then(|| spelled(text, start, word)).flatten()
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c == '-' || c == '\'' || c == '\u{2019}'
}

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
    ((heads.is_empty() || heads.contains(&head))
        && !refused.contains(&head)
        && !refused.contains(&before_of))
    .then(|| phrase(text, start, det_end, end))
}

/// Hops through "of" phrases ("the door of the room of the house") before giving up. Real lock
/// phrases need one or two; the bound keeps a pathological chain from costing a pass per hop.
const MAX_OF_HOPS: usize = 8;

fn object_before(text: &str, mut at: usize) -> Option<Phrase> {
    for _ in 0..=MAX_OF_HOPS {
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
            at = text[..start].trim_end().len() - previous.len();
            continue;
        }
        return (is_determiner(&text[start..det_end])
            && !nouns
                .iter()
                .any(|&(s, _)| text[s..].starts_with(char::is_uppercase))
            && LOCKABLE.contains(&text[head_start..head_end].to_lowercase().as_str()))
        .then(|| phrase(text, start, det_end, end));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lookup before it shared one tokenization per sentence.
    fn referent_reference(
        text: &str,
        at: usize,
        heads: &[&str],
        refused: &[&str],
    ) -> Option<(Phrase, usize)> {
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

    #[test]
    fn referent_matches_the_per_call_scan_at_every_position() {
        let texts = [
            "Mary took it and Ben took them.",
            "Mary took the keys and the lamp, then locked it. Ben took them.",
            "Ben picked up a box of the old books and put it in a drawer; Mary took them.",
            "Mary took it from the shelf. Mary opened the chest, then Ben took it.",
            "Ben took the keys of the door of the house and Ana took it, then Ana took them.",
            "Ben took the gate, the keys, a crate and the doors by the lamps and locked it and them.",
            "Mary took a box under the bed beside the doors and the stairs, and Ana took them.",
            "It was locked. Ana took it. Them? the door them the door it.",
            "Ana saw THE KEYS and A LAMP and took them and it.",
            "Ana took the\u{00e9}keys and the lamp\\u{2019}s case and then took it and them.",
            "",
            "it",
            "the door it",
        ];
        let kinds: [(&'static [&'static str], &'static [&'static str]); 3] =
            [(&[], NOT_OBJECTS), (LOCKABLE, &[]), (&[], &[])];
        for text in texts {
            let anaphora = Anaphora::new(text);
            for (heads, refused) in kinds {
                for at in (0..=text.len()).filter(|&at| text.is_char_boundary(at)) {
                    let new = anaphora.referent(at, heads, refused);
                    let old = referent_reference(text, at, heads, refused);
                    assert_eq!(
                        new.map(|(p, e)| (p.start, p.end, p.words, e)),
                        old.map(|(p, e)| (p.start, p.end, p.words, e)),
                        "{text:?} at {at}"
                    );
                }
            }
        }
    }

    fn mention(start: usize, end: usize) -> EntityCandidate {
        EntityCandidate {
            text: String::new(),
            normalized: String::new(),
            start,
            end,
            pronoun: false,
            quoted: false,
        }
    }

    #[test]
    fn mention_lookups_match_a_full_scan_with_ties_nesting_and_disorder() {
        let sets: [Vec<(usize, usize)>; 5] = [
            vec![],
            vec![(0, 3), (4, 8), (4, 6), (9, 12), (9, 12), (15, 20)],
            vec![(0, 20), (2, 5), (2, 5), (5, 9), (10, 11), (19, 20)],
            vec![(9, 12), (0, 3), (4, 8), (15, 20), (4, 6)],
            vec![(3, 3), (3, 5), (3, 5), (8, 8)],
        ];
        for set in sets {
            let mentions: Vec<_> = set.iter().map(|&(a, b)| mention(a, b)).collect();
            let index = MentionIndex::new(&mentions);
            let key = |m: &EntityCandidate| (m.start, m.end);
            for floor in 0..=22 {
                for at in 0..=22 {
                    let full: Vec<_> = mentions
                        .iter()
                        .filter(|m| m.start >= floor)
                        .filter(|m| m.start == at)
                        .map(key)
                        .collect();
                    let fast: Vec<_> = index.starting_at(floor, at).map(key).collect();
                    assert_eq!(fast, full, "{set:?} floor {floor} at {at}");
                }
                let last =
                    |from: &[EntityCandidate]| from.iter().rev().find(|m| m.end <= floor).map(key);
                assert_eq!(
                    last(index.ending_by(floor)),
                    last(&mentions),
                    "{set:?} by {floor}"
                );
                for end in floor..=22 {
                    let full: Vec<_> = mentions
                        .iter()
                        .filter(|m| m.start >= floor && m.end <= end)
                        .map(key)
                        .collect();
                    let fast: Vec<_> = index.within(floor, end).map(key).collect();
                    assert_eq!(fast, full, "{set:?} within {floor}..{end}");
                }
            }
        }
    }
}
