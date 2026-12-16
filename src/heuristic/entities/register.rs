use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::{lists, LanguagePack};
use crate::types::Gender;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PronounClass {
    Masculine,
    Feminine,
    Neuter,
    Plural,
}

#[derive(Debug, Default, Clone, Hash)]
struct Entry {
    // A title or capitalization away from a sentence boundary establishes a name.
    established: bool,
    masculine: u32,
    feminine: u32,
    masculine_title: bool,
    feminine_title: bool,
    neuter: u32,
    // Name-list class (place or temporal); yields to person evidence.
    listed: bool,
    locative: bool,
    elsewhere: bool,
    sightings: u32,
    /// Sightings as somewhere to be: “in Bath”, or “at Vevey” where nobody looks or laughs at it.
    inside: u32,
}

const CONTAINERS: &[&str] = &["in", "into", "within", "en"];
const TITLE: u32 = 4;
const SIGHTING: u32 = 1;

impl Entry {
    fn wins(for_it: u32, against: u32) -> bool {
        for_it > 0 && for_it >= against.saturating_mul(2)
    }

    fn personal(&self) -> u32 {
        self.masculine + self.feminine
    }

    fn thing(&self) -> u32 {
        self.neuter
            + if self.listed && self.personal() < 2 * SIGHTING {
                TITLE
            } else {
                0
            }
            + if self.locative && !self.elsewhere {
                TITLE
            } else {
                0
            }
    }

    fn allows(&self, class: PronounClass) -> bool {
        match class {
            PronounClass::Masculine => self.gender() == Some(Gender::Masculine),
            PronounClass::Feminine => self.gender() == Some(Gender::Feminine),
            PronounClass::Neuter => Self::wins(self.thing(), self.personal()),
            PronounClass::Plural => false,
        }
    }

    fn gender(&self) -> Option<Gender> {
        if !Self::wins(self.personal(), self.thing()) {
            return None;
        }
        match (self.feminine_title, self.masculine_title) {
            (true, false) => Some(Gender::Feminine),
            (false, true) => Some(Gender::Masculine),
            (true, true) => None,
            (false, false) if Self::wins(self.feminine, self.masculine) => Some(Gender::Feminine),
            (false, false) if Self::wins(self.masculine, self.feminine) => Some(Gender::Masculine),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, Hash)]
pub struct Register {
    entries: BTreeMap<String, Entry>,
}

impl Register {
    pub fn observe(
        &mut self,
        sentence: &str,
        mentions: &[&EntityCandidate],
        pronouns: &[(&str, usize)],
        pack: &LanguagePack,
    ) {
        for mention in mentions {
            let entry = self.entries.entry(mention.normalized.clone()).or_default();
            let titled = title_gender(&mention.text, pack);

            if let Some(masculine) = titled {
                entry.established = true;
                if masculine {
                    entry.masculine += TITLE;
                    entry.masculine_title = true;
                } else {
                    entry.feminine += TITLE;
                    entry.feminine_title = true;
                }
            }
            if !opens_sentence(sentence, mention.start) {
                entry.established = true;
            }
            if preceded_by(sentence, mention.start, pack.determiners) {
                entry.neuter += SIGHTING;
            }
            let normalized = mention.normalized.replace('_', " ");
            if pack.temporal_names.contains(&normalized.as_str())
                || pack.place_names.contains(&normalized.as_str())
            {
                entry.listed = true;
                entry.established = true;
            }
            entry.sightings += 1;
            entry.inside += u32::from(
                preceded_by(sentence, mention.start, CONTAINERS)
                    || stands_at(sentence, mention.start),
            );
            if preceded_by(sentence, mention.start, pack.locative_prepositions) {
                entry.locative = true;
            } else {
                entry.elsewhere = true;
            }
        }

        self.learn_from_unambiguous_pronouns(sentence, mentions, pronouns, pack);
    }

    // Learning requires a unique preceding name because a mistaken referent affects the entire document.
    fn learn_from_unambiguous_pronouns(
        &mut self,
        sentence: &str,
        mentions: &[&EntityCandidate],
        pronouns: &[(&str, usize)],
        pack: &LanguagePack,
    ) {
        for (pronoun, start) in pronouns {
            if !lists(pack.subject_pronouns, pronoun) {
                continue;
            }
            let mut before = mentions.iter().filter(|m| m.end <= *start);
            let (Some(only), None) = (before.next(), before.next()) else {
                continue;
            };
            // A neuter object of the name's own verb supplies no evidence about that name.
            if lists(pack.neuter_pronouns, pronoun)
                && !opens_clause(sentence, *start, pack)
                && !sentence[only.end..*start]
                    .split(|c: char| !c.is_alphabetic())
                    .any(|w| is_subject_pronoun(w, pack))
            {
                continue;
            }
            // A clause-initial locative names the setting of the following subject.
            if preceded_by(sentence, only.start, pack.locative_prepositions) {
                continue;
            }
            let Some(class) = classify(pronoun, pack) else {
                continue;
            };

            let entry = self.entries.entry(only.normalized.clone()).or_default();
            match class {
                PronounClass::Masculine => entry.masculine += SIGHTING,
                PronounClass::Feminine => entry.feminine += SIGHTING,
                PronounClass::Neuter => entry.neuter += SIGHTING,
                PronounClass::Plural => {}
            }
        }
    }

    pub fn is_person(&self, name: &str) -> bool {
        self.entries
            .get(name)
            .is_some_and(|e| Entry::wins(e.personal(), e.thing()))
    }

    /// Whether a title or at least two pronouns mark the name as a person's.
    pub fn is_repeatedly_personal(&self, name: &str) -> bool {
        self.entries
            .get(name)
            .is_some_and(|e| e.personal() >= 2 * SIGHTING)
    }

