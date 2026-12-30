use crate::types::{CastMember, CharacterProfile, Dialogue, DocumentAnalysis, Options};
use std::borrow::Cow;
use std::cmp::Reverse;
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

fn separations(opts: &Options) -> Vec<[String; 2]> {
    opts.separate
        .iter()
        .map(|[a, b]| [form(a), form(b)])
        .filter(|[a, b]| !a.is_empty() && !b.is_empty() && a != b)
        .collect()
}

fn keeps_apart(a: &BTreeSet<String>, b: &BTreeSet<String>, separate: &[[String; 2]]) -> bool {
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
    Some(
        DIMINUTIVES
            .iter()
            .find(|(short, _)| *short == form)
            .map_or(form, |(_, full)| full)
            .to_string(),
    )
}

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

// Cast identities and caller-supplied separations constrain redirects transitively.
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

/// Titles, ranks and kinship words that belong to the name they open when capitalised ("Mr. Bumble",
/// "Lt. Col. Voss", "Aunt Norris"), without periods.
#[rustfmt::skip]
const NAME_TITLES: &[&str] = &[
    "mr", "mister", "mrs", "ms", "miss", "mx", "master", "mistress", "dame",
    "sir", "lord", "lady", "dr", "doctor", "prof", "professor", "judge", "justice", "hon", "honorable",
    "honourable", "mayor", "senator", "governor", "president", "duke", "earl", "baron",
    "father", "reverend", "rev", "monsignor", "msgr", "sister", "bishop", "cardinal",
    "private first class", "pfc", "private", "pvt", "lance corporal", "lcpl", "corporal", "cpl",
    "specialist", "spc", "staff sergeant", "ssgt", "master sergeant", "msgt", "first sergeant", "1stsgt",
    "sergeant major", "sgtmaj", "sergeant", "sgt", "chief petty officer", "cpo", "petty officer", "po",
    "warrant officer", "wo", "ensign", "ens", "lieutenant commander", "lt cmdr", "lieutenant colonel",
    "lt col", "lieutenant general", "lt gen", "1st lt", "2nd lt", "first lieutenant",
    "second lieutenant", "lieutenant", "lt", "captain", "capt", "commander", "cmdr", "major general",
    "maj gen", "major", "maj", "colonel", "col", "brigadier general", "brig gen", "brigadier",
    "general", "gen", "rear admiral", "vice admiral", "admiral", "adm", "officer", "detective", "det",
    "inspector", "insp", "constable", "sheriff", "deputy", "marshal", "trooper", "chief",
    "commissioner", "warden", "firefighter", "head nurse", "nurse", "matron", "midwife", "aunt",
    "auntie", "uncle", "cousin", "grandma", "grandpa", "granny", "nana", "papa", "mama", "mother", "ma",
    "pa", "brother", "sis", "goody", "goodman", "nanny", "nanna", "governess",
    "dean", "chancellor", "provost", "rector", "principal", "headmaster", "headmistress", "coach",
    "magistrate", "attorney", "counselor", "counsellor", "bailiff", "representative", "congressman",
    "congresswoman", "alderman", "ambassador", "ombudsman", "consul", "minister", "premier",
    "vice president", "secretary", "assistant", "pastor", "vicar", "curate", "deacon", "canon",
    "chaplain", "archbishop", "pope", "saint", "st", "elder", "rabbi", "cantor", "imam", "sheikh",
    "ayatollah", "mullah", "swami", "guru", "lama", "sensei", "roshi", "monk", "abbot", "abbess",
    "king", "queen", "prince", "princess", "emperor", "empress", "tsar", "czar", "sultan", "emir",
    "maharajah", "duchess", "marquess", "marquis", "marchioness", "count", "countess", "viscount",
    "viscountess", "baroness", "laird", "thane", "squire", "knight", "chevalier", "skipper",
    "first mate", "mate", "bosun", "boatswain", "purser", "steward", "pilot", "copilot",
];

