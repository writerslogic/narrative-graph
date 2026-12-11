use std::collections::{BTreeMap, BTreeSet};

use crate::{CharacterProfile, Gender, MentionKind};

use super::prior::FIRST;
use super::scene::{includes, norm, Passage, Span, WORD};
use super::Assignments;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Name {
    words: Vec<String>,
    title: &'static str,
}

fn title(word: &str) -> &'static str {
    match word {
        "mr" | "mister" | "sir" => "mr",
        "mrs" | "madam" | "lady" => "mrs",
        "miss" | "mlle" | "mademoiselle" => "miss",
        "ms" => "ms",
        "dr" | "doctor" | "professor" | "rev" | "captain" | "general" => "neutral",
        _ => "",
    }
}

pub(super) fn role(word: &str) -> bool {
    includes("man woman boy girl child children mother father aunt uncle brother sister doctor nurse officer captain maid servant gentleman lady artist friend wife husband",word)
}

impl Name {
    fn from_surface(surface: &str) -> Option<Self> {
        if super::canonical::bare_role(surface).is_some() {
            return None;
        }
        let mut words = WORD.find_iter(surface).map(|word| word.as_str()).peekable();
        let honorific = title(&words.peek()?.to_lowercase());
        if !honorific.is_empty() {
            words.next();
        }
        let parts: Vec<_> = words.collect();
        if parts.is_empty()
            || parts.len() > 6
            || parts.iter().any(|part| {
                !part.starts_with(char::is_uppercase) && !includes("de du van von da di", part)
            })
            || role(&parts[0].to_lowercase())
        {
            return None;
        }
        Some(Self {
            words: parts.iter().map(|word| word.to_lowercase()).collect(),
            title: honorific,
        })
    }

    fn known(&self) -> bool {
        self.words.len() > 1 || !self.title.is_empty() && self.title != "neutral"
    }

    fn gender(&self) -> Option<Gender> {
        match self.title {
            "mr" => Some(Gender::Masculine),
            "mrs" | "miss" | "ms" => Some(Gender::Feminine),
            _ => None,
        }
    }

    fn incompatible(&self, other: &Self) -> bool {
        self.gender()
            .zip(other.gender())
            .is_some_and(|(a, b)| a != b)
            || matches!((self.title, other.title), ("mrs", "miss") | ("miss", "mrs"))
            || self.words.len() > 1 && other.words.len() > 1 && self.words != other.words
    }

    fn covers(&self, mention: &Self) -> bool {
        !self.incompatible(mention)
            && (self.words == mention.words
                || mention.words.len() == 1
                    && self.words.iter().any(|part| part == &mention.words[0]))
    }
}

pub(super) fn isolate_named_collisions(
    passage: &mut Passage<'_>,
    overrides: &BTreeMap<String, String>,
) {
    let mut forms = BTreeMap::<String, BTreeSet<Name>>::new();
    for mention in passage
        .mentions()
        .filter(|mention| mention.kind == MentionKind::Name)
    {
        let surface = passage.source.part(mention.span);
        if let Some(form) = Name::from_surface(surface).filter(Name::known) {
            forms.entry(mention.id.clone()).or_default().insert(form);
        }
    }
    let explicit: BTreeSet<_> = overrides.values().map(String::as_str).collect();
    let separated: BTreeMap<_, _> = forms
        .into_iter()
        .filter_map(|(original, forms)| {
            if explicit.contains(original.as_str())
                || !forms
                    .iter()
                    .any(|a| forms.iter().any(|b| a.incompatible(b)))
            {
                return None;
            }
            let named: Vec<_> = forms.into_iter().filter(|form| form.known()).collect();
            passage
                .profiles
                .get_mut(&original)
                .unwrap()
                .aliases
                .retain(|alias| {
                    !Name::from_surface(alias)
                        .is_some_and(|form| named.iter().any(|anchor| anchor.covers(&form)))
                });
            let keys = named
                .into_iter()
                .enumerate()
                .map(|(at, form)| {
                    let id = format!("{original}:anchor:{at}");
                    passage.profiles.insert(
                        id.clone(),
                        CharacterProfile {
                            id: id.clone(),
                            aliases: Vec::new(),
                            gender: form.gender(),
                            family: Vec::new(),
                        },
                    );
                    (form, id)
                })
                .collect::<Vec<_>>();
            Some((original, keys))
        })
        .collect();
    for mention in &mut passage.raw_mentions {
        let Some(names) = separated.get(&mention.id) else {
            continue;
        };
        if mention.kind != MentionKind::Name {
            continue;
        }
        let surface = passage.source.part(mention.span);
        let Some(form) = Name::from_surface(surface) else {
            continue;
        };
        let mut possible = names.iter().filter(|(name, _)| name.covers(&form));
        if let Some((_, id)) = possible.next().filter(|_| possible.next().is_none()) {
            mention.id.clone_from(id);
            let aliases = &mut passage.profiles.get_mut(id).unwrap().aliases;
            if !aliases.iter().any(|alias| alias == surface) {
                aliases.push(surface.to_owned());
            }
        } else {
            mention.kind = MentionKind::Description;
        }
    }
}

fn hint(surface: &str) -> Option<Gender> {
    let word = surface.split_ascii_whitespace().last()?;
    if includes(
        "he him his himself man father uncle brother gentleman husband boy",
        word,
    ) {
        Some(Gender::Masculine)
    } else if includes(
        "she her hers herself woman mother aunt sister wife girl",
        word,
    ) {
        Some(Gender::Feminine)
    } else {
        None
    }
}

