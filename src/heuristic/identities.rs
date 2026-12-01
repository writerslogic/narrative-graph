//! Joins character profiles that name one person: a bare name with its
//! Mr./Monsieur forms (Voss, Mr. Voss, Monsieur Voss) and an untitled
//! diminutive with its full form (Ned, Edward). A female title blocks a join,
//! since a bare surname usually names the man of a household (Okafor is not
//! Mrs. Okafor), and Sir/Lord/Lady stay part of the name because they take
//! given names (Sir Anselm is not Anselm).

use crate::types::{CharacterMention, Dialogue, DocumentAnalysis};
use std::collections::{BTreeMap, BTreeSet};

const MALE_TITLES: &[&str] = &["mr", "mister", "monsieur", "herr", "signor", "señor"];
const FEMALE_TITLES: &[&str] = &[
    "mrs",
    "madame",
    "mme",
    "señora",
    "frau",
    "signora",
    "miss",
    "mademoiselle",
    "mlle",
    "ms",
];
/// English diminutives and the full given name each shortens.
const DIMINUTIVES: &[(&str, &str)] = &[
    ("mike", "michael"),
    ("mick", "michael"),
    ("jake", "jacob"),
    ("bill", "william"),
    ("will", "william"),
    ("willy", "william"),
    ("bob", "robert"),
    ("rob", "robert"),
    ("bobby", "robert"),
    ("tom", "thomas"),
    ("tommy", "thomas"),
    ("dick", "richard"),
    ("rick", "richard"),
    ("harry", "henry"),
    ("hal", "henry"),
    ("ned", "edward"),
    ("ted", "edward"),
    ("teddy", "edward"),
    ("jack", "john"),
    ("johnny", "john"),
    ("jim", "james"),
    ("jimmy", "james"),
    ("jem", "james"),
    ("joe", "joseph"),
    ("sam", "samuel"),
    ("nick", "nicholas"),
    ("ben", "benjamin"),
    ("charlie", "charles"),
    ("fred", "frederick"),
    ("freddy", "frederick"),
    ("tony", "anthony"),
    ("dan", "daniel"),
    ("pat", "patrick"),
    ("lizzy", "elizabeth"),
    ("lizzie", "elizabeth"),
    ("liz", "elizabeth"),
    ("betsy", "elizabeth"),
    ("bess", "elizabeth"),
    ("kitty", "catherine"),
    ("kate", "catherine"),
    ("katie", "catherine"),
    ("fanny", "frances"),
    ("jenny", "jane"),
    ("maggie", "margaret"),
    ("meg", "margaret"),
    ("peggy", "margaret"),
    ("polly", "mary"),
    ("molly", "mary"),
    ("nell", "eleanor"),
    ("nelly", "eleanor"),
    ("sue", "susan"),
    ("susie", "susan"),
    ("annie", "anne"),
    ("nan", "anne"),
];

struct Reduced {
    name: String,
    male: bool,
    female: bool,
}

/// The one-word name every form of a profile reduces to once surname titles
/// are removed, or `None` when the forms disagree or keep several words.
fn reduce<'a>(forms: impl Iterator<Item = &'a str>) -> Option<Reduced> {
    let mut reduced = Reduced {
        name: String::new(),
        male: false,
        female: false,
    };
    for form in forms {
        let lower = form.to_lowercase();
        let mut rest = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|token| !token.is_empty())
            .filter(|token| {
                reduced.male |= MALE_TITLES.contains(token);
                reduced.female |= FEMALE_TITLES.contains(token);
                !MALE_TITLES.contains(token) && !FEMALE_TITLES.contains(token)
            });
        let Some(word) = rest.next() else { continue };
        if rest.next().is_some() || !(reduced.name.is_empty() || reduced.name == word) {
            return None;
        }
        reduced.name = word.to_string();
    }
    (!reduced.name.is_empty()).then_some(reduced)
}

