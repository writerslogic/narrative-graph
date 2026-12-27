//! One list of characters from Graph's profiles and the reader's identities.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::ReaderIdentity;
use crate::heuristic::pack::ENGLISH;
use crate::heuristic::{
    form, full_given_name, is_title, keeps_apart, listed_gender, separations, FEMALE_TITLES,
    MALE_TITLES,
};
use crate::{CharacterProfile, Gender, Options};

/// The lines a Graph character and a reader identity must share before the lines alone link them.
/// One shared line is as likely to be a wrong answer from either side.
const SHARED_LINES: usize = 2;
/// The same when the link would also join two characters that Graph tells apart.
const SHARED_LINES_TO_JOIN: usize = 3;
/// The share of a Graph character's lines that must go to the same reader identity, in tenths.
const SHARED_TENTHS: usize = 6;
/// How many times more lines the best owner of an ambiguous name needs than the next one.
const CLEAR_LEAD: usize = 2;

/// The lines with an "I said" that the reader must give to one person before that person tells the
/// story.
const TOLD_LINES: usize = 2;

/// Words before a surname that are neither titles nor given names.
const NOT_GIVEN: &[&str] = &[
    "the",
    "a",
    "an",
    "old",
    "young",
    "little",
    "poor",
    "dear",
    "dr",
    "doctor",
    "captain",
    "capt",
    "colonel",
    "col",
    "major",
    "general",
    "lieutenant",
    "sergeant",
    "professor",
    "judge",
    "rev",
    "reverend",
    "inspector",
];

/// More words that come before a name in dialogue tags.
const MORE_TITLES: &[&str] = &[
    "abbé",
    "chief",
    "citizen",
    "constable",
    "cook",
    "corporal",
    "cousin",
    "deacon",
    "farmer",
    "friar",
    "goodman",
    "goody",
    "grandma",
    "grandpa",
    "lawyer",
    "nurse",
    "parson",
    "president",
    "private",
    "squire",
    "trooper",
    "warder",
    "widow",
];
/// Ranks and offices that a story may use alone for the one person who has them.
const RANKS: &[&str] = &[
    "admiral",
    "baron",
    "baroness",
    "bishop",
    "captain",
    "cardinal",
    "colonel",
    "commissioner",
    "constable",
    "corporal",
    "count",
    "countess",
    "deacon",
    "doctor",
    "duchess",
    "duke",
    "earl",
    "emperor",
    "empress",
    "general",
    "governor",
    "inspector",
    "judge",
    "king",
    "lieutenant",
    "major",
    "marquis",
    "marshal",
    "mayor",
    "parson",
    "president",
    "prince",
    "princess",
    "professor",
    "queen",
    "reverend",
    "senator",
    "sergeant",
    "sheriff",
    "squire",
    "sultan",
    "vicar",
];
const SHORT_RANKS: &[(&str, &str)] = &[
    ("capt", "captain"),
    ("col", "colonel"),
    ("dr", "doctor"),
    ("gen", "general"),
    ("gov", "governor"),
    ("lieut", "lieutenant"),
    ("lt", "lieutenant"),
    ("prof", "professor"),
    ("rev", "reverend"),
    ("sergt", "sergeant"),
    ("sgt", "sergeant"),
];
/// Nouns that fit too many people for two descriptions that share one to mean the same person.
const ANYONE: &[&str] = &[
    "boy",
    "boys",
    "child",
    "children",
    "fellow",
    "gentleman",
    "girl",
    "girls",
    "lady",
    "latter",
    "man",
    "men",
    "one",
    "other",
    "person",
    "people",
    "speaker",
    "voice",
    "woman",
    "women",
];
/// Words before a name that say nothing against a second title.
const PLAIN_TITLES: &[&str] = &[
    "mr",
    "mister",
    "mrs",
    "miss",
    "ms",
    "mme",
    "mlle",
    "madame",
    "monsieur",
    "mademoiselle",
    "the",
    "a",
    "an",
    "young",
    "little",
    "poor",
    "dear",
    "big",
    "my",
    "our",
    "his",
    "her",
    "their",
];
/// Capitalized words that stand for a person without naming one.
const STAND_INS: &[&str] = &[
    "i", "me", "you", "he", "him", "she", "they", "them", "we", "us", "it", NARRATOR,
];
/// Lowercase words inside a surname.
const PARTICLES: &[&str] = &[
    "de", "la", "le", "van", "von", "du", "del", "di", "da", "of",
];

pub(super) const NARRATOR: &str = "narrator";
/// What a reader may call a first-person narrator without giving a name.
const NARRATOR_NAMES: &[&str] = &["i", "me", NARRATOR];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Source {
    Graph,
    Reader,
}

/// What the names of one person rule out about the others.
#[derive(Default)]
struct Traits {
    sources: BTreeSet<Source>,
    genders: BTreeSet<Gender>,
    /// "Mrs" is true and "Miss" is false.
    married: BTreeSet<bool>,
    /// Given names under each surname. Two people with full names must have one in common.
    full_names: BTreeMap<String, BTreeSet<String>>,
    forms: BTreeSet<String>,
    /// Characters the caller named. Two of them are never one person.
    declared: Option<usize>,
}

