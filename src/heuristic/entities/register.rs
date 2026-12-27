use crate::heuristic::entities::{gender, EntityCandidate};
use crate::heuristic::pack::{lists, LanguagePack};
use crate::types::Gender;
use std::collections::{BTreeMap, BTreeSet};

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
    /// How far the wording leans to a woman (above zero) or a man (below), in hundredths of a
    /// logit. Only packs whose pronouns agree with the person they stand for fill it in.
    leaning: Option<i32>,
    /// What the pronouns alone say, for a woman and for a man, in the same unit.
    pronouns: [i32; 2],
    neuter: u32,
    // Name-list class (place or temporal); yields to person evidence.
    listed: bool,
    locative: bool,
    elsewhere: bool,
    sightings: u32,
    /// Sightings as somewhere to be: “in Bath”, or “at Vevey” where nobody looks or laughs at it.
    inside: u32,
    /// Quotations the narration reports the name as speaking: `“No,” said Clare`.
    voiced: u32,
}

const CONTAINERS: &[&str] = &["in", "into", "within", "en"];
const TITLE: u32 = 4;
const SIGHTING: u32 = 1;
/// A name seen more often than this for each “it” near it is not a thing on that evidence.
const SIGHTINGS_PER_NEUTER: u32 = 8;

/// What a given name or a stated role is worth beside pronouns.
const GIVEN: i32 = 400;
/// The least leaning that settles whether somebody is a man or a woman.
const LEANS: i32 = 70;
const NEG_LEANS: i32 = -LEANS;
/// The most that pronouns can say together, when they all agree.
const PRONOUNS_COUNT: i32 = 1_000;

impl Entry {
    fn wins(for_it: u32, against: u32) -> bool {
        for_it > 0 && for_it >= against.saturating_mul(2)
    }

    fn personal(&self) -> u32 {
        self.masculine + self.feminine
    }

    /// Evidence for a person of either gender or none known.
    fn person(&self) -> u32 {
        self.personal() + self.voiced * TITLE
    }

