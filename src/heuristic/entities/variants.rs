//! Finds one person listed under several names: “Darcy” beside “Mr. Darcy”, “Dorin” beside
//! “Dorin Vale”, or a narrator whom others address by a name the narration never uses.
//!
//! Names alone decide nothing when a family shares them. “Mr. Wexley” beside Charles and Paul
//! Wexley stays apart, and so does any pair the prose names side by side.

use super::coreference::is_family_role;
use super::identities::MALE_TITLES;
use super::names::{is_lady, tells_apart};
use crate::heuristic::pack::{lists, ENGLISH};
use crate::types::{DocumentAnalysis, Gender, MentionKind};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// Two names this close, with no sentence end between them, are named side by side.
const SIDE_BY_SIDE: usize = 200;
/// Fewest mentions for a name whose gender the text never shows.
const UNGENDERED_USES: usize = 5;
/// Fewest mentions for a short name, or for the full name that claims a given name.
const MIN_USES: usize = 3;
/// How many times more often one name is used than another that cannot dispute it.
pub(super) const PROMINENT: usize = 20;
const MALE_RANKS: &[&str] = &[
    "sir",
    "lord",
    "captain",
    "colonel",
    "general",
    "admiral",
    "major",
    "lieutenant",
    "sergeant",
    "reverend",
    "king",
    "prince",
    "count",
    "duke",
    "baron",
    "uncle",
    "father",
    "brother",
];
const NARRATOR_TAGS: usize = 5;
const NARRATOR_ADDRESSES: usize = 5;
const NARRATOR_REPLIES: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Title {
    None,
    Mr,
    Mrs,
    Miss,
    /// A rank, kinship word or epithet, which one person of a family may hold.
    Other,
}

struct Form {
    title: Title,
    /// Whether the title is a rank or kinship word for a man.
    man: bool,
    words: Vec<String>,
}

impl Form {
    fn read(alias: &str) -> Self {
        let mut title = Title::None;
        let mut man = false;
        let mut words: Vec<String> = alias
            .to_lowercase()
            .split(|c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '’' | '-')))
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect();
        let named = words
            .iter()
            .position(|word| {
                man |= MALE_RANKS.contains(&word.as_str());
                let own = match word.as_str() {
                    "miss" | "mademoiselle" | "mlle" => Title::Miss,
                    "mrs" | "madame" | "mme" | "señora" | "frau" | "signora" => Title::Mrs,
                    word if MALE_TITLES.contains(&word) => Title::Mr,
                    word if lists(ENGLISH.honorifics, word)
                        || lists(ENGLISH.honorific_qualifiers, word)
                        || is_family_role(word)
                        || tells_apart(word)
                        || matches!(
                            word,
                            "king"
                                | "queen"
                                | "prince"
                                | "princess"
                                | "count"
                                | "countess"
                                | "duke"
                                | "duchess"
                                | "baron"
                                | "general"
                                | "major"
                                | "saint"
                                | "st"
                                | "old"
                                | "little"
                                | "poor"
                                | "dear"
                        ) =>
                    {
                        Title::Other
                    }
                    _ => return true,
                };
                if title != Title::Other {
                    title = own;
                }
                false
            })
            .unwrap_or(words.len());
        words.drain(..named);
        Self { title, man, words }
    }
}

struct Person<'a> {
    id: &'a str,
    uses: usize,
    /// Uses that spell out more than one word of the name, as “Adela Orrin” does.
    spelled: usize,
    gender: Option<Gender>,
    /// Whether the profile has titles of both genders, as “Mr. and Mrs. John Corwin” leaves it.
    mixed: bool,
    forms: Vec<Form>,
}

impl Person<'_> {
    fn is(&self, gender: Gender) -> bool {
        self.gender == Some(gender) && !self.mixed
    }

    fn unknown(&self) -> bool {
        self.gender.is_none() && !self.mixed
    }

    fn named(&self) -> impl Iterator<Item = &Form> {
        self.forms.iter().filter(|form| !form.words.is_empty())
    }
}

