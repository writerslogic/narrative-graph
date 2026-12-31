use crate::types::{CastMember, Dialogue, DocumentAnalysis, Options};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MALE_TITLES: &[&str] = &["mr", "mister", "monsieur", "herr", "signor", "señor"];
pub(crate) const FEMALE_TITLES: &[&str] = &[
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

/// How often a full name must be used before it stands for the shorter one the text prefers.
const FULL_NAME_USES: usize = 3;

/// The given and family name that spells out the group's usual name: Harriet Smith for Harriet.
fn fullest(
    characters: &[crate::CharacterProfile],
    members: &[usize],
    head: usize,
    mentions: &BTreeMap<&str, usize>,
    cast: &BTreeSet<&str>,
) -> usize {
    let words = |i: usize| -> Vec<&str> {
        characters[i]
            .id
            .split('_')
            .filter(|word| !super::given::is_title(word))
            .collect()
    };
    let uses = |i: usize| {
        mentions
            .get(characters[i].id.as_str())
            .copied()
            .unwrap_or(0)
    };
    let short = words(head);
    if cast.contains(characters[head].id.as_str()) || short.len() != 1 {
        return head;
    }
    members
        .iter()
        .copied()
        .filter(|&i| {
            let full = words(i);
            full.len() > 1 && full.contains(&short[0]) && uses(i) >= FULL_NAME_USES
        })
        .max_by_key(|&i| (uses(i), std::cmp::Reverse(&characters[i].id)))
        .unwrap_or(head)
}

pub(crate) fn form(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '.' || c == '_')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn with_cast(opts: &Options) -> Cow<'_, Options> {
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

pub(crate) fn separations(opts: &Options) -> Vec<[String; 2]> {
    opts.separate
        .iter()
        .map(|[a, b]| [form(a), form(b)])
        .filter(|[a, b]| !a.is_empty() && !b.is_empty() && a != b)
        .collect()
}

pub(crate) fn keeps_apart(
    a: &BTreeSet<String>,
    b: &BTreeSet<String>,
    separate: &[[String; 2]],
) -> bool {
    separate
        .iter()
        .any(|[x, y]| a.contains(x) && b.contains(y) || a.contains(y) && b.contains(x))
}

pub(crate) fn can_reassign(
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

fn full_name_key(form: &str) -> Option<String> {
    if form.contains(' ') || titled(form, MALE_TITLES) || titled(form, FEMALE_TITLES) {
        return None;
    }
    Some(full_given_name(form).to_string())
}

/// The given name a lowercase diminutive stands for, or the word itself.
pub(crate) fn full_given_name(word: &str) -> &str {
    DIMINUTIVES
        .iter()
        .find(|(short, _)| *short == word)
        .map_or(word, |(_, full)| full)
}

pub(in crate::heuristic) fn claimants(
    own: &BTreeSet<String>,
    members: &[BTreeSet<String>],
) -> Vec<usize> {
    let levels: [fn(&str) -> Option<String>; 3] =
        [|form| Some(form.to_string()), surname_key, full_name_key];
    for key in levels {
        let mine: BTreeSet<String> = own.iter().filter_map(|form| key(form)).collect();
        let matched: Vec<_> = members
            .iter()
            .enumerate()
            .filter(|(_, forms)| {
                forms
                    .iter()
                    .filter_map(|form| key(form))
                    .any(|k| mine.contains(&k))
            })
            .map(|(index, _)| index)
            .collect();
        if !matched.is_empty() {
            return matched;
        }
    }
    Vec::new()
}

fn claimant(own: &BTreeSet<String>, members: &[BTreeSet<String>]) -> Option<usize> {
    match claimants(own, members).as_slice() {
        [id] => Some(*id),
        _ => None,
    }
}

pub(in crate::heuristic) fn cast_forms(opts: &Options) -> Vec<BTreeSet<String>> {
    opts.cast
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
        .collect()
}

pub(crate) fn constrain_redirects(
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
    let members = cast_forms(opts);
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

#[cfg(test)]
pub(crate) fn join_identities(
    document: &mut DocumentAnalysis,
    opts: &Options,
) -> BTreeMap<String, String> {
    join_forcing(document, opts, &[])
}

/// As `join_identities`, also joining each `[from, to]` pair of character ids the caller has shown
/// to be one person, who keeps the second id where it can.
pub(crate) fn join_forcing(
    document: &mut DocumentAnalysis,
    opts: &Options,
    forced: &[[String; 2]],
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
    let named = forms.clone();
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
    for [from, to] in forced {
        let index = |id: &String| document.characters.iter().position(|p| &p.id == id);
        if let (Some(a), Some(b)) = (index(to), index(from)) {
            join(&[a, b]);
        }
    }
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
    let mut mentions: BTreeMap<&str, usize> = BTreeMap::new();
    for m in &document.mentions {
        *mentions.entry(&m.id).or_default() += 1;
    }
    for (full, members) in &by_full {
        let name = |i: usize| reduced[i].as_ref().map_or("", |r| r.name.as_str());
        let id = |i: usize| document.characters[i].id.as_str();
        let uses = |i: usize| mentions.get(id(i)).copied();
        let apart = |i: usize, j: usize| {
            cast.contains(id(i)) && cast.contains(id(j))
                || keeps_apart(&named[i], &named[j], &separate)
        };
        let whole = |i: usize| full.starts_with(name(i));
        // “Molly” and “Polly” are both short for Mary, but one text does not call one person by
        // two unlike nicknames. The full name goes with the one it uses most, leaving out any that
        // the caller holds apart from it.
        let short = members
            .iter()
            .filter(|&&i| !whole(i) && !members.iter().any(|&j| whole(j) && apart(i, j)))
            .max_by_key(|&&i| (uses(i), std::cmp::Reverse(i)))
            .and_then(|&i| name(i).chars().next());
        let one: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| whole(i) || name(i).chars().next() == short)
            .collect();
        if one.iter().map(|&i| name(i)).collect::<BTreeSet<_>>().len() > 1 {
            join(&one);
        }
    }

    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..parent.len() {
        groups.entry(root(&mut parent, i)).or_default().push(i);
    }
    let characters = &document.characters;
    let name = |i: usize| {
        reduced[i]
            .as_ref()
            .map_or(characters[i].id.as_str(), |r| r.name.as_str())
    };
    let variants: BTreeSet<&str> = forced.iter().map(|[from, _]| from.as_str()).collect();
    let mut rename: BTreeMap<String, String> = BTreeMap::new();
    let mut heads = Vec::new();
    for members in groups.values().filter(|m| m.len() > 1) {
        let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
        for &m in members {
            *uses.entry(name(m)).or_default() +=
                mentions.get(characters[m].id.as_str()).unwrap_or(&0);
        }
        let head = *members
            .iter()
            .min_by_key(|&&i| {
                let id = characters[i].id.as_str();
                (
                    !cast.contains(id),
                    !mentions.contains_key(id),
                    variants.contains(id),
                    std::cmp::Reverse(uses[name(i)]),
                    id.len(),
                    id,
                )
            })
            .expect("a group has members");
        let head = fullest(characters, members, head, &mentions, &cast);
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
    crate::heuristic::entities::ids::rewrite_ids(document, &rename, &BTreeSet::new());
    rename
}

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
            line.confidence = None;
            line.possible_speakers.clear();
        }
        if line.listener.as_deref().is_some_and(|l| !ids.contains(l)) {
            line.listener = None;
        }
    }
    document.dialogue = Dialogue::from_lines(lines);
}