/// Foreign courtesy titles. They belong to the name only of a person the text mostly calls by them
/// ("Monsieur Rigaud", "Don Quixote"), not of one it seldom does ("Monsieur John").
#[rustfmt::skip]
const FOREIGN_TITLES: &[&str] = &[
    "monsieur", "madame", "mme", "mademoiselle", "mlle", "señor", "senor", "sr", "señora", "senora",
    "sra", "señorita", "senorita", "srta", "don", "doña", "dona", "dom", "herr", "frau", "fräulein",
    "fraulein", "signor", "signora", "signorina",
];

/// Titles that are never a given or middle name, so a word before one is not part of the name.
const COURTESY_TITLES: &[&str] = &["mr", "mister", "mrs", "ms", "miss", "mx", "dr", "sir"];

/// Suffixes that belong to the name they close, without periods.
const NAME_SUFFIXES: &[&str] = &[
    "phd", "ph d", "md", "m d", "esq", "esquire", "jr", "sr", "ii", "iii", "iv", "v", "vi", "vii",
    "viii", "ix", "x", "xi", "xii", "xiii", "xiv", "xv", "xvi", "sahib", "memsahib",
];

/// Words before a name that are not part of it ("Old Bill", "Poor Frances", "O Rachael").
#[rustfmt::skip]
const EPITHETS: &[&str] = &[
    "old", "young", "little", "poor", "dear", "dearest", "darling", "good",
    "sweet", "o", "oh", "the", "messr", "messrs", "mmes",
];

/// The least share of a person's written names that must carry a title for it to name them.
const MIN_TITLED_PERCENT: usize = 5;
const MIN_FOREIGN_TITLED_PERCENT: usize = 50;

struct PersonName {
    /// The words between any titles or epithets and any suffix, or every word when none is left.
    words: Vec<String>,
    titled: bool,
    /// The title is one of `FOREIGN_TITLES`.
    foreign: bool,
    /// Another word was read together with the title ("Arrest Mr. Inglethorp").
    overread: bool,
}

/// The most words in an entry of `phrases` that opens `words`.
fn opening(words: &[String], phrases: &[&str]) -> usize {
    (1..=words.len().min(3))
        .rev()
        .find(|&n| phrases.contains(&words[..n].join(" ").as_str()))
        .unwrap_or(0)
}

/// Reads an ID, with `aliases` for the case its title was written in: "the governess" describes a
/// person, "Governess Voss" names one. `opener` says the first word only opened a sentence.
fn person_name(id: &str, aliases: &[String], opener: bool) -> PersonName {
    let words: Vec<String> = id
        .split('_')
        .map(|word| word.replace('.', ""))
        .filter(|word| !word.is_empty())
        .collect();
    let own = form(id);
    let capitalised = aliases
        .iter()
        .filter(|alias| form(alias) == own)
        .all(|alias| !alias.starts_with(char::is_lowercase));
    let first = usize::from(opener && words.len() > 1);
    let (mut start, mut titled, mut foreign) = (first, false, false);
    loop {
        let native = opening(&words[start..], NAME_TITLES);
        let title = native.max(opening(&words[start..], FOREIGN_TITLES));
        foreign |= title > native;
        titled |= capitalised && start == first && title > 0;
        let skip = title.max(opening(&words[start..], EPITHETS));
        if skip == 0 {
            break;
        }
        start += skip;
    }
    let lead = start;
    if let Some(title) = words
        .iter()
        .rposition(|word| COURTESY_TITLES.contains(&word.as_str()))
    {
        start = start.max(title + 1);
    }
    let end = (start + 1..words.len())
        .find(|&i| i + opening(&words[i..], NAME_SUFFIXES) == words.len())
        .unwrap_or(words.len());
    if start >= words.len() {
        // Only titles and epithets ("Poor Mr.").
        return PersonName {
            words: words[words.len() - 1..].to_vec(),
            titled: false,
            foreign,
            overread: false,
        };
    }
    PersonName {
        titled: titled || end < words.len(),
        foreign,
        overread: first > 0 || lead < start,
        words: words[start..end].to_vec(),
    }
}