impl Traits {
    fn new<'a>(names: impl Iterator<Item = &'a str>, gender: Option<Gender>) -> Self {
        let mut traits = Self::default();
        for name in names {
            traits.forms.insert(form(name));
            // The title and the surname in "Mr. Bennet's wife" are not hers.
            if of_another(name) {
                continue;
            }
            let words = words(name);
            let titles = words.iter().take_while(|word| titled(word)).count();
            let married = words[..titles].iter().find_map(|word| match word.as_str() {
                "mrs" | "madame" | "mme" | "señora" | "signora" | "frau" => Some(true),
                "miss" | "mademoiselle" | "mlle" => Some(false),
                _ => None,
            });
            if words.len() > titles {
                traits.married.extend(married);
                traits
                    .genders
                    .extend(words[..titles].first().and_then(|word| title_gender(word)));
            }
            if monsieur(name) {
                traits.genders.insert(Gender::Masculine);
            }
            // "Mrs. George Cowl" carries her husband's given name.
            if married != Some(true) && !monsieur(name) {
                if let Some((given, surname)) = full_name(name) {
                    let given = full_given_name(&given).to_owned();
                    traits.full_names.entry(surname).or_default().insert(given);
                }
            }
        }
        if traits.genders.is_empty() {
            traits.genders.extend(gender);
        }
        traits
    }

    fn conflicts(&self, other: &Self, separate: &[[String; 2]]) -> bool {
        fn disjoint<T: Ord>(a: &BTreeSet<T>, b: &BTreeSet<T>) -> bool {
            !a.is_empty() && !b.is_empty() && a.is_disjoint(b)
        }
        let (few, many) = if self.full_names.len() < other.full_names.len() {
            (self, other)
        } else {
            (other, self)
        };
        matches!((self.declared, other.declared), (Some(a), Some(b)) if a != b)
            || disjoint(&self.genders, &other.genders)
            || disjoint(&self.married, &other.married)
            || !few.full_names.is_empty()
                && !few.full_names.iter().any(|(surname, given)| {
                    let others = many.full_names.get(surname);
                    others.is_some_and(|others| given.iter().any(|name| answers_to(name, others)))
                })
            || keeps_apart(&self.forms, &other.forms, separate)
    }

    fn absorb(&mut self, other: Self) {
        self.sources.extend(other.sources);
        self.genders.extend(other.genders);
        self.married.extend(other.married);
        for (surname, given) in other.full_names {
            self.full_names.entry(surname).or_default().extend(given);
        }
        self.forms.extend(other.forms);
        self.declared = self.declared.or(other.declared);
    }
}

struct Node<'a> {
    source: Source,
    id: &'a str,
    aliases: &'a [String],
}

impl<'a> Node<'a> {
    /// The names the text uses. A reader's ID is its own label, which only its aliases explain.
    fn names(&self) -> impl Iterator<Item = &'a str> {
        let id = (self.source == Source::Graph).then_some(self.id);
        self.aliases.iter().map(String::as_str).chain(id)
    }
}

/// The capitalized names of one person after their titles, and what those titles rule out.
#[derive(Default)]
struct Styles {
    names: BTreeSet<BTreeSet<String>>,
    /// "Captain" and "Doctor", but no title that says only a sex, an age or a feeling.
    ranks: BTreeSet<String>,
    old: bool,
    /// "Mrs Foster" is not the Foster of the other lines.
    lady: bool,
}

impl Styles {
    fn new<'a>(names: impl Iterator<Item = &'a str>) -> Self {
        let mut styles = Self::default();
        for name in names {
            let name = name.replace('_', " ");
            let several = name.contains('&') || words(&name).iter().any(|word| word == "and");
            if several || of_another(&name) {
                continue;
            }
            let mut parts = name
                .split_whitespace()
                .map(|part| part.trim_matches(|c: char| !c.is_alphanumeric()))
                .filter(|part| !part.is_empty())
                .peekable();
            let mut titles = Vec::new();
            while let Some(part) = parts.next_if(|part| leads_a_name(&part.to_lowercase())) {
                titles.push(part.to_lowercase());
            }
            let rest: Vec<_> = parts.collect();
            let named =
                |part: &&str| part.starts_with(char::is_uppercase) || PARTICLES.contains(part);
            if !rest.iter().all(named) {
                continue;
            }
            let rest: BTreeSet<_> = rest.iter().map(|part| part.to_lowercase()).collect();
            if rest.iter().all(|word| STAND_INS.contains(&word.as_str())) {
                continue;
            }
            styles.names.insert(rest);
            styles.old |= titles.iter().any(|title| title == "old");
            styles.lady |= titles.first().is_some_and(|title| {
                title_gender(title) == Some(Gender::Feminine)
                    && !matches!(title.as_str(), "miss" | "mademoiselle" | "mlle")
            });
            styles.ranks.extend(
                titles
                    .into_iter()
                    .filter(|title| !PLAIN_TITLES.contains(&title.as_str()))
                    .map(|title| full_rank(&title).to_owned()),
            );
        }
        styles
    }

    fn clash(&self, other: &Self) -> bool {
        !self.ranks.is_empty() && !other.ranks.is_empty() && self.ranks.is_disjoint(&other.ranks)
            || self.old != other.old
            || self.lady != other.lady
    }

    /// The words of the shorter names that a name of the other person holds.
    fn held<'a>(&'a self, other: &'a Self) -> BTreeSet<&'a str> {
        let mut held = BTreeSet::new();
        for a in &self.names {
            for b in &other.names {
                let (few, many) = if a.len() < b.len() { (a, b) } else { (b, a) };
                if few.is_subset(many) {
                    held.extend(few.iter().map(String::as_str));
                }
            }
        }
        // Another "de" is not another bearer of the name.
        held.retain(|word| !PARTICLES.contains(word));
        held
    }

    fn uses(&self, held: &BTreeSet<&str>) -> bool {
        self.names
            .iter()
            .flatten()
            .any(|word| held.contains(word.as_str()))
    }
}