    pub fn is_thing(&self, name: &str) -> bool {
        self.entries
            .get(name)
            .is_some_and(|e| Entry::wins(e.thing(), e.personal()))
    }

    /// Whether a name without a title is often somewhere to be, more often than “he” or “she”
    /// follows it. Only relations ask; the fitted readers were trained without it.
    pub fn is_setting(&self, name: &str) -> bool {
        self.entries.get(name).is_some_and(|e| {
            !(e.masculine_title || e.feminine_title)
                && e.inside > e.personal()
                && e.inside.saturating_mul(5) >= e.sightings
        })
    }

    pub fn is_established(&self, name: &str) -> bool {
        self.entries
            .get(name)
            .is_some_and(|entry| entry.established)
    }

    pub fn gender(&self, name: &str) -> Option<Gender> {
        self.entries.get(name).and_then(Entry::gender)
    }

    pub(crate) fn title_gender(&self, name: &str) -> Option<Gender> {
        let entry = self.entries.get(name)?;
        match (entry.masculine_title, entry.feminine_title) {
            (true, false) => Some(Gender::Masculine),
            (false, true) => Some(Gender::Feminine),
            _ => None,
        }
    }

    pub fn observe_role(&mut self, name: &str, gender: Gender) {
        let entry = self.entries.entry(name.to_string()).or_default();
        entry.established = true;
        match gender {
            Gender::Feminine => entry.feminine += TITLE,
            Gender::Masculine => entry.masculine += TITLE,
        }
    }

    pub fn compatible(&self, name: &str, class: PronounClass) -> bool {
        match class {
            PronounClass::Feminine => {
                !self.is_thing(name) && self.gender(name) != Some(Gender::Masculine)
            }
            PronounClass::Masculine => {
                !self.is_thing(name) && self.gender(name) != Some(Gender::Feminine)
            }
            PronounClass::Neuter => self.is_thing(name),
            PronounClass::Plural => false,
        }
    }

    pub fn allows(&self, pronoun: &str, referent: &str, pack: &LanguagePack) -> bool {
        let Some(class) = classify(pronoun, pack) else {
            return false;
        };
        let Some(entry) = self.entries.get(referent) else {
            return false;
        };

        entry.established && entry.allows(class)
    }

    /// Whether a pronoun's gender contradicts everything known about a person.
    pub fn excludes(&self, pronoun: &str, referent: &str, pack: &LanguagePack) -> bool {
        let gender = self.entries.get(referent).and_then(Entry::gender);
        match classify(pronoun, pack) {
            Some(PronounClass::Masculine) => gender == Some(Gender::Feminine),
            Some(PronounClass::Feminine) => gender == Some(Gender::Masculine),
            _ => false,
        }
    }
}

pub(crate) fn classify(pronoun: &str, pack: &LanguagePack) -> Option<PronounClass> {
    let has = |list: &[&str]| lists(list, pronoun);

    if has(pack.masculine_pronouns) {
        Some(PronounClass::Masculine)
    } else if has(pack.feminine_pronouns) {
        Some(PronounClass::Feminine)
    } else if has(pack.neuter_pronouns) {
        Some(PronounClass::Neuter)
    } else if has(pack.plural_pronouns) {
        Some(PronounClass::Plural)
    } else {
        None
    }
}

fn title_gender(surface: &str, pack: &LanguagePack) -> Option<bool> {
    for word in surface.split(' ') {
        if lists(pack.masculine_titles, word) {
            return Some(true);
        }
        if lists(pack.feminine_titles, word) {
            return Some(false);
        }
        if !lists(pack.honorifics, word) && !lists(pack.honorific_qualifiers, word) {
            return None;
        }
    }
    None
}

fn opens_sentence(sentence: &str, start: usize) -> bool {
    sentence[..start]
        .chars()
        .all(|c| c.is_whitespace() || "\"'\u{201C}\u{2018}([".contains(c))
}

fn opens_clause(sentence: &str, start: usize, pack: &LanguagePack) -> bool {
    match sentence[..start].trim_end().chars().next_back() {
        Some(c) if c.is_alphanumeric() => preceded_by(sentence, start, pack.clause_openers),
        _ => true,
    }
}

fn is_subject_pronoun(word: &str, pack: &LanguagePack) -> bool {
    word == "I"
        || pack
            .subject_pronouns
            .iter()
            .chain(["we", "you"].iter())
            .any(|p| word.eq_ignore_ascii_case(p))
}

/// Whether “at” before `start` is where something is, rather than what someone looks or laughs at.
fn stands_at(sentence: &str, start: usize) -> bool {
    const AIMED: &[&str] = &[
        "aim", "angr", "annoy", "astonish", "back", "bark", "directly", "down", "fl", "frown",
        "furious", "gaz", "glanc", "glar", "grin", "hiss", "keen", "laugh", "leer", "look", "mad",
        "nod", "out", "over", "peep", "peer", "point", "round", "scowl", "scream", "shock",
        "shout", "shr", "smil", "snap", "sneer", "star", "straight", "surpris", "swear", "swore",
        "threw", "throw", "up", "wink", "yell",
    ];
    let mut before = sentence[..start].split_whitespace().rev();
    before
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("at"))
        && before.next().map_or(true, |word| {
            !AIMED.iter().any(|verb| word.starts_with(verb))
        })
}

fn preceded_by(sentence: &str, start: usize, words: &[&str]) -> bool {
    sentence[..start]
        .split_whitespace()
        .next_back()
        .is_some_and(|word| lists(words, word.trim_matches(|c: char| !c.is_alphanumeric())))
}