/// Joins the profiles of `document` that name one person and renames every
/// reference to a joined profile after the one that speaks most.
pub(crate) fn join_identities(document: &mut DocumentAnalysis) {
    let reduced: Vec<Option<Reduced>> = document
        .characters
        .iter()
        .map(|p| {
            let id = p.id.replace('_', " ");
            reduce(std::iter::once(id.as_str()).chain(p.aliases.iter().map(String::as_str)))
        })
        .collect();
    let mut parent: Vec<usize> = (0..reduced.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut join = |members: &[usize]| {
        for &m in &members[1..] {
            let (a, b) = (root(&mut parent, members[0]), root(&mut parent, m));
            parent[b] = a;
        }
    };
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut by_full: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, r) in reduced.iter().enumerate() {
        let Some(r) = r else { continue };
        by_name.entry(&r.name).or_default().push(i);
        if !r.male && !r.female {
            let full = DIMINUTIVES
                .iter()
                .find(|(short, _)| *short == r.name)
                .map_or(r.name.as_str(), |(_, full)| full);
            by_full.entry(full).or_default().push(i);
        }
    }
    let female = |i: &usize| reduced[*i].as_ref().is_some_and(|r| r.female);
    for members in by_name.values() {
        if members.len() > 1 && !members.iter().any(female) {
            join(members);
        }
    }
    for members in by_full.values() {
        let names: BTreeSet<_> = members
            .iter()
            .filter_map(|&i| reduced[i].as_ref().map(|r| &r.name))
            .collect();
        if names.len() > 1 {
            join(members);
        }
    }

    let mut spoken: BTreeMap<&str, usize> = BTreeMap::new();
    for line in &document.dialogue.lines {
        if let Some(speaker) = &line.speaker {
            *spoken.entry(speaker).or_default() += 1;
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..parent.len() {
        groups.entry(root(&mut parent, i)).or_default().push(i);
    }
    let characters = &document.characters;
    let mut rename: BTreeMap<String, String> = BTreeMap::new();
    let mut heads = Vec::new();
    for members in groups.values().filter(|m| m.len() > 1) {
        let head = *members
            .iter()
            .max_by(|&&a, &&b| {
                let key = |i: usize| {
                    let id = characters[i].id.as_str();
                    (
                        spoken.get(id).copied().unwrap_or(0),
                        std::cmp::Reverse(id.len()),
                    )
                };
                key(a)
                    .cmp(&key(b))
                    .then_with(|| characters[b].id.cmp(&characters[a].id))
            })
            .expect("a group has members");
        for &m in members {
            if m != head {
                rename.insert(characters[m].id.clone(), characters[head].id.clone());
            }
        }
        heads.push((head, members.clone()));
    }
    if rename.is_empty() {
        return;
    }
    for (head, members) in heads {
        let mut aliases = BTreeSet::new();
        let mut family = Vec::new();
        let mut gender = document.characters[head].gender;
        for m in members {
            let profile = &document.characters[m];
            aliases.extend(profile.aliases.iter().cloned());
            family.extend(profile.family.iter().cloned());
            gender = gender.or(profile.gender);
        }
        let profile = &mut document.characters[head];
        profile.aliases = aliases.into_iter().collect();
        profile.family = family;
        profile.gender = gender;
    }
    let renamed = |id: &mut String| {
        if let Some(head) = rename.get(id.as_str()) {
            id.clone_from(head);
        }
    };
    document.characters.retain(|p| !rename.contains_key(&p.id));
    for profile in &mut document.characters {
        for link in &mut profile.family {
            renamed(&mut link.relative);
        }
        let own = profile.id.clone();
        profile.family.retain(|link| link.relative != own);
        profile
            .family
            .sort_by(|a, b| (&a.role, &a.relative).cmp(&(&b.role, &b.relative)));
        profile.family.dedup();
    }
    document
        .mentions
        .iter_mut()
        .for_each(|m: &mut CharacterMention| renamed(&mut m.id));
    for event in &mut document.events {
        renamed(&mut event.actor);
        if let Some(target) = &mut event.target {
            renamed(target);
        }
    }
    for fact in &mut document.knowledge {
        renamed(&mut fact.actor);
        if let Some(recipient) = &mut fact.recipient {
            renamed(recipient);
        }
    }
    let mut lines = std::mem::take(&mut document.dialogue.lines);
    for line in &mut lines {
        if let Some(speaker) = &mut line.speaker {
            renamed(speaker);
        }
        if let Some(listener) = &mut line.listener {
            renamed(listener);
        }
        if line.listener.is_some() && line.listener == line.speaker {
            line.listener = None;
        }
    }
    document.dialogue = Dialogue::from_lines(lines);
}

#[cfg(test)]
mod tests {
    use super::join_identities;
    use crate::types::{CharacterProfile, Dialogue, DialogueLine, DocumentAnalysis};

    fn profile(id: &str, aliases: &[&str]) -> CharacterProfile {
        CharacterProfile {
            id: id.into(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            gender: None,
            family: Vec::new(),
        }
    }

    fn document(profiles: Vec<CharacterProfile>, speakers: &[&str]) -> DocumentAnalysis {
        let lines = speakers
            .iter()
            .enumerate()
            .map(|(i, s)| DialogueLine {
                speaker: Some(s.to_string()),
                listener: None,
                span: [i * 10, i * 10 + 5],
                spoken_spans: vec![[i * 10, i * 10 + 5]],
            })
            .collect();
        let mut doc = crate::analyze_document("", &crate::Options::default()).expect("empty text");
        doc.characters = profiles;
        doc.dialogue = Dialogue::from_lines(lines);
        doc
    }

    fn ids(document: &DocumentAnalysis) -> Vec<&str> {
        document.characters.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn male_surname_titles_and_diminutives_join_one_person() {
        let mut doc = document(
            vec![
                profile("voss", &["Voss"]),
                profile("mr_voss", &["Mr. Voss"]),
                profile("monsieur_voss", &["Monsieur Voss"]),
                profile("anton_voss", &["Anton Voss"]),
                profile("ned", &["Ned"]),
                profile("edward", &["Edward"]),
            ],
            &["voss", "voss", "mr_voss", "edward", "ned", "ned"],
        );
        join_identities(&mut doc);
        assert_eq!(ids(&doc), ["voss", "anton_voss", "ned"]);
        assert_eq!(
            doc.characters[0].aliases,
            ["Monsieur Voss", "Mr. Voss", "Voss"]
        );
        assert_eq!(doc.characters[2].aliases, ["Edward", "Ned"]);
        let speakers: Vec<_> = doc
            .dialogue
            .lines
            .iter()
            .filter_map(|l| l.speaker.as_deref())
            .collect();
        assert_eq!(
            speakers,
            ["voss", "voss", "voss", "ned", "ned", "ned"]
        );
    }

    #[test]
    fn female_titles_given_name_titles_and_titled_diminutives_stay_apart() {
        let profiles = || {
            vec![
                profile("okafor", &["Okafor"]),
                profile("mrs_okafor", &["Mrs. Okafor"]),
                profile("anselm", &["Anselm"]),
                profile("sir_anselm", &["Sir Anselm"]),
                profile("ned", &["Ned"]),
                profile("sir_edward", &["Sir Edward"]),
                profile("mr_lindqvist", &["Mr. Lindqvist"]),
                profile("mrs_lindqvist", &["Mrs. Lindqvist"]),
            ]
        };
        let mut doc = document(profiles(), &["ned", "anselm"]);
        join_identities(&mut doc);
        assert_eq!(doc.characters, profiles());
    }
}
