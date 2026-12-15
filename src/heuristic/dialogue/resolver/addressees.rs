use super::speech::{quote_content, within_nested_quote};
use super::{Occurrence, Options, People, ENGLISH};
use crate::heuristic::{dialogue, dialogue::quotes::is_quote_mark, entities::identities};
use crate::DialogueLine;
use std::collections::BTreeMap;

fn kin(word: &str) -> bool {
    ENGLISH
        .possessive_nouns
        .iter()
        .any(|(noun, _, _)| word.eq_ignore_ascii_case(noun))
}

pub(super) fn read(
    text: &str,
    lines: &[DialogueLine],
    nested: &[[usize; 2]],
    people: &People<'_>,
    options: &Options,
) -> Vec<Option<Occurrence>> {
    let mut forms = BTreeMap::<String, Option<usize>>::new();
    for (id, profile) in people.profiles.iter().enumerate() {
        for alias in &profile.aliases {
            let mut parts = alias.split_whitespace();
            let Some(first) = parts.next() else { continue };
            let last = parts.next_back();
            for part in [Some(first), last].into_iter().flatten() {
                if !part.chars().all(char::is_alphabetic) || part.len() < 2 {
                    continue;
                }
                let form = part.to_lowercase();
                if kin(part) {
                    if first != part || last.is_some() {
                        continue;
                    }
                } else if !part.starts_with(char::is_uppercase) {
                    continue;
                }
                if ENGLISH.honorifics.contains(&form.as_str())
                    || ENGLISH.sentence_openers.contains(&form.as_str())
                {
                    continue;
                }
                forms
                    .entry(form)
                    .and_modify(|owner| {
                        if *owner != Some(id) {
                            *owner = None;
                        }
                    })
                    .or_insert(Some(id));
            }
        }
    }
    lines
        .iter()
        .map(|line| {
            let mut address: Option<Occurrence> = None;
            for (i, &[start, end]) in line.spoken_spans.iter().enumerate() {
                let body = &text[start..end];
                for word in body
                    .split(|c: char| !c.is_alphabetic())
                    .filter(|word| !word.is_empty())
                {
                    let a = word.as_ptr() as usize - text.as_ptr() as usize;
                    let b = a + word.len();
                    let before = text[start..a].trim_end();
                    let after = text[b..end].trim_start();
                    if !(before.ends_with(is_quote_mark)
                        || before.ends_with(',')
                        || quote_content(before).is_empty())
                        || !(after.starts_with(',')
                            || before.ends_with(',') && after.starts_with(['.', '!', '?']))
                        || within_nested_quote(nested, [a, b])
                    {
                        continue;
                    }
                    let next = || {
                        line.spoken_spans
                            .get(i + 1)
                            .and_then(|&[c, d]| quote_content(&text[c..d]).chars().next())
                    };
                    if dialogue::interrupted_subject(before, after, next)
                        || (!word.starts_with(char::is_uppercase) && !kin(word))
                    {
                        continue;
                    }
                    let Some(&Some(id)) = forms.get(&word.to_lowercase()) else {
                        continue;
                    };
                    if address.is_some_and(|prior| prior.id != id) {
                        return None;
                    }
                    if !identities::can_reassign(word, word, &people.profiles[id], options) {
                        continue;
                    }
                    address = Some(Occurrence {
                        id,
                        span: [a, b],
                        direct: true,
                        narrated: true,
                        quoted: true,
                    });
                }
            }
            address
        })
        .collect()
}
