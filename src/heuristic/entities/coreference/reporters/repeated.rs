use super::{Nominal, ACTOR_VERBS};
use crate::heuristic::entities::coreference::{
    description_head, description_mention, role_gender, words, Document,
};
use crate::heuristic::{dialogue, entities::EntityCandidate, pack::LanguagePack};
use crate::CharacterProfile;
use std::collections::BTreeMap;

#[derive(Default)]
struct Description {
    spans: Vec<(usize, usize, usize)>,
    conflicting: bool,
    anchored: bool,
    reports: usize,
    introduced: bool,
    unlinked: bool,
}

pub(super) fn link(
    document: &Document<'_>,
    mentions: &[Vec<EntityCandidate>],
    pack: &LanguagePack,
    inside_single: impl Fn([usize; 2]) -> bool,
    groups: &mut BTreeMap<String, Option<Nominal>>,
) {
    let mut repeated = BTreeMap::<(String, &str), Description>::new();
    for (i, (s, row)) in document.sentences.iter().zip(mentions).enumerate() {
        for (start, word) in words(s.text).filter(|(_, w)| w.eq_ignore_ascii_case("another")) {
            let after = start + word.len();
            if !s.quotes.inside(start) && !inside_single([s.start + start, s.start + after]) {
                if let Some((head, end)) = description_head(s.text, after, pack, false) {
                    let name = s.text[after..end]
                        .split_whitespace()
                        .map(str::to_lowercase)
                        .collect::<Vec<_>>()
                        .join(" ");
                    repeated
                        .entry((format!("the {name}"), head))
                        .or_default()
                        .conflicting = true;
                }
            }
        }
        for description in &s.described {
            let ([start, end], key, head) = (description.span, &description.key, description.noun);
            if document.descriptions.contains_key(key)
                || s.quotes.inside(start)
                || inside_single([s.start + start, s.start + end])
                || row
                    .iter()
                    .any(|m| m.start < end && m.end > start && m.normalized != *key)
            {
                continue;
            }
            let surface = &s.text[start..end];
            let next = words(&s.text[end..])
                .next()
                .filter(|(n, _)| s.text[end..end + n].chars().all(char::is_whitespace))
                .map_or("", |(_, w)| w);
            if ["of", "with", "in", "from"].contains(&next) {
                continue;
            }
            let unlinked = !row
                .iter()
                .any(|m| m.start == start && m.end == end && m.normalized == *key);
            let entry = repeated.entry((key.clone(), head)).or_default();
            entry.unlinked |= unlinked;
            let indefinite = !surface
                .split_whitespace()
                .next()
                .unwrap_or("")
                .eq_ignore_ascii_case("the");
            entry.conflicting |= (indefinite && !entry.spans.is_empty())
                || entry.spans.last().is_some_and(|(j, _, _)| i - j > 48);
            entry.introduced |= indefinite;
            entry.reports += usize::from(dialogue::names_quoted_speaker(
                s.text,
                [start, end],
                &s.quotes,
                pack,
            ));
            entry.anchored |= entry.reports > 0
                || ACTOR_VERBS.contains(&next)
                || pack.speech_verbs.contains(&next);
            entry.spans.push((i, start, end));
        }
    }
    for ((key, head), entry) in repeated {
        if entry.conflicting
            || entry.spans.len() < 2
            || entry.spans.first().map(|s| s.0) == entry.spans.last().map(|s| s.0)
        {
            continue;
        }
        let form = key.strip_prefix("the ").unwrap_or(&key);
        if !form.contains(' ')
            && (entry.spans.len() < 3 || !(entry.introduced || entry.reports > 0))
        {
            continue;
        }
        let mut variants = Vec::new();
        if form.contains(' ') {
            let suffix = format!(" {form}");
            for (longer, participant) in groups.iter() {
                if longer != &key
                    && longer.starts_with("the ")
                    && longer.ends_with(&suffix)
                    && !longer
                        .split_whitespace()
                        .any(|w| matches!(w, "other" | "second" | "another"))
                    && participant.as_ref().is_some_and(|p| {
                        p.established
                            && p.mentions.iter().all(|(i, _)| {
                                let near = entry
                                    .spans
                                    .partition_point(|(j, _, _)| *j < i.saturating_sub(6));
                                entry
                                    .spans
                                    .get(near)
                                    .is_some_and(|(j, _, _)| j.abs_diff(*i) <= 6)
                            })
                    })
                {
                    variants.push(longer.clone());
                }
            }
        }
        if variants.is_empty() && (entry.spans.len() == 2 && entry.reports < 2 || !entry.unlinked) {
            continue;
        }
        if !entry.anchored
            && variants.is_empty()
            && !groups
                .get(&key)
                .and_then(Option::as_ref)
                .is_some_and(|p| p.established)
        {
            continue;
        }
        if matches!(groups.get(&key), Some(None)) {
            continue;
        }
        let mut participant = groups.remove(&key).flatten().unwrap_or_else(|| Nominal {
            profile: CharacterProfile {
                id: key.clone(),
                aliases: Vec::new(),
                gender: role_gender(head),
                family: Vec::new(),
            },
            mentions: Vec::new(),
            established: true,
        });
        participant.established = true;
        participant
            .mentions
            .extend(entry.spans.into_iter().map(|(i, start, end)| {
                (
                    i,
                    description_mention(&document.sentences[i], start, end, &key),
                )
            }));
        for variant in variants {
            if let Some(Some(other)) = groups.remove(&variant) {
                participant.profile.aliases.extend(other.profile.aliases);
                participant
                    .mentions
                    .extend(other.mentions.into_iter().map(|(i, mut m)| {
                        m.normalized.clone_from(&key);
                        (i, m)
                    }));
            }
        }
        participant
            .mentions
            .sort_by_key(|(i, m)| (*i, m.start, m.end));
        participant
            .mentions
            .dedup_by_key(|(i, m)| (*i, m.start, m.end));
        for (_, m) in &participant.mentions {
            let full = m.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some((_, bare)) = full.split_once(' ') {
                participant.profile.aliases.push(bare.to_string());
            }
            participant.profile.aliases.push(full);
        }
        participant.profile.aliases.sort();
        participant.profile.aliases.dedup();
        groups.insert(key, Some(participant));
    }
}