/// The member that names a merged person: a cast member's ID, or else the fullest name, by name words,
/// their length, and then a title or suffix; among titled forms the commonest, then the longest. A
/// full name read together with the word before it ("Finally John Cavendish") yields to the full name
/// itself when that is the commoner form. `openers` are the IDs whose first word only opened a
/// sentence, and `written` counts the mentions spelled as each ID; a title the text seldom gives the
/// person ("Sir Edmund" for Edmund) does not count.
fn fullest_name<'a>(
    members: &[&'a CharacterProfile],
    cast: &BTreeSet<&str>,
    written: &BTreeMap<&str, usize>,
    openers: &BTreeSet<&str>,
) -> Option<&'a str> {
    let uses = |id: &str| written.get(id).copied().unwrap_or(0);
    let total: usize = members.iter().map(|p| uses(&p.id)).sum();
    let names: Vec<PersonName> = members
        .iter()
        .map(|p| {
            let mut name = person_name(&p.id, &p.aliases, openers.contains(p.id.as_str()));
            let least = if name.foreign {
                MIN_FOREIGN_TITLED_PERCENT
            } else {
                MIN_TITLED_PERCENT
            };
            name.titled &= uses(&p.id) * 100 >= total * least && !(name.foreign && total == 0);
            name
        })
        .collect();
    members
        .iter()
        .zip(&names)
        .min_by_key(|(profile, name)| {
            let id = profile.id.as_str();
            let overread = name.overread
                || members.iter().zip(&names).any(|(other, full)| {
                    full.words.len() > 1
                        && name.words.len() > full.words.len()
                        && name.words.ends_with(&full.words)
                        && uses(&other.id) > uses(id)
                });
            let letters: usize = name.words.iter().map(|word| word.chars().count()).sum();
            let (common, length) = if name.titled {
                (uses(id), id.len())
            } else {
                (0, usize::MAX - id.len())
            };
            (
                !cast.contains(id),
                overread,
                Reverse(name.words.len()),
                Reverse(letters),
                !name.titled,
                Reverse(common),
                Reverse(length),
                id,
            )
        })
        .map(|(profile, _)| profile.id.as_str())
}

#[cfg(test)]
pub(crate) fn join_identities(
    document: &mut DocumentAnalysis,
    opts: &Options,
) -> BTreeMap<String, String> {
    join_forcing("", document, opts, &[])
}

/// As `join_identities`, also joining each `[from, to]` pair of character ids the caller has shown to be one person.
pub(crate) fn join_forcing(
    text: &str,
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
    let mut written: BTreeMap<&str, usize> = BTreeMap::new();
    for mention in &document.mentions {
        let spelled = text.get(mention.span[0]..mention.span[1]).unwrap_or("");
        if form(spelled) == form(&mention.id) {
            *written.entry(&mention.id).or_default() += 1;
        }
    }
    let openers = super::names::sentence_openers(
        text,
        &document.mentions,
        groups
            .values()
            .filter(|m| m.len() > 1)
            .flatten()
            .map(|&i| characters[i].id.as_str()),
    );
    let mut rename: BTreeMap<String, String> = BTreeMap::new();
    let mut heads = Vec::new();
    for members in groups.values().filter(|m| m.len() > 1) {
        let profiles: Vec<&CharacterProfile> = members.iter().map(|&i| &characters[i]).collect();
        let name = fullest_name(&profiles, &cast, &written, &openers).expect("a group has members");
        let head = *members
            .iter()
            .find(|&&i| characters[i].id == name)
            .expect("the name is a member's");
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
        }
        if line.listener.as_deref().is_some_and(|l| !ids.contains(l)) {
            line.listener = None;
        }
    }
    document.dialogue = Dialogue::from_lines(lines);
}