/// The people who speak, those with the most lines first.
struct Speaking<'a> {
    roots: Vec<usize>,
    names: Vec<Vec<&'a str>>,
    /// Pairs with a line of one between two lines of the other.
    answering: BTreeSet<(usize, usize)>,
}

impl Speaking<'_> {
    fn answer(&self, x: usize, y: usize) -> bool {
        self.answering.contains(&(x.min(y), x.max(y)))
    }
}

pub(super) struct People<'a> {
    nodes: Vec<Node<'a>>,
    index: BTreeMap<(Source, &'a str), usize>,
    parent: Vec<usize>,
    traits: Vec<Traits>,
    /// Lines each node answers in the result.
    answered: Vec<usize>,
    /// Who answers each quotation, in the order of the text.
    turns: Vec<Option<usize>>,
    separate: Vec<[String; 2]>,
    merged: BTreeMap<usize, ReaderIdentity>,
}

impl<'a> People<'a> {
    pub(super) fn new(
        characters: &'a [CharacterProfile],
        answers: impl Iterator<Item = Option<(Source, &'a str)>>,
        reader: &'a [ReaderIdentity],
        opts: &Options,
    ) -> Self {
        let mut nodes = BTreeMap::new();
        for person in characters {
            let key = (Source::Graph, person.id.as_str());
            nodes.insert(key, (person.aliases.as_slice(), person.gender));
        }
        for person in reader {
            let key = (Source::Reader, person.id.as_str());
            let gender = pronoun_gender(person);
            nodes.insert(key, (person.aliases.as_slice(), gender));
        }
        let mut answered = BTreeMap::new();
        let answers: Vec<_> = answers.collect();
        for &key in answers.iter().flatten() {
            nodes.entry(key).or_insert((&[], None));
            *answered.entry(key).or_insert(0) += 1;
        }
        let declared: BTreeSet<&str> = opts
            .cast
            .iter()
            .map(|member| &member.id)
            .chain(opts.aliases.values())
            .map(String::as_str)
            .collect();
        let mut people = Self {
            nodes: Vec::with_capacity(nodes.len()),
            index: BTreeMap::new(),
            parent: (0..nodes.len()).collect(),
            traits: Vec::with_capacity(nodes.len()),
            answered: Vec::with_capacity(nodes.len()),
            turns: Vec::new(),
            separate: separations(opts),
            merged: BTreeMap::new(),
        };
        for (at, ((source, id), (aliases, gender))) in nodes.into_iter().enumerate() {
            let node = Node {
                source,
                id,
                aliases,
            };
            let mut traits = Traits::new(node.names(), gender);
            traits.sources.insert(source);
            if source == Source::Graph && declared.contains(id) {
                traits.declared = Some(at);
            }
            people.traits.push(traits);
            people.nodes.push(node);
            people.index.insert((source, id), at);
            people
                .answered
                .push(answered.get(&(source, id)).copied().unwrap_or(0));
        }
        people.turns = answers
            .into_iter()
            .map(|answer| people.index.get(&answer?).copied())
            .collect();
        people
    }

    /// Join the identities that are one person. `shared` counts the quotations that Graph gives to
    /// the first ID and the reader to the second, `told` those with an "I said" by the reader's ID.
    pub(super) fn link(
        &mut self,
        shared: &BTreeMap<(&str, &str), usize>,
        told: &BTreeMap<Option<&str>, usize>,
    ) {
        let mut lines: BTreeMap<usize, BTreeMap<usize, usize>> = BTreeMap::new();
        for (&(graph, reader), &count) in shared {
            let pair = (
                self.index.get(&(Source::Graph, graph)),
                self.index.get(&(Source::Reader, reader)),
            );
            if let (Some(&graph), Some(&reader)) = pair {
                lines.entry(graph).or_default().insert(reader, count);
            }
        }
        self.link_narrator();
        self.link_names(&lines);
        self.link_lines(&lines);
        self.link_teller(told);
        self.link_short_names();
        self.link_wives();
        self.link_descriptions();
        self.link_ranks();
        self.link_pronouns();
        self.merge();
    }

    fn of(&self, source: Source) -> impl Iterator<Item = usize> + '_ {
        (0..self.nodes.len()).filter(move |&at| self.nodes[at].source == source)
    }

    fn link_narrator(&mut self) {
        let narrators: Vec<_> = (0..self.nodes.len())
            .filter(|&at| match self.nodes[at].source {
                Source::Graph => self.nodes[at].id == NARRATOR,
                Source::Reader => self.nodes[at]
                    .names()
                    .any(|name| NARRATOR_NAMES.contains(&key(name).as_str())),
            })
            .collect();
        for pair in narrators.windows(2) {
            self.join(pair[0], pair[1]);
        }
    }

    fn link_names(&mut self, lines: &BTreeMap<usize, BTreeMap<usize, usize>>) {
        let mut owners: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
        for at in self.of(Source::Graph) {
            let names = self.nodes[at].names().map(key);
            for name in names.filter(|name| !name.is_empty()) {
                owners.entry(name).or_default().insert(at);
            }
        }
        let mut bearers: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
        for at in self.of(Source::Reader) {
            for name in self.nodes[at].names() {
                bearers.entry(name.to_lowercase()).or_default().insert(at);
            }
        }
        let readers: Vec<_> = self.of(Source::Reader).collect();
        for reader in readers {
            let candidates: BTreeSet<usize> = self.nodes[reader]
                .names()
                // The reader tells apart two people it calls by one name, so the name cannot.
                .filter(|name| bearers[&name.to_lowercase()].len() == 1)
                .filter_map(|name| owners.get(&key(name)))
                .flatten()
                .copied()
                .collect();
            let mut ranked: Vec<_> = candidates
                .into_iter()
                .map(|graph| {
                    let count = lines.get(&graph).and_then(|to| to.get(&reader));
                    (Reverse(count.copied().unwrap_or(0)), graph)
                })
                .collect();
            ranked.sort_unstable();
            match ranked[..] {
                [(_, only)] => self.join(only, reader),
                [(Reverse(best), graph), (Reverse(next), _), ..]
                    if best > 0 && best >= CLEAR_LEAD * next =>
                {
                    self.join(graph, reader)
                }
                _ => {}
            }
        }
    }

