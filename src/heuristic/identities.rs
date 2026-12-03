//! Which character profiles name one person.
//!
//! The rules join a bare name with its Mr./Monsieur forms (Voss, Mr. Voss,
//! Monsieur Voss) and an untitled diminutive with its full form (Ned, Edward).
//! A female title blocks a join, since a bare surname usually names the man of
//! a household (Okafor is not Mrs. Okafor), and Sir/Lord/Lady stay part of the
//! name because they take given names (Sir Anselm is not Anselm). A caller's
//! cast fixes the id of each person it lists, and the caller's separations
//! keep two names apart however the rules would join them.

use crate::types::{CastMember, CharacterMention, Dialogue, DocumentAnalysis, Options};
use std::borrow::Cow;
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

/// `name` lowercased, with periods, underscores and runs of whitespace read
/// as one space: "Mr. Voss", "mr voss" and "mr_voss" are one form.
pub(super) fn form(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '.' || c == '_')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `opts` with each cast alias added to `aliases`, keyed as the entity reader
/// spells a surface form: without periods, so "Mr. Voss" is keyed "Mr Voss".
pub(super) fn with_cast(opts: &Options) -> Cow<'_, Options> {
    if opts.cast.is_empty() {
        return Cow::Borrowed(opts);
    }
    let mut owners: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for member in &opts.cast {
        for alias in &member.aliases {
            let separator =
                |c: char| c.is_whitespace() || c == '.' && alias.chars().any(char::is_uppercase);
            let key = alias
                .split(separator)
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if !key.is_empty() {
                owners.entry(key).or_default().insert(&member.id);
            }
        }
    }
    let mut options = opts.clone();
    for (key, ids) in owners {
        if let [id] = ids.into_iter().collect::<Vec<_>>()[..] {
            options.aliases.entry(key).or_insert_with(|| id.to_string());
        }
    }
    Cow::Owned(options)
}

/// The caller's separations as forms.
fn separations(opts: &Options) -> Vec<[String; 2]> {
    opts.separate
        .iter()
        .map(|[a, b]| [form(a), form(b)])
        .filter(|[a, b]| !a.is_empty() && !b.is_empty() && a != b)
        .collect()
}

/// Whether joining characters with forms `a` and `b` would join two names
/// that a separation keeps apart.
fn keeps_apart(a: &BTreeSet<String>, b: &BTreeSet<String>, separate: &[[String; 2]]) -> bool {
    separate
        .iter()
        .any(|[x, y]| a.contains(x) && b.contains(y) || a.contains(y) && b.contains(x))
}

pub(super) fn can_reassign(
    surface: &str,
    id: &str,
    target: &crate::CharacterProfile,
    opts: &Options,
) -> bool {
    if target.id != id && opts.cast.iter().any(|member| member.id == id) {
        return false;
    }
    if opts.separate.is_empty() || target.id == id {
        return true;
    }
    let own = BTreeSet::from([form(surface), form(id)]);
    let other = std::iter::once(&target.id)
        .chain(&target.aliases)
        .map(|name| form(name))
        .collect();
    !keeps_apart(&own, &other, &separations(opts))
}

fn titled(form: &str, titles: &[&str]) -> bool {
    form.split(' ').any(|word| titles.contains(&word))
}

/// `form` without its leading surname titles, unless a female title marks it.
fn surname_key(form: &str) -> Option<String> {
    if titled(form, FEMALE_TITLES) {
        return None;
    }
    let rest: Vec<_> = form
        .split(' ')
        .skip_while(|word| MALE_TITLES.contains(word))
        .collect();
    (!rest.is_empty()).then(|| rest.join(" "))
}

/// The full given name an untitled one-word form shortens, or the form itself.
fn full_name_key(form: &str) -> Option<String> {
    if form.contains(' ') || titled(form, MALE_TITLES) || titled(form, FEMALE_TITLES) {
        return None;
    }
    Some(
        DIMINUTIVES
            .iter()
            .find(|(short, _)| *short == form)
            .map_or(form, |(_, full)| full)
            .to_string(),
    )
}

/// The one cast member whose forms match `own`: exactly, else once surname
/// titles are set aside, else through a diminutive. Two members matching at
/// the first level that matches at all leave the character to neither.
fn claimant(own: &BTreeSet<String>, members: &[BTreeSet<String>]) -> Option<usize> {
    let levels: [fn(&str) -> Option<String>; 3] =
        [|form| Some(form.to_string()), surname_key, full_name_key];
    for key in levels {
        let mine: BTreeSet<String> = own.iter().filter_map(|form| key(form)).collect();
        let mut matched = members.iter().enumerate().filter(|(_, forms)| {
            forms
                .iter()
                .filter_map(|form| key(form))
                .any(|k| mine.contains(&k))
        });
        match (matched.next(), matched.next()) {
            (Some((member, _)), None) => return Some(member),
            (Some(_), Some(_)) => return None,
            (None, _) => {}
        }
    }
    None
}