/// Pairs `[less used, more used]` of character IDs that name one person.
pub(crate) fn of_one_person(
    text: &str,
    document: &DocumentAnalysis,
    lines: &[crate::DialogueLine],
) -> Vec<[String; 2]> {
    let mut uses: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for mention in &document.mentions {
        let (all, spelled) = uses.entry(&mention.id).or_default();
        *all += 1;
        let name = &text[mention.span[0]..mention.span[1]];
        *spelled += usize::from(
            mention.kind == MentionKind::Name
                && name.contains(char::is_whitespace)
                && Form::read(name).words.len() > 1,
        );
    }
    let people: Vec<Person<'_>> = document
        .characters
        .iter()
        .map(|profile| {
            let forms: Vec<Form> = profile.aliases.iter().map(|a| Form::read(a)).collect();
            let has = |title| forms.iter().any(|form| form.title == title);
            let lady = forms.iter().any(|form| is_lady(&form.words));
            let (uses, spelled) = uses.get(profile.id.as_str()).copied().unwrap_or_default();
            Person {
                id: &profile.id,
                uses,
                spelled,
                gender: profile.gender.filter(|_| !lady).or_else(|| {
                    if lady {
                        return Some(Gender::Feminine);
                    }
                    forms
                        .iter()
                        .any(|form| form.man)
                        .then_some(Gender::Masculine)
                }),
                mixed: has(Title::Mr) && (has(Title::Mrs) || has(Title::Miss)),
                forms,
            }
        })
        .collect();
    let beside = side_by_side(text, document, &people);
    let mut pairs = shared_names(&people, &beside);
    pairs.extend(narrator_names(text, document, lines, &people));
    pairs
        .into_iter()
        .map(|[from, to]| [people[from].id.to_string(), people[to].id.to_string()])
        .collect()
}