    fn link_lines(&mut self, lines: &BTreeMap<usize, BTreeMap<usize, usize>>) {
        let mut ranked: Vec<_> = lines
            .iter()
            .map(|(&graph, to)| (Reverse(to.values().sum::<usize>()), graph))
            .collect();
        ranked.sort_unstable();
        for (Reverse(total), graph) in ranked {
            let best = lines[&graph].iter().max_by_key(|&(_, &count)| count);
            if let Some((&reader, &count)) = best {
                let (from, to) = (self.root(graph), self.root(reader));
                // The reader already has its own identity for this character and tells it apart.
                if self.traits[from].sources.contains(&Source::Reader) {
                    continue;
                }
                let need = if self.traits[to].sources.contains(&Source::Graph) {
                    SHARED_LINES_TO_JOIN
                } else {
                    SHARED_LINES
                };
                if count >= need && 10 * count >= SHARED_TENTHS * total {
                    self.join(graph, reader);
                }
            }
        }
    }

    /// The reader often names the person that Graph only knows as the narrator.
    fn link_teller(&mut self, told: &BTreeMap<Option<&str>, usize>) {
        let total: usize = told.values().sum();
        let Some((Some(reader), &count)) = told.iter().max_by_key(|&(_, &count)| count) else {
            return;
        };
        let pair = (
            self.index.get(&(Source::Graph, NARRATOR)),
            self.index.get(&(Source::Reader, *reader)),
        );
        if let (Some(&graph), Some(&reader)) = pair {
            if count >= TOLD_LINES && 10 * count >= SHARED_TENTHS * total {
                self.join(graph, reader);
            }
        }
    }

