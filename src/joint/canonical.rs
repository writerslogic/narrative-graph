use crate::text::unique;
use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;

use crate::{CharacterMention, CharacterProfile, Gender, MentionKind};

use super::lazy::Lazy;
use super::prior::{majority, FIRST};
use super::scene::{includes, norm, Passage, Span, WORD};

static TITLED: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(?i:mlle|mademoiselle)\.?\s+(?:(?:de|du|des|d['’])\s*)?\p{Lu}[\p{L}-]+(?:[ \t]+(?:de|du|des)\s+\p{Lu}[\p{L}-]+)?\b").unwrap()
});
static ROLES: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:the\s+(?:general|commander|colonel|captain|doctor|officer|governor|president|grandmother|grandmamma|grandfather|grandpapa|aunt|uncle|mother|father|nurse|maid|butler|servant|teacher)|general|grandmother|grandmamma|grandfather|grandpapa|mlle|mademoiselle)\b").unwrap()
});
static SELF_NAME: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:my name is|call me|i am|i['’]m)\s+$").unwrap());

pub(super) fn bare_role(surface: &str) -> Option<&'static str> {
    let surface = norm(surface);
    let word = surface.strip_prefix("the ").unwrap_or(&surface);
    match word {
        "grandmamma" | "grandmother" => Some("grandmother"),
        "grandpapa" | "grandfather" => Some("grandfather"),
        "mademoiselle" | "mlle" => Some("mlle"),
        "general" => Some("general"),
        _ => super::scene::ROLES
            .split_ascii_whitespace()
            .chain(["commander", "colonel", "governor", "president", "butler"])
            .find(|&role| role == word),
    }
}

fn gender(role: &str) -> Option<Gender> {
    match role {
        "mlle" | "grandmother" | "aunt" | "mother" | "maid" => Some(Gender::Feminine),
        "grandfather" | "uncle" | "father" | "butler" => Some(Gender::Masculine),
        _ => None,
    }
}

fn role_only(profile: &CharacterProfile, role: &str) -> bool {
    bare_role(&profile.id) == Some(role)
        && profile
            .aliases
            .iter()
            .all(|alias| bare_role(alias) == Some(role))
}

fn name_surface(surface: &str) -> bool {
    bare_role(surface).is_none()
        && !includes(super::scene::PRONOUNS, &norm(surface))
        && surface.starts_with(char::is_uppercase)
}