/// Rewrites `redirects`, the joins coreference made between the ids of one
/// document, so that no id gathers two names a separation keeps apart and
/// every id a cast member claims leads to the member's id. `forms` holds the
/// forms each id was read from.
pub(super) fn constrain_redirects(
    redirects: &mut BTreeMap<String, String>,
    forms: &BTreeMap<String, BTreeSet<String>>,
    opts: &Options,
) {
    let separate = separations(opts);
    let none = BTreeSet::new();
    let forms_of = |id: &str| forms.get(id).unwrap_or(&none);
    if !separate.is_empty() {
        let mut targets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        redirects.retain(|from, to| {
            let group = targets.entry(to.clone()).or_insert_with(|| {
                let mut group = forms_of(to).clone();
                group.insert(form(to));
                group
            });
            let own = forms_of(from);
            let kept = !keeps_apart(own, group, &separate);
            if kept {
                group.extend(own.iter().cloned());
            }
            kept
        });
    }
    if opts.cast.is_empty() {
        return;
    }
    let mut gathered: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (id, own) in forms {
        let target = redirects.get(id).map_or(id.as_str(), String::as_str);
        gathered
            .entry(target)
            .or_default()
            .extend(own.iter().cloned());
    }
    let members: Vec<BTreeSet<String>> = opts
        .cast
        .iter()
        .map(|member| {
            member
                .aliases
                .iter()
                .map(|alias| form(alias))
                .chain([form(&member.id)])
                .filter(|form| !form.is_empty())
                .collect()
        })
        .collect();
    let mut groups = members.clone();
    for (group, member) in groups.iter_mut().zip(&opts.cast) {
        if let Some(own) = gathered.get(member.id.as_str()) {
            group.extend(own.iter().cloned());
        }
    }
    let cast: BTreeSet<&str> = opts.cast.iter().map(|m| m.id.as_str()).collect();
    let mut claimed = BTreeMap::new();
    for (&id, own) in &gathered {
        if cast.contains(id) {
            continue;
        }
        let Some(member) = claimant(own, &members) else {
            continue;
        };
        if keeps_apart(own, &groups[member], &separate) {
            continue;
        }
        groups[member].extend(own.iter().cloned());
        claimed.insert(id.to_string(), opts.cast[member].id.clone());
    }
    for target in redirects.values_mut() {
        if let Some(member) = claimed.get(target.as_str()) {
            target.clone_from(member);
        }
    }
    for (id, member) in claimed {
        redirects.entry(id).or_insert(member);
    }
}