    fn speaking(&self) -> Speaking<'a> {
        let turns: Vec<_> = self
            .turns
            .iter()
            .map(|turn| turn.map(|at| self.root(at)))
            .collect();
        let mut count: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for (at, &speaker) in turns.iter().enumerate() {
            if let Some(speaker) = speaker {
                count.entry(speaker).or_insert((0, at)).0 += 1;
            }
        }
        let mut speakers: Vec<_> = count.into_iter().collect();
        speakers.sort_unstable_by_key(|&(_, (lines, first))| (Reverse(lines), first));
        let mut names: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for at in 0..self.nodes.len() {
            names
                .entry(self.root(at))
                .or_default()
                .extend(self.nodes[at].names());
        }
        Speaking {
            answering: turns
                .windows(3)
                .filter(|w| w[0] == w[2] && w[0] != w[1])
                .filter_map(|w| Some((w[0]?.min(w[1]?), w[0]?.max(w[1]?))))
                .collect(),
            names: speakers
                .iter()
                .filter_map(|(root, _)| names.remove(root))
                .collect(),
            roots: speakers.into_iter().map(|(root, _)| root).collect(),
        }
    }

    /// Join a short name to the one speaker whose longer name holds it, `Alice` to `Alice Carr`, unless
    /// the two answer each other or a third speaker shares the name.
    fn link_short_names(&mut self) {
        let speaking = self.speaking();
        let styles: Vec<_> = speaking
            .names
            .iter()
            .map(|names| Styles::new(names.iter().copied()))
            .collect();
        let mut joins = Vec::new();
        for (later, b) in styles.iter().enumerate() {
            joins.extend((0..later).find_map(|earlier| {
                let (x, y) = (speaking.roots[earlier], speaking.roots[later]);
                let held = styles[earlier].held(b);
                let alone = |held: &BTreeSet<&str>| {
                    let mut others = (0..styles.len()).filter(|c| ![earlier, later].contains(c));
                    others.all(|c| !styles[c].uses(held))
                };
                (!held.is_empty()
                    && !styles[earlier].clash(b)
                    && !speaking.answer(x, y)
                    && !self.traits[x].conflicts(&self.traits[y], &self.separate)
                    && alone(&held))
                .then_some((x, y))
            }));
        }
        for (x, y) in joins {
            self.join(x, y);
        }
    }

    /// Join `Mr. Bennet's wife` to the one speaker called `Mrs. Bennet`, unless they answer each other.
    fn link_wives(&mut self) {
        let speaking = self.speaking();
        for (names, &wife) in speaking.names.iter().zip(&speaking.roots) {
            let Some(surname) = names.iter().find_map(|name| husband(name)) else {
                continue;
            };
            let mut called = speaking
                .names
                .iter()
                .zip(&speaking.roots)
                .filter(|(names, _)| {
                    names.iter().any(|name| {
                        let words = words(name);
                        words.len() > 1
                            && matches!(words[0].as_str(), "mrs" | "madame" | "mme" | "lady")
                            && words.last() == Some(&surname)
                    })
                });
            if let (Some((_, &named)), None) = (called.next(), called.next()) {
                if !speaking.answer(named, wife) {
                    self.join(named, wife);
                }
            }
        }
    }

    /// Join `the bus driver` to `the driver` when no other speaker is called a driver and the two do
    /// not answer each other.
    fn link_descriptions(&mut self) {
        let speaking = self.speaking();
        let described: Vec<BTreeSet<_>> = speaking
            .names
            .iter()
            .map(|names| {
                names
                    .iter()
                    .filter_map(|name| Description::new(name))
                    .collect()
            })
            .collect();
        let named: Vec<_> = speaking
            .names
            .iter()
            .map(|names| names.iter().any(|name| names_somebody(name)))
            .collect();
        let relation = |at: usize| speaking.names[at].iter().any(|name| is_relation(name));
        for later in 0..described.len() {
            let earlier = (0..later).find(|&earlier| {
                let nouns: BTreeSet<&str> = described[earlier]
                    .iter()
                    .flat_map(|a| described[later].iter().filter(|b| a.holds(b) || b.holds(a)))
                    .map(|description| description.noun.as_str())
                    .collect();
                let mut others = (0..described.len()).filter(|c| ![earlier, later].contains(c));
                !nouns.is_empty()
                    && !speaking.answer(speaking.roots[earlier], speaking.roots[later])
                    && !(named[earlier] && named[later])
                    && !relation(earlier)
                    && !relation(later)
                    && others.all(|c| !described[c].iter().any(|d| nouns.contains(&*d.noun)))
            });
            if let Some(earlier) = earlier {
                self.join(speaking.roots[earlier], speaking.roots[later]);
            }
        }
    }

    /// Join `the captain` to `Captain Brady` when he is the only captain that either system knows.
    fn link_ranks(&mut self) {
        let mut bearers: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for name in self.nodes.iter().flat_map(Node::names) {
            if let Some((rank, surname)) = ranked(name) {
                bearers.entry(rank).or_default().insert(surname);
            }
        }
        let speaking = self.speaking();
        for (names, &at) in speaking.names.iter().zip(&speaking.roots) {
            if names.iter().any(|name| names_somebody(name)) {
                continue;
            }
            let ranks: BTreeSet<_> = names
                .iter()
                .filter_map(|name| rank(&key(name)))
                .filter(|rank| bearers.get(rank).is_some_and(|names| names.len() == 1))
                .collect();
            let mut holders = speaking
                .names
                .iter()
                .zip(&speaking.roots)
                .filter(|(names, _)| {
                    let mut held = names.iter().filter_map(|name| ranked(name));
                    held.any(|(rank, _)| ranks.contains(rank))
                });
            if let (Some((_, &holder)), None) = (holders.next(), holders.next()) {
                if !speaking.answer(at, holder) {
                    self.join(holder, at);
                }
            }
        }
    }

    /// Join a reader identity that is only `she` to the one woman who speaks.
    fn link_pronouns(&mut self) {
        let pronouns: BTreeSet<_> = self
            .of(Source::Reader)
            .filter(|&at| pronoun(self.nodes[at].id, self.nodes[at].aliases).is_some())
            .collect();
        let speaking = self.speaking();
        for &at in &pronouns {
            let root = self.root(at);
            let sex = &self.traits[root].genders;
            let mut others = speaking
                .roots
                .iter()
                .filter(|&&other| !pronouns.contains(&other) && self.traits[other].genders == *sex);
            if let (Some(&only), None) = (others.next(), others.next()) {
                self.join(only, root);
            }
        }
    }

    fn root(&self, mut at: usize) -> usize {
        while self.parent[at] != at {
            at = self.parent[at];
        }
        at
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        if a == b || self.traits[a].conflicts(&self.traits[b], &self.separate) {
            return;
        }
        // Keep the larger side in place, so that repeated merges copy each name a few times at most.
        let (kept, gone) = if self.traits[a].forms.len() >= self.traits[b].forms.len() {
            (a, b)
        } else {
            (b, a)
        };
        self.parent[gone] = kept;
        let gone = std::mem::take(&mut self.traits[gone]);
        self.traits[kept].absorb(gone);
    }

    fn merge(&mut self) {
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for at in 0..self.nodes.len() {
            groups.entry(self.root(at)).or_default().push(at);
        }
        for (root, mut members) in groups {
            members.sort_by_key(|&at| {
                (
                    self.traits[root].declared != Some(at),
                    self.nodes[at].source,
                    Reverse(self.answered[at]),
                    at,
                )
            });
            let head = &self.nodes[members[0]];
            let prefix = match head.source {
                Source::Graph => "g",
                Source::Reader => "r",
            };
            let mut seen = BTreeSet::new();
            let aliases = members
                .iter()
                .flat_map(|&at| self.nodes[at].names())
                .filter(|name| seen.insert(*name))
                .map(str::to_owned)
                .collect();
            let id = format!("{prefix}:{}", head.id);
            self.merged.insert(root, ReaderIdentity { id, aliases });
        }
    }

    /// The person that an ID from either system names, once `link` has run.
    pub(super) fn identity(&self, source: Source, id: &str) -> &ReaderIdentity {
        &self.merged[&self.root(self.index[&(source, id)])]
    }
}

fn titled(word: &str) -> bool {
    is_title(word) || MALE_TITLES.contains(&word) || FEMALE_TITLES.contains(&word)
}

/// Whether a lowercase word before a name is no part of the name itself.
fn leads_a_name(word: &str) -> bool {
    [NOT_GIVEN, MORE_TITLES, PLAIN_TITLES, ENGLISH.honorifics]
        .iter()
        .any(|list| list.contains(&word))
        || titled(word)
}

fn title_gender(title: &str) -> Option<Gender> {
    if MALE_TITLES.contains(&title) {
        Some(Gender::Masculine)
    } else if FEMALE_TITLES.contains(&title) {
        Some(Gender::Feminine)
    } else {
        listed_gender(title)
    }
}