pub(super) fn apply(passage: &mut Passage<'_>, clusters: &[Vec<Span>]) {
    let text = passage.source.text;
    let mut names = BTreeMap::<String, BTreeSet<String>>::new();
    let mut by_span = BTreeMap::<Span, BTreeSet<String>>::new();
    for mention in passage.mentions().filter(|m| m.kind == MentionKind::Name) {
        let surface = passage.source.part(mention.span);
        if name_surface(surface) && mention.id != "narrator" {
            names
                .entry(norm(surface))
                .or_default()
                .insert(mention.id.clone());
            by_span
                .entry(mention.span)
                .or_default()
                .insert(mention.id.clone());
        }
    }
    let mut titled = BTreeMap::new();
    for m in TITLED.find_iter(text) {
        let span = passage.source.span([m.start(), m.end()]).unwrap();
        let form = norm(m.as_str());
        let tail = form.split_once(' ').unwrap().1;
        let choices = names.get(&form).or_else(|| names.get(tail));
        let id = match choices {
            Some(ids) if ids.len() == 1 => {
                let id = ids.first().unwrap();
                if passage.profiles[id]
                    .gender
                    .is_some_and(|g| g != Gender::Feminine)
                {
                    continue;
                }
                id.clone()
            }
            Some(_) => continue,
            None => format!("mlle_{}", tail.replace(' ', "_")),
        };
        record(passage, span, &id, Some(Gender::Feminine));
        titled.insert(span, id);
    }

    let mut roles = BTreeMap::<&str, BTreeMap<Span, BTreeSet<String>>>::new();
    for mention in passage
        .mentions()
        .filter(|m| m.kind != MentionKind::Pronoun)
    {
        if let Some(role) = bare_role(passage.source.part(mention.span)) {
            roles
                .entry(role)
                .or_default()
                .entry(mention.span)
                .or_default()
                .insert(mention.id.clone());
        }
    }
    for m in ROLES.find_iter(text) {
        let Some(role) = bare_role(m.as_str()) else {
            continue;
        };
        if !m.as_str().starts_with(char::is_uppercase)
            && !norm(m.as_str()).starts_with("the ")
            && role != "mlle"
        {
            continue;
        }
        let span = passage.source.span([m.start(), m.end()]).unwrap();
        let begins_name = WORD.find(&text[m.end()..]).is_some_and(|next| {
            let gap = &text[m.end()..m.end() + next.start()];
            (gap.chars().all(char::is_whitespace) || role == "mlle" && gap.trim() == ".")
                && next.as_str().starts_with(char::is_uppercase)
        });
        if !begins_name {
            roles.entry(role).or_default().entry(span).or_default();
        }
    }
    let mut fixed = BTreeMap::new();
    let mut redirects = BTreeMap::new();
    for (role, mut mentions) in roles {
        mentions.retain(|&span, _| {
            let prefix = titled
                .range(..=[span[0], usize::MAX])
                .next_back()
                .is_some_and(|(&[a, b], _)| a <= span[0] && span[1] < b);
            !prefix
        });
        let mut anchors = BTreeSet::new();
        let mut genders = BTreeSet::new();
        for id in mentions.values().flatten() {
            let profile = &passage.profiles[id];
            genders.extend(profile.gender);
            if !role_only(profile, role) {
                anchors.insert(id.clone());
            }
        }
        if role == "mlle" {
            anchors.extend(titled.values().cloned());
        }
        for profile in passage.profiles.values().filter(|p| !role_only(p, role)) {
            if profile
                .aliases
                .iter()
                .any(|alias| bare_role(alias) == Some(role))
            {
                anchors.insert(profile.id.clone());
            }
        }
        genders.extend(gender(role));
        if anchors.len() > 1 || genders.len() > 1 || mentions.is_empty() {
            continue;
        }
        let id = anchors.pop_first().unwrap_or_else(|| {
            if passage
                .profiles
                .get(role)
                .map_or(true, |p| role_only(p, role))
            {
                role.to_owned()
            } else {
                format!("role:{role}")
            }
        });
        if passage
            .profiles
            .get(&id)
            .and_then(|p| p.gender)
            .zip(gender(role))
            .is_some_and(|(a, b)| a != b)
        {
            continue;
        }
        for (span, sources) in mentions {
            for source in sources {
                if source != id && role_only(&passage.profiles[&source], role) {
                    redirects.insert(source, id.clone());
                }
            }
            fixed.insert(span, (id.clone(), MentionKind::Description));
            record(passage, span, &id, gender(role));
        }
    }

    let first: Vec<_> = WORD
        .find_iter(text)
        .filter(|m| includes(FIRST, &m.as_str().to_lowercase()))
        .map(|m| passage.source.span([m.start(), m.end()]).unwrap())
        .filter(|[a, _]| !passage.quoted(*a))
        .collect();
    if !first.is_empty() {
        let declarations: BTreeMap<_, _> = passage
            .raw_mentions
            .iter()
            .filter(|m| {
                let [a, b] = m.span;
                m.kind == MentionKind::Name
                    && !passage.quoted(a)
                    && name_surface(passage.source.part(m.span))
                    && SELF_NAME.is_match(passage.source.part([a.saturating_sub(28), a]))
                    && passage
                        .source
                        .part([b, (b + 8).min(passage.source.len())])
                        .trim_start()
                        .starts_with(['.', '!'])
            })
            .map(|m| (m.id.clone(), m.span))
            .collect();
        let stated = unique(declarations.into_iter().collect::<BTreeSet<_>>());
        let mut told_as = BTreeMap::new();
        for m in passage.mentions() {
            if m.kind == MentionKind::Pronoun && first.binary_search(&m.span).is_ok() {
                *told_as.entry(m.id.as_str()).or_default() += 1;
            }
        }
        let existing = told_as
            .into_iter()
            .find(|&(id, count): &(&str, usize)| id != "narrator" && 2 * count > first.len())
            .map(|(id, _)| id.to_owned());
        let named = names.values().flatten().collect::<BTreeSet<_>>();
        let mut votes = BTreeMap::new();
        for cluster in clusters {
            if cluster
                .iter()
                .filter(|span| first.binary_search(span).is_ok())
                .take(2)
                .count()
                < 2
            {
                continue;
            }
            if let Some(id) = unique(
                cluster
                    .iter()
                    .filter_map(|span| by_span.get(span))
                    .flatten()
                    .collect::<BTreeSet<_>>(),
            ) {
                *votes.entry(id).or_default() += 1;
            }
        }
        let stated = stated.filter(|_| existing.is_none()).map(|(id, span)| {
            record(passage, span, &id, None);
            id
        });
        let mut address = BTreeMap::new();
        for pair in passage.lines.windows(2) {
            let [earlier, later] = [&pair[0], &pair[1]];
            if earlier.span[1] > later.span[0] || later.span[0] - earlier.span[1] > 120 {
                continue;
            }
            for (turn, adjacent) in [(earlier, later), (later, earlier)] {
                if turn.speaker.as_deref() == Some("narrator") {
                    if let Some(listener) = adjacent
                        .listener
                        .as_ref()
                        .filter(|id| *id == "narrator" || named.contains(id))
                    {
                        *address.entry(listener).or_default() += 1;
                    }
                }
            }
        }
        let told_of = |id: &str| {
            let mut uses = [0usize; 2];
            for m in &passage.raw_mentions {
                if m.kind == MentionKind::Name && m.id == id {
                    uses[usize::from(passage.quoted(m.span[0]))] += 1;
                }
            }
            id != "narrator" && uses[0] * 20 > (uses[0] + uses[1]) * 3
        };
        votes.retain(|id: &&String, _| !told_of(id));
        address.retain(|id: &&String, _| !told_of(id));
        let id = existing
            .or(stated)
            .or_else(|| {
                majority(&votes, 1)
                    .filter(|id| votes[*id] >= 2)
                    .map(|id| (*id).clone())
            })
            .or_else(|| {
                majority(&address, 0)
                    .filter(|id| address[*id] >= 3)
                    .map(|id| (*id).clone())
            })
            .unwrap_or_else(|| "narrator".to_owned());
        passage.narrator = Some(id.clone());
        for span in first {
            fixed.insert(span, (id.clone(), MentionKind::Pronoun));
        }
        if id != "narrator" {
            passage.profiles.remove("narrator");
            for line in &mut passage.lines {
                for hint in [&mut line.speaker, &mut line.listener] {
                    if hint.as_deref() == Some("narrator") {
                        *hint = Some(id.clone());
                    }
                }
            }
        }
        passage
            .profiles
            .entry(id.clone())
            .or_insert_with(|| CharacterProfile {
                id,
                aliases: Vec::new(),
                gender: None,
                family: Vec::new(),
            });
    }
    for (&span, id) in &titled {
        fixed.insert(span, (id.clone(), MentionKind::Name));
    }
    passage.raw_mentions.retain(|m| {
        !fixed.contains_key(&m.span)
            && !titled
                .range(..=[m.span[0], usize::MAX])
                .next_back()
                .is_some_and(|(&[a, b], _)| a <= m.span[0] && m.span[1] <= b)
    });
    passage
        .raw_mentions
        .extend(fixed.iter().map(|(&span, (id, kind))| CharacterMention {
            id: id.clone(),
            kind: *kind,
            span,
            confidence: None,
        }));
    for m in &mut passage.raw_mentions {
        if let Some(id) = redirects.get(&m.id) {
            m.id.clone_from(id);
        }
    }
    for line in &mut passage.lines {
        for hint in [&mut line.speaker, &mut line.listener]
            .into_iter()
            .flatten()
        {
            if let Some(id) = redirects.get(hint) {
                hint.clone_from(id);
            }
        }
    }
    for (id, target) in redirects {
        if let Some(profile) = passage.profiles.remove(&id) {
            passage
                .profiles
                .get_mut(&target)
                .unwrap()
                .family
                .extend(profile.family);
            for profile in passage.profiles.values_mut() {
                for link in &mut profile.family {
                    if link.relative == id {
                        link.relative.clone_from(&target);
                    }
                }
            }
        }
    }
    passage
        .raw_mentions
        .sort_by(|a, b| (a.span, &a.id).cmp(&(b.span, &b.id)));
    passage.fixed = fixed;
}

fn record(passage: &mut Passage<'_>, span: Span, id: &str, gender: Option<Gender>) {
    let profile = passage
        .profiles
        .entry(id.to_owned())
        .or_insert_with(|| CharacterProfile {
            id: id.to_owned(),
            aliases: Vec::new(),
            gender,
            family: Vec::new(),
        });
    profile.gender = profile.gender.or(gender);
    let alias = passage
        .source
        .part(span)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !profile.aliases.contains(&alias) {
        profile.aliases.push(alias);
    }
}