/// How often two characters are named in one stretch of a sentence.
fn side_by_side(
    text: &str,
    document: &DocumentAnalysis,
    people: &[Person<'_>],
) -> BTreeMap<[usize; 2], usize> {
    let index: BTreeMap<&str, usize> = people.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
    let names: Vec<([usize; 2], usize)> = document
        .mentions
        .iter()
        .filter(|m| m.kind == MentionKind::Name)
        .filter_map(|m| Some((m.span, *index.get(m.id.as_str())?)))
        .collect();
    let mut counts = BTreeMap::new();
    for (i, &([_, end], one)) in names.iter().enumerate() {
        for &([start, _], other) in &names[i + 1..] {
            if start <= end {
                continue;
            }
            if start - end >= SIDE_BY_SIDE || ends_sentence(&text[end..start]) {
                break;
            }
            if one != other {
                *counts.entry([one.min(other), one.max(other)]).or_default() += 1;
            }
        }
    }
    counts
}

fn ends_sentence(gap: &str) -> bool {
    gap.char_indices().any(|(at, c)| match c {
        '!' | '?' | '\n' | '“' | '”' | '"' => true,
        '.' => !["Mr", "Mrs", "Dr", "St"]
            .iter()
            .any(|title| gap[..at].ends_with(title)),
        _ => false,
    })
}

fn shared_names(people: &[Person<'_>], beside: &BTreeMap<[usize; 2], usize>) -> Vec<[usize; 2]> {
    use Gender::{Feminine, Masculine};
    let together = |a: usize, b: usize| beside.get(&[a.min(b), a.max(b)]).copied().unwrap_or(0);
    // One chance meeting in a long book does not make two well-used names two people.
    let apart =
        |a: usize, b: usize| together(a, b) * PROMINENT > people[a].uses.min(people[b].uses);
    // Surname to the full names that bear it, each with its given name.
    let mut families: BTreeMap<&str, Vec<(usize, &str)>> = BTreeMap::new();
    let mut bare: BTreeMap<&str, usize> = BTreeMap::new();
    let mut sirs: BTreeMap<&str, usize> = BTreeMap::new();
    let mut misses: BTreeMap<&str, usize> = BTreeMap::new();
    // What the text shows of a given name used alone: Freddy is a man, so “Miss Varley” is not
    // Freddy Varley.
    let mut alone: BTreeMap<&str, Gender> = BTreeMap::new();
    let mut called: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    // Given names that follow “Miss”, as a younger sister's does.
    let mut younger: BTreeSet<&str> = BTreeSet::new();
    for (i, person) in people.iter().enumerate() {
        for form in person.named() {
            if let ([given], Title::Miss) = (form.words.as_slice(), form.title) {
                younger.insert(given);
            }
            // “Mrs. Charles Wexley” gives her husband's name.
            let own_name = form.title != Title::Mrs && !is_lady(&form.words);
            if let ([given, surname], true) = (form.words.as_slice(), own_name) {
                let family = families.entry(surname).or_default();
                if !family.iter().any(|&(member, _)| member == i) {
                    family.push((i, given));
                }
            }
        }
        let mut names = person.named();
        let Some(first) = names.next().filter(|form| form.words.len() == 1) else {
            continue;
        };
        if names.any(|form| form.words.len() != 1) {
            continue;
        }
        let name = first.words[0].as_str();
        if let Some(gender) = person.gender.filter(|_| !person.mixed) {
            alone.entry(name).or_insert(gender);
        }
        if person.named().any(|form| form.words[0] != name) {
            continue;
        }
        if person.named().any(|form| form.title == Title::None) {
            called.entry(name).or_default().push(i);
        }
        let only = |titles: &[Title]| person.named().all(|form| titles.contains(&form.title));
        let has = |title| person.named().any(|form| form.title == title);
        if only(&[Title::None, Title::Mr]) {
            if has(Title::None) {
                bare.insert(name, i);
            }
            if has(Title::Mr) {
                sirs.insert(name, i);
            }
        } else if only(&[Title::Miss]) {
            misses.insert(name, i);
        }
    }

    let mut pairs = Vec::new();
    let mut join = |a: usize, b: usize| {
        if a != b {
            let less = std::cmp::min_by_key(a, b, |&i| (people[i].uses, Reverse(people[i].id)));
            pairs.push([less, a + b - less]);
        }
    };
    // “Darcy” is Mr. Darcy even where a Miss Darcy exists.
    for (name, &short) in &bare {
        if let Some(&titled) = sirs.get(name) {
            if people[short].uses >= MIN_USES && !people[short].is(Feminine) {
                join(short, titled);
            }
        }
    }
    let mut given_names: BTreeMap<&str, Vec<(usize, &str)>> = BTreeMap::new();
    for (surname, family) in &families {
        for &(i, given) in family {
            given_names.entry(given).or_default().push((i, surname));
        }
    }
    let shown = |i: usize, given: &str| {
        let own = people[i].gender.filter(|_| !people[i].mixed);
        own.or_else(|| alone.get(given).copied())
    };
    // Margaret Selby may be spelled out once, yet “Margaret” is on every page. A Katharine
    // Orme named once has no claim to the uses of a well-known Katharine Hale.
    let known = |&(i, given): &(usize, &str)| {
        let better = given_names[given]
            .iter()
            .any(|&(other, _)| people[other].uses > people[i].uses.max(2));
        let alone = called.get(given).filter(|_| !better);
        people[i].uses + alone.map_or(0, |ids| ids.iter().map(|&j| people[j].uses).sum())
    };
    // The only full name that could be meant, with its given name.
    let sole = |family: &[(usize, &'_ str)], opposite: Gender| -> Option<usize> {
        let open = |&&(i, given): &&(usize, &str)| shown(i, given) != Some(opposite);
        let most = family.iter().filter(open).map(&known).max()?;
        // A name seen once or twice beside a principal character does not dispute the family name.
        let fits = || {
            family
                .iter()
                .filter(open)
                .filter(|member| known(member) > 2 || known(member) * PROMINENT > most)
        };
        let givens: BTreeSet<&str> = fits().map(|(_, given)| *given).collect();
        (givens.len() == 1)
            .then(|| fits().max_by_key(|(i, _)| people[*i].uses).map(|(i, _)| *i))
            .flatten()
            .filter(|&i| !people[i].mixed)
    };
    for (surname, family) in &families {
        let given = |i: usize| {
            family
                .iter()
                .find(|(member, _)| *member == i)
                .map_or("", |(_, given)| *given)
        };
        if let Some(full) = sole(family, Feminine) {
            // “Mr. John Knightley” is named in full because “Mr. Knightley” is someone else.
            let titled_full = people[full]
                .named()
                .any(|form| form.title == Title::Mr && form.words.len() == 2);
            let shorts: BTreeSet<usize> = [bare.get(surname), sirs.get(surname)]
                .into_iter()
                .flatten()
                .copied()
                .collect();
            // “Knightley” and “Mr. Knightley” are one man, so what rules out either rules out both.
            let woman = shown(full, given(full)) == Some(Feminine);
            let someone_else = titled_full && sirs.contains_key(surname)
                || shorts
                    .iter()
                    .any(|&short| people[short].is(Feminine) || apart(short, full));
            let known = !people[full].unknown() || people[full].uses >= 2 * UNGENDERED_USES;
            if !woman && !someone_else {
                for short in shorts {
                    if known && (!people[full].unknown() || people[short].uses >= MIN_USES) {
                        join(short, full);
                    }
                }
            }
        }
        if let (Some(&miss), Some(full)) = (misses.get(surname), sole(family, Masculine)) {
            let woman = match shown(full, given(full)) {
                Some(gender) => gender == Feminine,
                None => people[full].uses >= UNGENDERED_USES,
            };
            // Adela Orrin is spelled out once, but “Adela” is everywhere. A “Miss Clara” is a
            // younger sister, so Miss Varley is not the Clara Varley named a few times.
            let claim = if younger.contains(given(full)) {
                people[full].spelled
            } else {
                known(&(full, given(full)))
            };
            let principal = claim * PROMINENT >= people[miss].uses;
            if woman && principal && together(miss, full) <= 1 {
                join(miss, full);
            }
        }
    }
    for (given, bearers) in given_names {
        let Some(&short) = bare.get(given).filter(|_| !families.contains_key(given)) else {
            continue;
        };
        if bearers.iter().any(|(_, surname)| *surname != bearers[0].1) {
            continue;
        }
        let Some(full) = bearers
            .iter()
            .map(|(i, _)| *i)
            .max_by_key(|&i| people[i].uses)
        else {
            continue;
        };
        let opposed = people[short].gender.is_some()
            && people[full].gender.is_some()
            && people[short].gender != people[full].gender;
        if !opposed && !people[full].mixed && people[full].uses >= MIN_USES && !apart(short, full) {
            join(short, full);
        }
    }
    pairs
}

/// The name others call a first-person narrator: one addressed again and again beside the
/// narrator's own lines, hardly used in narration, and never tagged as speaking.
fn narrator_names(
    text: &str,
    document: &DocumentAnalysis,
    lines: &[crate::DialogueLine],
    people: &[Person<'_>],
) -> Option<[usize; 2]> {
    let mut tagged: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    for line in lines {
        if let (Some(speaker), Some([start, end])) = (&line.speaker, line.tag_span) {
            let [all, own] = tagged.entry(speaker).or_default();
            *all += 1;
            *own += usize::from(
                text[start..end]
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| word == "I"),
            );
        }
    }
    let (&narrator, _) = tagged
        .iter()
        .filter(|(_, [_, own])| *own >= NARRATOR_TAGS)
        .max_by_key(|(id, [_, own])| (*own, Reverse(**id)))?;
    let speaks = |j: Option<usize>| {
        j.and_then(|j| lines.get(j))
            .is_some_and(|line| line.speaker.as_deref() == Some(narrator))
    };

    #[derive(Default)]
    struct Use {
        named: usize,
        quoted: usize,
        addressed: usize,
        answered: usize,
    }
    let mut calls: BTreeMap<&str, Use> = BTreeMap::new();
    for mention in &document.mentions {
        if mention.kind != MentionKind::Name || mention.id == narrator {
            continue;
        }
        let [start, end] = mention.span;
        let call = calls.entry(&mention.id).or_default();
        call.named += 1;
        let Some(at) = lines
            .partition_point(|line| line.span[0] <= start)
            .checked_sub(1)
            .filter(|&at| {
                lines[at]
                    .spoken_spans
                    .iter()
                    .any(|&[a, b]| a <= start && start < b)
            })
        else {
            continue;
        };
        call.quoted += 1;
        let before = text[..start].trim_end().chars().next_back();
        let after = text[end..].chars().next();
        if before.map_or(true, |c| ",“\"'!?.—‘".contains(c))
            && after.is_some_and(|c| ",.!?”\"—’;".contains(c))
        {
            call.addressed += 1;
            call.answered += usize::from(speaks(at.checked_sub(1)) || speaks(Some(at + 1)));
        }
    }
    let position = |id: &str| people.iter().position(|person| person.id == id);
    let narrator_at = position(narrator)?;
    let (name, _) = calls
        .into_iter()
        .filter(|(id, call)| {
            call.addressed >= NARRATOR_ADDRESSES
                && call.quoted * 20 >= call.named * 17
                && call.answered >= NARRATOR_REPLIES
                && call.answered * 5 >= call.addressed
                && !tagged.contains_key(id)
        })
        .filter_map(|(id, call)| Some((position(id)?, call)))
        .filter(|&(i, _)| {
            people[i].named().next().is_some()
                && (people[i].gender.is_none()
                    || people[narrator_at].gender.is_none()
                    || people[i].gender == people[narrator_at].gender)
        })
        .max_by_key(|(i, call)| (call.addressed, Reverse(*i)))?;
    // Any name is better than the placeholder of a narrator the text has not named.
    Some(
        if people[narrator_at].named().next().is_none()
            || people[name].uses > people[narrator_at].uses
        {
            [narrator_at, name]
        } else {
            [name, narrator_at]
        },
    )
}