/// The sex of a reader identity that is only a pronoun.
pub(super) fn pronoun_gender(person: &ReaderIdentity) -> Option<Gender> {
    pronoun(&person.id, &person.aliases)
}

fn pronoun(id: &str, aliases: &[String]) -> Option<Gender> {
    let sex = |name: &str| match name.to_lowercase().as_str() {
        "he" | "him" => Some(Gender::Masculine),
        "she" | "her" => Some(Gender::Feminine),
        _ => None,
    };
    let mut names = aliases.iter().map(String::as_str);
    let first = sex(names.next().unwrap_or(id))?;
    names.all(|name| sex(name) == Some(first)).then_some(first)
}

fn full_rank(word: &str) -> &str {
    SHORT_RANKS
        .iter()
        .find(|(short, _)| *short == word)
        .map_or(word, |(_, full)| full)
}

fn rank(word: &str) -> Option<&'static str> {
    let word = full_rank(word);
    RANKS.iter().find(|rank| **rank == word).copied()
}

/// "Captain Brady" as a captain and a surname.
fn ranked(name: &str) -> Option<(&'static str, String)> {
    let mut parts = name.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’' && c != '-');
    let rank = rank(&parts.next()?.to_lowercase())?;
    let rest: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    rest.first()?
        .starts_with(char::is_uppercase)
        .then(|| (rank, rest[rest.len() - 1].to_lowercase()))
}

/// Whether a capitalized word of the text's own name is more than an article or a rank.
fn names_somebody(name: &str) -> bool {
    let mut parts = name.split(|c: char| !c.is_alphanumeric());
    name.starts_with(char::is_uppercase)
        && parts.any(|part| {
            let word = part.to_lowercase();
            part.starts_with(char::is_uppercase)
                && !matches!(
                    word.as_str(),
                    "the" | "a" | "an" | "his" | "her" | "my" | "their"
                )
                && rank(&word).is_none()
        })
}

/// The surname in "Mr. Bennet's wife".
fn husband(name: &str) -> Option<String> {
    let owner = name
        .strip_suffix("'s wife")
        .or_else(|| name.strip_suffix("’s wife"))?;
    words(owner).pop()
}

/// "his cousin" and "Curtis Waring's cousin" say whose, not who.
fn is_relation(name: &str) -> bool {
    let first = name.split(' ').next().unwrap_or_default().to_lowercase();
    matches!(first.as_str(), "his" | "her" | "their" | "my" | "our") || of_another(name)
}

/// "Alice's mother" names Alice, not the mother.
fn of_another(name: &str) -> bool {
    name.contains("'s ") || name.contains("’s ")
}

/// "the assistant professor of history", without its article.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Description {
    noun: String,
    words: BTreeSet<String>,
}

impl Description {
    fn new(name: &str) -> Option<Self> {
        let plain = ["The ", "A ", "An "]
            .iter()
            .find_map(|article| name.strip_prefix(article));
        let plain = plain.unwrap_or(name);
        if plain.contains(char::is_uppercase) || plain.contains('_') || is_relation(name) {
            return None;
        }
        let words = words(key(plain).as_str());
        let linked = |word: &String| {
            ["of", "with", "in", "who", "that", "from", "at", "on"].contains(&word.as_str())
        };
        let end = words
            .iter()
            .skip(1)
            .position(linked)
            .map_or(words.len(), |at| at + 1);
        let noun = words.get(end.checked_sub(1)?)?.clone();
        let one = !words.iter().any(|word| word == "and") && !ANYONE.contains(&noun.as_str());
        one.then(|| Self {
            noun,
            words: words.into_iter().collect(),
        })
    }

    fn holds(&self, other: &Self) -> bool {
        self.noun == other.noun && other.words.is_subset(&self.words)
    }
}

/// "M. Duval" is Monsieur Duval. With more names after it, "M." is an initial.
fn monsieur(name: &str) -> bool {
    name.strip_prefix("M. ")
        .is_some_and(|rest| words(rest).len() == 1)
}

/// The first and last word of a capitalized name of two words or more, without its titles.
fn full_name(name: &str) -> Option<(String, String)> {
    let mut parts = name
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .filter(|part| !part.is_empty())
        .skip_while(|part| leads_a_name(&part.to_lowercase()));
    let (given, surname) = (parts.next()?, parts.last()?);
    // "Van Dorn" is a surname alone.
    if PARTICLES.contains(&given.to_lowercase().as_str()) {
        return None;
    }
    let capital = |part: &str| part.starts_with(char::is_uppercase);
    (capital(given) && capital(surname)).then(|| (given.to_lowercase(), surname.to_lowercase()))
}

/// Whether a given name or initial agrees with one of the others.
fn answers_to(given: &str, others: &BTreeSet<String>) -> bool {
    let initial = |name: &str| name.chars().nth(1).is_none();
    others.contains(given)
        || others.iter().any(|other| {
            (initial(given) || initial(other))
                && (other.starts_with(given) || given.starts_with(other.as_str()))
        })
}