#[cfg(test)]
mod tests {
    use super::{constrain_redirects, form, fullest_name, join_identities};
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
        assert_eq!(ids(&doc), ["mr_voss", "ivo_voss", "edward"]);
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
            ["mr_voss", "mr_voss", "mr_voss", "edward", "edward", "edward"]
        );
    }

    #[test]
    fn a_merged_person_takes_the_fullest_name() {
        let uses = BTreeMap::from([
            ("john_cavendish", 40),
            ("finally_john_cavendish", 1),
            ("mrs_norris", 90),
            ("aunt_norris", 5),
            ("edmund", 100),
            ("sir_edmund", 2),
            ("poirot", 60),
            ("monsieur_poirot", 20),
            ("rigaud", 10),
            ("monsieur_rigaud", 30),
        ]);
        let openers = BTreeSet::from(["except_jake", "cold-hearted_elinor", "o_mr_harthouse"]);
        for (names, fullest) in [
            (&["Old Bill", "Bill Gorton"][..], "bill_gorton"),
            (&["Ned", "Edward"], "edward"),
            (&["Monsieur Voss", "Voss", "Mr. Voss"], "mr_voss"),
            (&["Mr. Voss", "Ivo Voss", "Mr. Ivo Voss"], "mr_ivo_voss"),
            (&["Mr. Voss", "Ivo Voss"], "ivo_voss"),
            (&["Voss", "Honorable Voss"], "honorable_voss"),
            (&["Lt. Col. Voss", "Voss"], "lt_col_voss"),
            (&["Private First Class Voss", "Ivo Voss"], "ivo_voss"),
            (&["Ivo Voss", "Ivo Voss Jr."], "ivo_voss_jr"),
            (&["Ivo Voss", "Ivo van der Voss"], "ivo_van_der_voss"),
            (&["James Earl Voss", "James Voss"], "james_earl_voss"),
            (&["Aunt Norris", "Mrs. Norris"], "mrs_norris"),
            (&["governess Voss", "Voss"], "voss"),
            (&["Governess Voss", "Voss"], "governess_voss"),
            (&["Arrest Mr. Voss", "Mr. Voss"], "mr_voss"),
            (&["Poor Eleanor", "Eleanor"], "eleanor"),
            (&["Except Jake", "Jake"], "jake"),
            (&["Cold-hearted Elinor", "Elinor"], "elinor"),
            (
                &["O Mr. Harthouse", "Mr. Harthouse", "Harthouse"],
                "mr_harthouse",
            ),
            (&["Sir Edmund", "Edmund"], "edmund"),
            (&["Monsieur Poirot", "Poirot"], "poirot"),
            (&["Monsieur Rigaud", "Rigaud"], "monsieur_rigaud"),
            (&["Vice President Voss", "Voss"], "vice_president_voss"),
            (&["Henry", "Henry VIII"], "henry_viii"),
            (&["Poor Mr.", "Mr."], "mr"),
            (
                &[
                    "Old John",
                    "Monsieur John",
                    "Finally John Cavendish",
                    "John Cavendish",
                ],
                "john_cavendish",
            ),
        ] {
            let profiles: Vec<_> = names
                .iter()
                .map(|name| profile(&form(&name.replace('.', "")).replace(' ', "_"), &[name]))
                .collect();
            let members: Vec<_> = profiles.iter().collect();
            assert_eq!(
                fullest_name(&members, &BTreeSet::new(), &uses, &openers),
                Some(fullest),
                "{names:?}"
            );
        }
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
        assert_eq!(ids(&joined), ["edward"]);

        let mut doc = document(profiles(), &["teddy"]);
        let opts = Options {
            separate: separate(&[["Ned", "teddy"]]),
            ..Options::default()
        };
        join_identities(&mut doc, &opts);
        assert_eq!(ids(&doc), ["edward", "teddy"]);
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