/// Joins the profiles of `document` that name one person and renames every
/// reference to a joined profile after the group's cast member, or else its
/// shortest id, so that one group takes one id whichever chapter it is read
/// in. No group holds two cast members or two names a separation keeps apart.
pub(crate) fn join_identities(
    document: &mut DocumentAnalysis,
    opts: &Options,
) -> BTreeMap<String, String> {
    let separate = separations(opts);
    let cast: BTreeSet<&str> = opts.cast.iter().map(|m| m.id.as_str()).collect();
    let reduced: Vec<Option<Reduced>> = document
        .characters
        .iter()
        .map(|p| {
            let id = p.id.replace('_', " ");
            reduce(std::iter::once(id.as_str()).chain(p.aliases.iter().map(String::as_str)))
        })
        .collect();
    let mut forms: Vec<BTreeSet<String>> = document
        .characters
        .iter()
        .map(|p| {
            std::iter::once(&p.id)
                .chain(&p.aliases)
                .map(|name| form(name))
                .collect()
        })
        .collect();
    let mut fixed: Vec<bool> = document
        .characters
        .iter()
        .map(|p| cast.contains(p.id.as_str()))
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
            if a == b || fixed[a] && fixed[b] || keeps_apart(&forms[a], &forms[b], &separate) {
                continue;
            }
            parent[b] = a;
            let moved = std::mem::take(&mut forms[b]);
            forms[a].extend(moved);
            fixed[a] |= fixed[b];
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
            .min_by_key(|&&i| {
                let id = characters[i].id.as_str();
                (!cast.contains(id), id.len(), id)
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
        return rename;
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
    for proposition in &mut document.propositions {
        for argument in &mut proposition.arguments {
            if let Some(entity) = &mut argument.entity {
                renamed(entity);
            }
        }
    }
    for fact in &mut document.knowledge {
        renamed(&mut fact.actor);
        if let Some(recipient) = &mut fact.recipient {
            renamed(recipient);
        }
    }
    for lock in &mut document.locks {
        if let Some(actor) = &mut lock.actor {
            renamed(actor);
        }
    }
    for transfer in &mut document.transfers {
        renamed(&mut transfer.giver);
        renamed(&mut transfer.receiver);
    }
    for attribute in &mut document.attributes {
        renamed(&mut attribute.subject);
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
    rename
}

/// Leaves unknown each speaker and listener of `document` outside `cast`.
pub(crate) fn attribute_within_cast(document: &mut DocumentAnalysis, cast: &[CastMember]) {
    if cast.is_empty() {
        return;
    }
    let ids: BTreeSet<&str> = cast.iter().map(|m| m.id.as_str()).collect();
    let mut lines = std::mem::take(&mut document.dialogue.lines);
    for line in &mut lines {
        if line.speaker.as_deref().is_some_and(|s| !ids.contains(s)) {
            line.speaker = None;
            line.tag_span = None;
        }
        if line.listener.as_deref().is_some_and(|l| !ids.contains(l)) {
            line.listener = None;
        }
    }
    document.dialogue = Dialogue::from_lines(lines);
}

#[cfg(test)]
mod tests {
    use super::{constrain_redirects, join_identities};
    use crate::types::{
        CastMember, CharacterProfile, Dialogue, DialogueLine, DocumentAnalysis, Options,
    };
    use std::collections::{BTreeMap, BTreeSet};

    fn member(id: &str, aliases: &[&str]) -> CastMember {
        CastMember {
            id: id.into(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        }
    }

    fn separate(pairs: &[[&str; 2]]) -> Vec<[String; 2]> {
        pairs
            .iter()
            .map(|[a, b]| [a.to_string(), b.to_string()])
            .collect()
    }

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
                tag_span: None,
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
                profile("ivo_voss", &["Ivo Voss"]),
                profile("ned", &["Ned"]),
                profile("edward", &["Edward"]),
            ],
            &["voss", "voss", "mr_voss", "edward", "ned", "ned"],
        );
        join_identities(&mut doc, &Options::default());
        assert_eq!(ids(&doc), ["voss", "ivo_voss", "ned"]);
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
        assert_eq!(speakers, ["voss", "voss", "voss", "ned", "ned", "ned"]);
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
        join_identities(&mut doc, &Options::default());
        assert_eq!(doc.characters, profiles());
    }

    #[test]
    fn a_separation_holds_through_a_third_name() {
        let profiles = || {
            vec![
                profile("ned", &["Ned"]),
                profile("edward", &["Edward"]),
                profile("teddy", &["Teddy"]),
            ]
        };
        let mut joined = document(profiles(), &[]);
        join_identities(&mut joined, &Options::default());
        assert_eq!(ids(&joined), ["ned"]);

        // Ned and Teddy each reach Edward, so keeping them apart has to hold
        // for the group Edward joins, not only for the pair.
        let mut doc = document(profiles(), &["teddy"]);
        let opts = Options {
            separate: separate(&[["Ned", "teddy"]]),
            ..Options::default()
        };
        join_identities(&mut doc, &opts);
        assert_eq!(ids(&doc), ["ned", "teddy"]);
        assert_eq!(doc.characters[0].aliases, ["Edward", "Ned"]);
    }

    #[test]
    fn cast_members_head_their_groups_and_never_join() {
        let mut doc = document(
            vec![
                profile("edward", &["Edward"]),
                profile("ted", &["Ted"]),
                profile("ned", &["Ned"]),
            ],
            &["ned", "ned", "ted"],
        );
        let opts = Options {
            cast: vec![member("edward", &["Edward"]), member("ted", &["Ted"])],
            ..Options::default()
        };
        join_identities(&mut doc, &opts);
        assert_eq!(ids(&doc), ["edward", "ted"]);
        assert_eq!(doc.characters[0].aliases, ["Edward", "Ned"]);
    }

    #[test]
    fn the_cast_claims_names_by_form_title_and_diminutive() {
        let forms: BTreeMap<String, BTreeSet<String>> = [
            ("mr_voss", "mr voss"),
            ("ned", "ned"),
            ("okafor", "okafor"),
            ("mrs_okafor", "mrs okafor"),
            ("vossy", "vossy"),
        ]
        .into_iter()
        .map(|(id, form)| (id.to_string(), BTreeSet::from([form.to_string()])))
        .collect();
        let cast = vec![
            member("ivo_voss", &["Ivo Voss", "Voss"]),
            member("edward", &["Edward"]),
            member("ada_okafor", &["Ada Okafor", "Mrs. Okafor"]),
        ];
        let redirect = |separations: &[[&str; 2]]| {
            let mut redirects = BTreeMap::from([("vossy".to_string(), "mr_voss".to_string())]);
            let opts = Options {
                cast: cast.clone(),
                separate: separate(separations),
                ..Options::default()
            };
            constrain_redirects(&mut redirects, &forms, &opts);
            redirects
        };
        let expected = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        // A bare surname is never the wife's: "okafor" stays its own.
        assert_eq!(
            redirect(&[]),
            expected(&[
                ("mr_voss", "ivo_voss"),
                ("mrs_okafor", "ada_okafor"),
                ("ned", "edward"),
                ("vossy", "ivo_voss"),
            ])
        );
        assert_eq!(
            redirect(&[["Ned", "Edward"], ["Vossy", "Mr. Voss"]]),
            expected(&[("mr_voss", "ivo_voss"), ("mrs_okafor", "ada_okafor")])
        );
    }
}