#[cfg(test)]
mod tests {
    use super::{constrain_redirects, join_forcing, join_identities};
    use crate::types::{
        CastMember, CharacterMention, CharacterProfile, Dialogue, DialogueLine, DocumentAnalysis,
        MentionKind, Options,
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
                supplied: false,
                confidence: None,
                listener_confidence: None,
                possible_speakers: Vec::new(),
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
    fn a_full_name_heads_its_group_once_the_text_has_used_it_enough() {
        let named = |full_uses: usize| {
            let mut doc = document(
                vec![
                    profile("mira", &["Mira"]),
                    profile("mira_voss", &["Mira Voss"]),
                ],
                &[],
            );
            let used = [("mira", 9), ("mira_voss", full_uses)];
            doc.mentions = used
                .iter()
                .flat_map(|&(id, uses)| std::iter::repeat_n(id, uses))
                .enumerate()
                .map(|(i, id)| CharacterMention {
                    id: id.to_string(),
                    kind: MentionKind::Name,
                    span: [i * 10, i * 10 + 5],
                    confidence: None,
                })
                .collect();
            let pair = ["mira_voss".to_string(), "mira".to_string()];
            join_forcing(&mut doc, &Options::default(), &[pair]);
            ids(&doc).join(" ")
        };
        assert_eq!(named(2), "mira");
        assert_eq!(named(3), "mira_voss");
    }

    #[test]
    fn a_separation_holds_through_a_third_name() {
        let profiles = || {
            vec![
                profile("ted", &["Ted"]),
                profile("edward", &["Edward"]),
                profile("teddy", &["Teddy"]),
            ]
        };
        let mut joined = document(profiles(), &[]);
        join_identities(&mut joined, &Options::default());
        assert_eq!(ids(&joined), ["ted"]);

        let mut doc = document(profiles(), &["teddy"]);
        let opts = Options {
            separate: separate(&[["Ted", "teddy"]]),
            ..Options::default()
        };
        join_identities(&mut doc, &opts);
        assert_eq!(ids(&doc), ["ted", "teddy"]);
        assert_eq!(doc.characters[0].aliases, ["Edward", "Ted"]);
    }

    #[test]
    fn two_unlike_nicknames_are_two_people() {
        let mut doc = document(
            vec![
                profile("ned", &["Ned"]),
                profile("edward", &["Edward"]),
                profile("teddy", &["Teddy"]),
            ],
            &[],
        );
        join_identities(&mut doc, &Options::default());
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