fn plural_group(surface: &str) -> bool {
    let mut words = surface.split_ascii_whitespace();
    matches!(
        words.next(),
        Some("the" | "these" | "those" | "both" | "two" | "three")
    ) && words.last().is_some_and(|head| {
        includes(
            "men women boys girls children parents brothers sisters doctors servants",
            head,
        )
    })
}

pub(super) fn protected_first_person(passage: &Passage<'_>, assigned: &Assignments) -> Assignments {
    assigned
        .iter()
        .filter_map(|(&span, (id, kind))| {
            (*kind == MentionKind::Pronoun
                && includes(FIRST, &norm(passage.source.part(span)))
                && passage.quote_anchor(span) == Some(id.as_str()))
            .then(|| (span, (id.clone(), *kind)))
        })
        .collect()
}

pub(super) fn separate_conflicting_clusters(passage: &Passage<'_>, clusters: &mut Vec<Vec<Span>>) {
    let names: Vec<_> = passage
        .mentions()
        .filter(|mention| {
            mention.kind == MentionKind::Name
                && Name::from_surface(passage.source.part(mention.span)).is_some()
        })
        .collect();
    let max_width = names
        .iter()
        .map(|mention| mention.span[1] - mention.span[0])
        .max()
        .unwrap_or(0);
    let anchor = |[a, b]: Span| {
        let first = names.partition_point(|mention| mention.span[0] + max_width <= a);
        let ids: BTreeSet<_> = names[first..]
            .iter()
            .take_while(|mention| mention.span[0] < b)
            .filter(|mention| {
                let [c, d] = mention.span;
                let overlap = b.min(d).saturating_sub(a.max(c));
                overlap * 5 >= 3 * (b.max(d) - a.min(c))
            })
            .map(|mention| mention.id.as_str())
            .collect();
        (ids.len() == 1).then(|| *ids.first().unwrap())
    };
    *clusters = std::mem::take(clusters)
        .into_iter()
        .flat_map(|cluster| {
            let named: Vec<_> = cluster
                .iter()
                .filter_map(|&span| anchor(span).map(|id| (span, id)))
                .collect();
            let ids: BTreeSet<_> = named.iter().map(|(_, id)| *id).collect();
            let narrated: BTreeSet<_> = cluster
                .iter()
                .filter_map(|&span| {
                    if passage.quoted(span[0]) || !includes(FIRST, &norm(passage.source.part(span)))
                    {
                        return None;
                    }
                    passage
                        .mentions_in(span)
                        .find(|mention| {
                            mention.span == span && mention.kind == MentionKind::Pronoun
                        })
                        .map(|mention| mention.id.as_str())
                })
                .collect();
            let out_of_speaker = |span: Span| {
                includes(FIRST, &norm(passage.source.part(span)))
                    && passage.quote_anchor(span).is_some_and(|speaker| {
                        (!narrated.is_empty() && !narrated.contains(speaker))
                            || (!ids.is_empty() && !ids.contains(speaker))
                    })
            };
            let inconsistent = |span: Span| {
                let surface = norm(passage.source.part(span));
                out_of_speaker(span) || !ids.is_empty() && plural_group(&surface)
            };
            if ids.len() <= 1 && !cluster.iter().copied().any(inconsistent) {
                return vec![cluster];
            }
            let mut groups = BTreeMap::<(&str, usize), Vec<Span>>::new();
            for span in cluster {
                let surface = norm(passage.source.part(span));
                let first_person = includes(FIRST, &surface);
                let scene = passage.scene(span[0]);
                if inconsistent(span) {
                    continue;
                }
                let tentative = || {
                    let gender = hint(&surface);
                    named
                        .iter()
                        .filter(|(target, id)| {
                            passage.scene(target[0]) == scene
                                && gender
                                    .zip(passage.profiles[*id].gender)
                                    .map_or(true, |(a, b)| a == b)
                        })
                        .map(|(target, id)| (target[0].abs_diff(span[0]), *id))
                        .min()
                        .map(|(_, id)| id)
                };
                let id = anchor(span).or_else(|| {
                    if first_person && passage.quoted(span[0]) {
                        passage
                            .quote_anchor(span)
                            .filter(|speaker| ids.contains(speaker))
                    } else if first_person {
                        narrated.first().copied().filter(|_| narrated.len() == 1)
                    } else {
                        tentative()
                    }
                });
                if let Some(id) = id {
                    groups.entry((id, 0)).or_default().push(span);
                } else if !first_person || !passage.quoted(span[0]) {
                    groups.entry(("", scene + 1)).or_default().push(span);
                }
            }
            groups
                .into_values()
                .filter(|group| group.len() > 1)
                .collect()
        })
        .collect();
}

#[cfg(test)]
#[path = "constraints_tests.rs"]
mod regression;

#[cfg(test)]
mod tests {
    use super::*;

    fn name(surface: &str) -> Name {
        Name::from_surface(surface).unwrap()
    }

    #[test]
    fn a_shared_surname_or_role_cannot_override_distinct_anchors() {
        assert!(name("Mr. Bennet").incompatible(&name("Mrs. Bennet")));
        assert!(name("Miss Bennet").incompatible(&name("Mrs. Bennet")));
        assert!(name("Elizabeth Bennet").incompatible(&name("Jane Bennet")));
        assert!(name("Elizabeth Bennet").covers(&name("Elizabeth")));
        assert!(Name::from_surface("Father").is_none());
        assert!(Name::from_surface("Mr.").is_none());
        assert_ne!(hint("the mother"), hint("the father"));
        assert!(plural_group("the two sisters"));
        assert!(!plural_group("they"));
    }
}