    fn thing(&self) -> u32 {
        let neuter = if self.neuter * SIGHTINGS_PER_NEUTER >= self.sightings {
            self.neuter
        } else {
            0
        };
        neuter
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

    fn is_thing(&self) -> bool {
        Self::wins(self.thing(), self.person())
    }

    /// Pronouns add up only so far: over a whole book their errors add up too, and would
    /// otherwise outweigh any title or given name.
    fn leans(&self) -> i32 {
        let [woman, man] = self.pronouns;
        let all = (woman + man).max(1);
        self.leaning.unwrap_or(0) + (woman - man) * all.min(PRONOUNS_COUNT) / all
    }

    fn gender(&self) -> Option<Gender> {
        let named = self.person() == 0 && self.thing() == 0 && self.leans().abs() >= GIVEN;
        if !named && !Self::wins(self.person(), self.thing()) {
            return None;
        }
        match (self.feminine_title, self.masculine_title) {
            (true, false) => Some(Gender::Feminine),
            (false, true) => Some(Gender::Masculine),
            (true, true) => None,
            (false, false) if self.leaning.is_some() => match self.leans() {
                LEANS.. => Some(Gender::Feminine),
                ..=NEG_LEANS => Some(Gender::Masculine),
                _ => None,
            },
            (false, false) if Self::wins(self.feminine, self.masculine) => Some(Gender::Feminine),
            (false, false) if Self::wins(self.masculine, self.feminine) => Some(Gender::Masculine),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, Hash)]
pub struct Register {
    entries: BTreeMap<String, Entry>,
    /// The only name in the last sentence, and whether that sentence opened with it.
    only: Option<(String, bool)>,
    /// Surnames that carry a title somewhere: [with a man's, with a woman's].
    titled: BTreeMap<String, [bool; 2]>,
    /// Whether the text's pronouns agree with the person they stand for.
    weighs_pronouns: bool,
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
                if let Some((_, surname)) = mention.normalized.rsplit_once('_') {
                    self.titled.entry(surname.to_string()).or_default()[usize::from(!masculine)] =
                        true;
                }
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
            entry.voiced += u32::from(voices(sentence, [mention.start, mention.end], pack));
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
        if lists(pack.subject_pronouns, "she") {
            self.weighs_pronouns = true;
            self.weigh_pronouns(sentence, mentions, pronouns);
        }
    }

    /// Weigh every “he” and “her” by where it stands. The weights are a logistic fit over names
    /// whose title or given name settles the matter: “his” right after a name is far better
    /// evidence than a second “he”, which is often somebody the named person looks at.
    fn weigh_pronouns(
        &mut self,
        sentence: &str,
        mentions: &[&EntityCandidate],
        pronouns: &[(&str, usize)],
    ) {
        for mention in mentions {
            let entry = self.entries.entry(mention.normalized.clone()).or_default();
            entry
                .leaning
                .get_or_insert_with(|| match super::given::gender(&mention.normalized) {
                    Some(Gender::Feminine) => GIVEN,
                    Some(Gender::Masculine) => -GIVEN,
                    None => 0,
                });
        }
        let opens = |m: &EntityCandidate| sentence[..m.start].split_whitespace().nth(1).is_none();
        let mut first = true;
        for &(pronoun, start) in pronouns {
            // Weights are [right after a name that opens the sentence, after another name, later
            // pronouns of the first, later pronouns of the second].
            let (weights, side) = match pronoun.to_ascii_lowercase().as_str() {
                "she" => ([88, 74, 31, 3], 0),
                "he" => ([88, 74, 31, 3], 1),
                "her" => ([81, 91, 14, 32], 0),
                "hers" => ([158, 144, 12, 33], 0),
                "his" => ([158, 144, 12, 33], 1),
                "herself" => ([242, 212, 34, 7], 0),
                "himself" => ([242, 212, 34, 7], 1),
                "him" => ([0; 4], 1),
                _ => continue,
            };
            let mut before = mentions.iter().filter(|m| m.end <= start);
            let (name, weight) = if let Some(only) = before.next() {
                if before.any(|m| m.normalized != only.normalized) {
                    continue;
                }
                let at = 2 * usize::from(!first) + usize::from(!opens(only));
                (&only.normalized, weights[at])
            } else if !(first && mentions.is_empty()) {
                continue;
            } else if let Some((name, opened)) = &self.only {
                (name, if *opened { 110 } else { 57 })
            } else {
                break;
            };
            first = false;
            if let Some(entry) = self.entries.get_mut(name) {
                let total = &mut entry.pronouns[side];
                *total = total.saturating_add(weight).min(i32::MAX / 4_000);
            }
        }
        self.only = mentions
            .split_first()
            .filter(|(only, rest)| rest.iter().all(|m| m.normalized == only.normalized))
            .map(|(only, _)| (only.normalized.clone(), opens(only)));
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
            .is_some_and(|e| Entry::wins(e.person(), e.thing()))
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
            .is_some_and(|e| Entry::wins(e.thing(), e.person()))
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
        self.gender_of(name, self.entries.get(name)?)
    }

    /// A bare surname goes by the titles it carries elsewhere: “Darcy” is Mr. Darcy, and where
    /// there is a Mrs. Darcy too it is still more often the man.
    fn gender_of(&self, name: &str, entry: &Entry) -> Option<Gender> {
        let titled = match self.titled.get(name) {
            Some([true, false]) => return (!entry.is_thing()).then_some(Gender::Masculine),
            Some([true, true]) => -GIVEN / 2,
            Some([false, true]) => GIVEN / 2,
            _ => return entry.gender(),
        };
        let Some(leaning) = entry.leaning else {
            return entry.gender();
        };
        Entry {
            leaning: Some(leaning + titled),
            ..entry.clone()
        }
        .gender()
    }

    /// Log odds that the person who goes by these names, their own ID first, is a woman. `None`
    /// where the language's pronouns say nothing about the person they stand for.
    pub(crate) fn womanly(&self, names: &[&str]) -> Option<f32> {
        if !self.weighs_pronouns {
            return None;
        }
        let ids: BTreeSet<String> = names.iter().map(|n| super::normalize_entity(n)).collect();
        let pronouns = ids.iter().filter_map(|id| self.entries.get(id)).fold(
            [0i32; 2],
            |[woman, man], entry| {
                let [w, m] = entry.pronouns;
                [woman.saturating_add(w), man.saturating_add(m)]
            },
        );
        Some(gender::odds(names.iter().copied(), pronouns))
    }

    /// The gender of a character, by every name they go by.
    pub(crate) fn character_gender<'a>(
        &self,
        id: &'a str,
        aliases: impl IntoIterator<Item = &'a String>,
    ) -> Option<Gender> {
        let names: Vec<&str> = std::iter::once(id)
            .chain(aliases.into_iter().map(String::as_str))
            .collect();
        match self.womanly(&names) {
            Some(odds) => gender::known(odds),
            None => self.gender(id),
        }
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
        if let Some(leaning) = &mut entry.leaning {
            *leaning += match gender {
                Gender::Feminine => GIVEN,
                Gender::Masculine => -GIVEN,
            };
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

        entry.established
            && match class {
                PronounClass::Masculine => self.gender(referent) == Some(Gender::Masculine),
                PronounClass::Feminine => self.gender(referent) == Some(Gender::Feminine),
                PronounClass::Neuter => entry.is_thing(),
                PronounClass::Plural => false,
            }
    }

    /// Whether a pronoun's gender contradicts everything known about a person.
    pub fn excludes(&self, pronoun: &str, referent: &str, pack: &LanguagePack) -> bool {
        let gender = self.gender(referent);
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

/// Whether a reporting verb beside the name joins it to a quotation: `” said Clare`,
/// `” Clare said` or `Clare said, “`.
fn voices(sentence: &str, [start, end]: [usize; 2], pack: &LanguagePack) -> bool {
    let verb = |word: &str| lists(pack.speech_verbs, word);
    let head = sentence[..start].trim_end();
    let last = head
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    if verb(last) {
        return head[..head.len() - last.len()]
            .trim_end()
            .ends_with(is_speech_closer);
    }
    let tail = sentence[end..].trim_start();
    let next = tail
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    verb(next)
        && (head.ends_with(is_speech_closer)
            || tail[next.len()..]
                .trim_start_matches([',', ':', ' ', '\n'])
                .starts_with(is_speech_opener))
}

fn is_speech_closer(c: char) -> bool {
    matches!(c, '”' | '"' | '’' | '\'' | '»')
}

fn is_speech_opener(c: char) -> bool {
    matches!(c, '“' | '"' | '‘' | '\'' | '«')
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

#[cfg(test)]
mod tests {
    use crate::types::{Gender, Options};

    fn gender(text: &str, id: &str) -> Option<Gender> {
        let document = crate::heuristic::analyze_document(text, &Options::default()).unwrap();
        let person = document.characters.iter().find(|c| c.id == id);
        person.unwrap_or_else(|| panic!("no {id}")).gender
    }

    #[test]
    fn somebody_a_named_person_looks_at_does_not_settle_who_they_are() {
        let text = "Frederick saw that she was tired. Frederick thought she looked pale. \
                    “Sit down,” said Frederick.";
        assert_eq!(gender(text, "frederick"), Some(Gender::Masculine));
    }

    #[test]
    fn a_title_vouches_for_the_bare_surname() {
        let glances = "Darcy saw that she was tired. ".repeat(40);
        let text = format!("Mr. Darcy came in. {glances}“Sit down,” said Darcy.");
        assert_ne!(gender(&text, "mr_darcy"), Some(Gender::Feminine));
        let document = crate::heuristic::analyze_document(&text, &Options::default()).unwrap();
        assert!(document.characters.iter().all(|c| c.id != "darcy"));
    }

    #[test]
    fn a_foreign_title_does_not_split_a_man_from_his_full_name() {
        let text = "Jarvis Lorry came in. Mr. Lorry sat down. “Ah, Monsieur Lorry,” said Anna. \
                    Monsieur Lorry rose. “Good day,” said Mr. Lorry.";
        let document = crate::heuristic::analyze_document(text, &Options::default()).unwrap();
        assert!(document.characters.iter().all(|c| c.id != "mr_lorry"));
    }

    #[test]
    fn a_surname_takes_the_gender_of_its_own_possessive() {
        let text = "Winterbourne put on his hat. Winterbourne took his stick. \
                    “Come along,” said Winterbourne.";
        assert_eq!(gender(text, "winterbourne"), Some(Gender::Masculine));
    }

    #[test]
    fn one_neuter_pronoun_does_not_unmake_a_person_who_speaks() {
        let text = "Archer opened the letter; it was short. “Bad news,” said Archer. \
                    “We must go,” said Archer. “At once,” said Archer.";
        let document = crate::heuristic::analyze_document(text, &Options::default()).unwrap();
        assert!(document.characters.iter().any(|c| c.id == "archer"));
    }
}