fn words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A name without its articles, punctuation or case.
fn key(name: &str) -> String {
    let words = words(name);
    let articles = words
        .iter()
        .take_while(|word| matches!(word.as_str(), "the" | "a" | "an"))
        .count();
    // A name made only of articles is still a name.
    let start = if articles == words.len() { 0 } else { articles };
    words[start..].join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CastMember;

    fn graph(id: &str, aliases: &[&str]) -> CharacterProfile {
        CharacterProfile {
            id: id.into(),
            aliases: aliases.iter().map(|&alias| alias.into()).collect(),
            gender: None,
            family: Vec::new(),
        }
    }

    fn reader(id: &str, alias: &str) -> ReaderIdentity {
        ReaderIdentity {
            id: id.into(),
            aliases: vec![alias.into()],
        }
    }

    /// The merged ID of every Graph character, then of every reader identity.
    fn merged(
        characters: &[CharacterProfile],
        identities: &[ReaderIdentity],
        shared: &[(&str, &str, usize)],
        opts: &Options,
    ) -> Vec<String> {
        let mut people = People::new(characters, std::iter::empty(), identities, opts);
        people.link(
            &shared.iter().map(|&(g, r, n)| ((g, r), n)).collect(),
            &BTreeMap::new(),
        );
        let known = characters.iter().map(|p| (Source::Graph, p.id.as_str()));
        known
            .chain(identities.iter().map(|p| (Source::Reader, p.id.as_str())))
            .map(|(source, id)| people.identity(source, id).id.clone())
            .collect()
    }

    #[test]
    fn a_name_with_one_owner_joins_every_reader_identity_that_uses_it() {
        let characters = [graph("elizabeth_bennet", &["Elizabeth", "Miss Bennet"])];
        let identities = [reader("1", "elizabeth"), reader("2", "Miss Bennet")];
        let ids = merged(&characters, &identities, &[], &Options::default());
        assert_eq!(ids, ["g:elizabeth_bennet"; 3]);
    }

    /// Whether the reader's first two identities are one person, when the lines come in `order`.
    fn joined(names: &[&str], order: &[usize]) -> bool {
        let ids: Vec<_> = (0..names.len()).map(|at| at.to_string()).collect();
        let named = ids.iter().zip(names);
        let identities: Vec<_> = named.map(|(id, name)| reader(id, name)).collect();
        let answers = order
            .iter()
            .map(|&at| Some((Source::Reader, ids[at].as_str())));
        let opts = Options::default();
        let mut people = People::new(&[], answers, &identities, &opts);
        people.link(&BTreeMap::new(), &BTreeMap::new());
        people.identity(Source::Reader, "0").id == people.identity(Source::Reader, "1").id
    }

    #[test]
    fn a_short_name_joins_the_one_speaker_whose_longer_name_holds_it() {
        for [long, short] in [
            ["Alice Carr", "Alice"],
            ["John Foster", "Mr. Foster"],
            ["Captain Ray Hale", "Hale"],
            ["Van Dorn", "Peter Van Dorn"],
        ] {
            assert!(joined(&[long, short], &[0, 0, 1]), "{long} and {short}");
        }
        for [long, short] in [
            ["Alice Carr", "Alicia"],
            ["John Foster", "Mrs. Foster"],
            ["John Foster", "Old Foster"],
            ["Captain Hale", "Doctor Hale"],
            ["Alice's mother", "Alice"],
            ["Alice Carr", "alice blue gown"],
            ["He", "He"],
            ["Mrs. de Vere", "Miss de Lacy"],
        ] {
            assert!(!joined(&[long, short], &[0, 0, 1]), "{long} and {short}");
        }
        // They answer each other.
        assert!(!joined(&["Alice Carr", "Alice"], &[0, 1, 0]));
        // A third speaker has the name too.
        assert!(!joined(&["Alice Carr", "Carr", "Ben Carr"], &[0, 0, 1, 2]));
        // A name that speaks nothing is left alone.
        assert!(!joined(&["Alice Carr", "Alice"], &[0, 0]));
    }

    #[test]
    fn a_shared_name_needs_lines_that_clearly_favour_one_owner() {
        let characters = [graph("ann_cole", &["Cole"]), graph("max_cole", &["Cole"])];
        let identities = [reader("cole", "Cole")];
        let link =
            |shared: &[_]| merged(&characters, &identities, shared, &Options::default())[2].clone();
        assert_eq!(link(&[]), "r:cole");
        assert_eq!(link(&[("max_cole", "cole", 1)]), "g:max_cole");
        assert_eq!(
            link(&[("ann_cole", "cole", 1), ("max_cole", "cole", 1)]),
            "r:cole"
        );
    }

    #[test]
    fn two_people_the_reader_calls_by_one_name_stay_apart() {
        let characters = [graph("john", &["John"])];
        let identities = [reader("1", "John"), reader("2", "John")];
        let ids = merged(&characters, &identities, &[], &Options::default());
        assert_eq!(ids, ["g:john", "r:1", "r:2"]);
    }

    #[test]
    fn shared_lines_link_at_the_limit_only() {
        let link = |characters: &[CharacterProfile], same, other| {
            let identities = [reader("thekla", "Thekla"), reader("other", "Kurt")];
            let shared = [
                ("mrs_lieders", "thekla", same),
                ("mrs_lieders", "other", other),
            ];
            let ids = merged(characters, &identities, &shared, &Options::default());
            ids[characters.len() - 1] == ids[characters.len()]
        };
        let alone = [graph("mrs_lieders", &[])];
        assert!(!link(&alone, 1, 0));
        assert!(link(&alone, 2, 0));
        let both = [graph("thekla", &["Thekla"]), graph("mrs_lieders", &[])];
        assert!(!link(&both, 2, 0));
        assert!(link(&both, 3, 0));
        assert!(link(&both, 3, 2));
        assert!(!link(&both, 59, 41));
        assert!(link(&both, 60, 40));
        assert!(link(&both, 61, 39));
    }

    #[test]
    fn shared_lines_never_join_people_the_reader_tells_apart() {
        let characters = [
            graph("the officer", &["the officer"]),
            graph("the interpreter", &["the interpreter"]),
        ];
        let identities = [reader("1", "officer"), reader("2", "interpreter")];
        let shared = [("the officer", "2", 9), ("the officer", "1", 1)];
        let ids = merged(&characters, &identities, &shared, &Options::default());
        assert_eq!(ids[0], ids[2]);
        assert_eq!(ids[1], ids[3]);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn conflicts_block_a_merge_through_a_third_identity() {
        let opts = Options::default();
        for [a, b] in [
            ["Mr. Bennet", "Mrs. Bennet"],
            ["Miss Bennet", "Mrs. Bennet"],
            ["Jean Bennet", "Jacques Bennet"],
            ["Hugh Morgan", "William Harker"],
            ["M. Duval", "Mme. Duval"],
            ["Mlle. Duval", "Mme. Duval"],
        ] {
            let characters = [graph("a", &[a]), graph("b", &[b])];
            let shared = [("a", "bennet", 9), ("b", "bennet", 5)];
            let ids = merged(&characters, &[reader("bennet", "Them")], &shared, &opts);
            assert_eq!(ids, ["g:a", "g:b", "g:a"], "{a} and {b}");
        }
        for [a, b] in [
            ["Lizzy Bennet", "Elizabeth Bennet"],
            ["E. Bennet", "Elizabeth Bennet"],
            ["Mister Cole", "John Cole"],
            ["Herr Klein", "Hans Klein"],
        ] {
            let characters = [graph("a", &[a]), graph("b", &[b])];
            let shared = [("a", "them", 9), ("b", "them", 5)];
            let ids = merged(&characters, &[reader("them", "Them")], &shared, &opts);
            assert_eq!(ids, ["g:a"; 3], "{a} and {b}");
        }
    }

    #[test]
    fn the_callers_cast_and_separations_outrank_the_evidence() {
        let characters = [graph("ash", &["Ash"]), graph("rook", &["Rook"])];
        let identities = [reader("ash", "Ash")];
        let shared = [("rook", "ash", 9)];
        let link = |opts: &Options| merged(&characters, &identities, &shared, opts);
        assert_eq!(link(&Options::default()), ["g:ash"; 3]);
        let separate = Options {
            separate: vec![["ASH".into(), "Rook".into()]],
            ..Options::default()
        };
        assert_eq!(link(&separate), ["g:ash", "g:rook", "g:ash"]);
        let member = |id: &str| CastMember {
            id: id.into(),
            aliases: Vec::new(),
        };
        let cast = |ids: &[&str]| Options {
            cast: ids.iter().map(|id| member(id)).collect(),
            ..Options::default()
        };
        assert_eq!(link(&cast(&["ash", "rook"])), ["g:ash", "g:rook", "g:ash"]);
        assert_eq!(link(&cast(&["rook"])), ["g:rook"; 3]);
    }

    #[test]
    fn a_reader_that_answers_i_means_the_narrator() {
        let characters = [graph("narrator", &[])];
        let identities = [reader("1", "I"), reader("2", "the narrator")];
        let ids = merged(&characters, &identities, &[], &Options::default());
        assert_eq!(ids, ["g:narrator"; 3]);
    }

    #[test]
    fn a_description_a_rank_or_a_wife_joins_the_one_speaker_it_fits() {
        for [known, other] in [
            ["the bus driver", "the driver"],
            ["Captain Brady", "the captain"],
            ["Capt. Brady", "The captain"],
            ["Mrs. Bennet", "Mr. Bennet's wife"],
            ["Mrs. Bennet", "she"],
        ] {
            assert!(joined(&[known, other], &[0, 0, 1]), "{known} and {other}");
        }
        for [known, other] in [
            ["the bus driver", "the bus"],
            ["the old man", "the man"],
            ["his cousin", "the cousin"],
            ["Captain Brady", "the doctor"],
            ["Mrs. Bennet", "Mr. Cole's wife"],
            ["Mr. Bennet", "she"],
        ] {
            assert!(!joined(&[known, other], &[0, 0, 1]), "{known} and {other}");
        }
        for names in [
            ["the bus driver", "the driver"],
            ["Captain Brady", "the captain"],
        ] {
            assert!(!joined(&names, &[0, 1, 0]), "{names:?} answer each other");
        }
        // Someone else fits as well.
        let third = [0, 0, 1, 2];
        assert!(!joined(
            &["the bus driver", "the driver", "the cab driver"],
            &third
        ));
        assert!(!joined(&["Mrs. Bennet", "she", "Miss Lucas"], &third));
        // A captain who says nothing is a captain all the same.
        assert!(!joined(
            &["Captain Brady", "the captain", "Captain Cole"],
            &[0, 0, 1]
        ));
    }

    #[test]
    fn whoever_the_reader_hears_say_i_said_is_the_narrator() {
        let characters = [graph("narrator", &[])];
        let identities = [reader("1", "Watson"), reader("2", "Holmes")];
        let told = |lines: &[(Option<&str>, usize)]| {
            let opts = Options::default();
            let mut people = People::new(&characters, std::iter::empty(), &identities, &opts);
            people.link(&BTreeMap::new(), &lines.iter().copied().collect());
            people.identity(Source::Reader, "1").id == "g:narrator"
        };
        assert!(!told(&[(Some("1"), 1)]));
        assert!(told(&[(Some("1"), 2)]));
        assert!(told(&[(Some("1"), 60), (Some("2"), 40)]));
        assert!(!told(&[(Some("1"), 59), (Some("2"), 41)]));
        assert!(!told(&[(Some("1"), 59), (None, 41)]));
    }
}
