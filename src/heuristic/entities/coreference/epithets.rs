use super::{description_mention, person_descriptions, words, Document, ReportedSpeaker};
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::{dialogue, entities::identities, pack::LanguagePack};
use crate::{CharacterProfile, Options};
use std::collections::{BTreeMap, BTreeSet};

impl Document<'_> {
    pub(in crate::heuristic) fn reported_epithets(
        &self,
        mentions: &[Vec<EntityCandidate>],
        pack: &LanguagePack,
        options: &Options,
        inside_single_quote: impl Fn([usize; 2]) -> bool,
    ) -> Vec<ReportedSpeaker> {
        #[derive(Default)]
        struct Form {
            reports: usize,
            distinctive: bool,
            occurrences: Vec<(usize, usize, usize)>,
        }

        let mut forms = BTreeMap::<String, Form>::new();
        for (i, sentence) in self.sentences.iter().enumerate() {
            for (start, end, _, _) in person_descriptions(sentence.text, pack, false) {
                if sentence.quotes.inside(start) {
                    continue;
                }
                let Some(close) = qualifier_end(sentence.text, end, pack) else {
                    continue;
                };
                if inside_single_quote([sentence.start + start, sentence.start + close]) {
                    continue;
                }
                let surface = &sentence.text[start..close];
                let Some((_, label)) = surface.split_once(char::is_whitespace) else {
                    continue;
                };
                if !phrase_boundary(&sentence.text[close..], pack) {
                    continue;
                }
                let report = dialogue::names_quoted_speaker(
                    sentence.text,
                    [start, close],
                    &sentence.quotes,
                    pack,
                );
                let form = forms.entry(identities::form(label)).or_default();
                form.occurrences.push((i, start, close));
                if report {
                    form.reports += 1;
                    let preposed =
                        words(&sentence.text[close..])
                            .next()
                            .is_some_and(|(at, word)| {
                                sentence.text[close..close + at]
                                    .chars()
                                    .all(char::is_whitespace)
                                    && pack
                                        .speech_verbs
                                        .iter()
                                        .any(|v| word.eq_ignore_ascii_case(v))
                            });
                    form.distinctive |=
                        preposed || label.trim_start().starts_with(char::is_uppercase);
                }
            }
        }
        let mut proposals = Vec::new();
        for (key, form) in forms {
            if !form.distinctive || form.reports < 2 {
                continue;
            }
            let full = format!("the {key}");
            if options.aliases.keys().any(|alias| {
                let alias = identities::form(alias);
                alias == key || alias == full
            }) || self.descriptions.contains_key(&full)
            {
                continue;
            }
            let id = key.replace(' ', "_");
            let mut surfaces = BTreeSet::new();
            let mut found = Vec::new();
            for (i, start, end) in form.occurrences {
                let sentence = &self.sentences[i];
                let names = &mentions[i];
                let at = names.partition_point(|m| m.start < start);
                if at > 0 && names[at - 1].end > start {
                    continue;
                }
                let n = names[at..].partition_point(|m| m.start < end);
                if names[at..at + n].iter().any(|m| {
                    m.end > end
                        || options.aliases.contains_key(&m.text)
                        || options.aliases.contains_key(&m.normalized)
                }) {
                    continue;
                }
                let mention = description_mention(sentence, start, end, &id);
                let observed = mention
                    .text
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                surfaces.insert(
                    observed
                        .split_once(' ')
                        .expect("qualified description")
                        .1
                        .to_string(),
                );
                surfaces.insert(observed);
                found.push((i, mention));
            }
            if !found.is_empty() {
                proposals.push(ReportedSpeaker {
                    profile: CharacterProfile {
                        id,
                        aliases: surfaces.into_iter().collect(),
                        gender: None,
                        family: Vec::new(),
                    },
                    mentions: found,
                });
            }
        }
        proposals
    }
}

fn phrase_boundary(tail: &str, pack: &LanguagePack) -> bool {
    let tail = tail.trim_start();
    tail.is_empty()
        || !tail.starts_with(char::is_alphabetic)
        || words(tail).next().is_some_and(|(_, w)| {
            pack.speech_verbs
                .iter()
                .any(|v| crate::heuristic::pack::eq_ci(w, v))
                || w.ends_with("ly")
        })
}

fn qualifier_end(text: &str, head: usize, pack: &LanguagePack) -> Option<usize> {
    let mut tail = words(&text[head..]);
    let (at, preposition) = tail.next()?;
    if !text[head..head + at].chars().all(char::is_whitespace)
        || !["in", "of", "from", "with"]
            .iter()
            .any(|p| preposition.eq_ignore_ascii_case(p))
    {
        return None;
    }
    let mut end = head + at + preposition.len();
    let mut term = tail.next()?;
    let article = ["a", "an", "the"]
        .iter()
        .any(|article| term.1.eq_ignore_ascii_case(article));
    if preposition.eq_ignore_ascii_case("with") && !article {
        return None;
    }
    if article {
        if !text[end..head + term.0].chars().all(char::is_whitespace) {
            return None;
        }
        end = head + term.0 + term.1.len();
        term = tail.next()?;
    }
    if !text[end..head + term.0].chars().all(char::is_whitespace) {
        return None;
    }
    end = head + term.0 + term.1.len();
    if article && !term.1.starts_with(char::is_uppercase) && !phrase_boundary(&text[end..], pack) {
        let (at, word) = tail.next()?;
        if text[end..head + at].chars().all(char::is_whitespace)
            && phrase_boundary(&text[head + at + word.len()..], pack)
        {
            end = head + at + word.len();
        }
    } else if term.1.starts_with(char::is_uppercase) {
        for (at, word) in tail.take(2) {
            if !word.starts_with(char::is_uppercase)
                || !text[end..head + at].chars().all(char::is_whitespace)
            {
                break;
            }
            end = head + at + word.len();
        }
    }
    Some(end)
}
