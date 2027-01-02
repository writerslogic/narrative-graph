use super::links::{quote_at, review_cast, shape, PronounObservation, PronounShape};
use super::literals::{Literals, Occurrences};
use crate::heuristic::{
    entities::{given, identities},
    pack::ENGLISH,
    segment,
};
use crate::{
    prose::{quotation_scopes, QuotationScopes, MAX_TEXT_BYTES},
    Context, Gender, NarrativeGraphError, Result,
};
use std::collections::{BTreeMap, BTreeSet};

/// Literal occurrence of a cast name. Ambiguous case folds have no unique spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CastMention<'a> {
    pub span: [usize; 2],
    pub name: Option<&'a str>,
}

/// Bounded cast evidence with half-open UTF-8 byte ranges in one source.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CastReading<'a> {
    pub names: Vec<CastMention<'a>>,
    pub pronouns: Vec<PronounObservation>,
    pub diagnostics: Vec<String>,
    pub truncated: bool,
}

/// An index for reviewing English pronouns against a supplied cast.
pub struct CastReader<'a> {
    names: Vec<&'a str>,
    groups: Vec<usize>,
    hints: Vec<Option<PronounShape>>,
    literals: Literals,
}

struct Name {
    words: Vec<String>,
    hint: Option<PronounShape>,
    feminine_title: bool,
}

impl Name {
    fn parse(name: &str, given_name: &impl Fn(&str) -> Option<Gender>) -> Self {
        let mut words = name
            .split_whitespace()
            .map(|word| word.trim_matches(['.', ',']).to_lowercase())
            .filter(|word| !word.is_empty())
            .peekable();
        let mut title = None;
        while let Some(word) = words.peek() {
            let word = word.as_str();
            let gender = if identities::MALE_TITLES.contains(&word)
                || ENGLISH.masculine_titles.contains(&word)
            {
                Some(Gender::Masculine)
            } else if identities::FEMALE_TITLES.contains(&word)
                || ENGLISH.feminine_titles.contains(&word)
            {
                Some(Gender::Feminine)
            } else if given::is_title(word) {
                given::gender(word)
            } else if ENGLISH.honorifics.contains(&word)
                || matches!(
                    word,
                    "the" | "this" | "that" | "major" | "general" | "st" | "saint"
                )
            {
                None
            } else {
                break;
            };
            title = title.or(gender);
            words.next();
        }
        let hint = title.or_else(|| words.peek().and_then(|word| given_name(word)));
        Self {
            words: words.collect(),
            hint: hint.map(|gender| match gender {
                Gender::Masculine => PronounShape::Masculine,
                Gender::Feminine => PronounShape::Feminine,
            }),
            feminine_title: title == Some(Gender::Feminine),
        }
    }

    fn compatible(&self, other: &Self) -> bool {
        !self.words.is_empty()
            && !other.words.is_empty()
            && (self.words.starts_with(&other.words) || other.words.starts_with(&self.words))
            && !matches!((self.hint, other.hint), (Some(a), Some(b)) if a != b)
            && !(self.hint.is_none() && other.feminine_title)
            && !(other.hint.is_none() && self.feminine_title)
    }
}

fn group_names(names: &[Name]) -> Vec<usize> {
    let mut groups = (0..names.len()).collect::<Vec<_>>();
    let mut seen = vec![false; names.len()];
    for head in 0..names.len() {
        if seen[head] {
            continue;
        }
        seen[head] = true;
        let mut members = vec![head];
        let mut next = 0;
        while next < members.len() {
            let name = &names[members[next]];
            for i in head + 1..names.len() {
                if !seen[i] && name.compatible(&names[i]) {
                    seen[i] = true;
                    members.push(i);
                }
            }
            next += 1;
        }
        // A common short name must not collapse two different full names.
        if members
            .iter()
            .enumerate()
            .all(|(i, &a)| members[..i].iter().all(|&b| names[a].compatible(&names[b])))
        {
            for member in members {
                groups[member] = head;
            }
        }
    }
    groups
}

impl<'a> CastReader<'a> {
    /// Index names with the document reader's given-name lexicon.
    ///
    /// # Errors
    /// Rejects more than 256 names, duplicates ignoring case, controls, blanks and names over 128 bytes.
    pub fn new(names: &[&'a str]) -> Result<Self> {
        Self::with_given_names(names, given::gender)
    }

    /// Use a caller's given-name lexicon for the first lowercased name after titles.
    ///
    /// # Errors
    /// Applies the same cast checks as [Self::new].
    pub fn with_given_names(
        names: &[&'a str],
        given_name: impl Fn(&str) -> Option<Gender>,
    ) -> Result<Self> {
        let mut seen = BTreeSet::new();
        if names.len() > 256
            || names.iter().any(|name| {
                name.len() > 128
                    || name.trim().is_empty()
                    || name.chars().any(char::is_control)
                    || !seen.insert(name.to_lowercase())
            })
        {
            return Err(NarrativeGraphError::InvalidReaderEvidence);
        }
        let mut names = names.to_vec();
        names.sort_unstable_by_key(|&name| (name.len(), name));
        let parsed: Vec<_> = names
            .iter()
            .map(|name| Name::parse(name, &given_name))
            .collect();
        let groups = group_names(&parsed);
        let mut hints = vec![None; names.len()];
        for (&group, name) in groups.iter().zip(parsed) {
            hints[group] = hints[group].or(name.hint);
        }
        Ok(Self {
            literals: Literals::new(&names),
            names,
            groups,
            hints,
        })
    }

    /// Map each spelling to the shortest unambiguous member of its group.
    pub fn identities(&self) -> impl Iterator<Item = (&'a str, &'a str)> + '_ {
        self.names
            .iter()
            .zip(&self.groups)
            .map(|(&name, &group)| (name, self.names[group]))
    }

    fn scan(&self, text: &str, context: &Context) -> Result<(Occurrences, QuotationScopes)> {
        context.proceed()?;
        if text.len() > MAX_TEXT_BYTES {
            return Err(NarrativeGraphError::TextTooLong {
                length: text.len(),
                limit: MAX_TEXT_BYTES,
            });
        }
        let quotes =
            quotation_scopes(text).map_err(|_| NarrativeGraphError::InvalidReaderEvidence)?;
        Ok((self.literals.scan(text, context)?, quotes))
    }

    /// Review literal names and pronouns using only the supplied agreement hints.
    /// Disagreeing hints leave an alias group undecided. Plural forms require an explicit hint.
    ///
    /// # Errors
    /// Rejects unknown cast keys, source or quotation limits and cancellation.
    pub fn read(
        &self,
        text: &str,
        hints: &BTreeMap<&str, PronounShape>,
        context: &Context,
    ) -> Result<CastReading<'a>> {
        let mut profiles = BTreeMap::new();
        let mut matched = 0;
        for (name, head) in self.identities() {
            if let Some(&hint) = hints.get(name) {
                matched += 1;
                profiles
                    .entry(head)
                    .and_modify(|prior| {
                        if *prior != Some(hint) {
                            *prior = None;
                        }
                    })
                    .or_insert(Some(hint));
            }
        }
        if matched != hints.len() {
            return Err(NarrativeGraphError::InvalidReaderEvidence);
        }
        let (found, quotes) = self.scan(text, context)?;
        let grouped = found
            .names
            .iter()
            .map(|&(span, id)| (span, id.map(|i| self.names[self.groups[i]])))
            .collect();
        let mut pronouns = review_cast(text, grouped, &found.pronouns, profiles, &quotes, context)?;
        let names: Vec<_> = found
            .names
            .into_iter()
            .map(|(span, id)| CastMention {
                span,
                name: id.map(|i| self.names[i]),
            })
            .collect();
        // Resolve competition by group, then report the spelling actually linked.
        for i in 0..pronouns.len() {
            let (prior, rest) = pronouns.split_at_mut(i);
            let link = &mut rest[0];
            if let Some(span) = link.antecedent {
                let spelling = if link.basis == super::LinkBasis::PreviousPronoun {
                    prior
                        .binary_search_by_key(&span, |item| item.span)
                        .ok()
                        .and_then(|j| prior[j].character.as_deref())
                } else {
                    names
                        .binary_search_by_key(&span, |item| item.span)
                        .ok()
                        .and_then(|j| names[j].name)
                }
                .ok_or(NarrativeGraphError::InvalidEvidenceSpan(span))?;
                if link.character.as_deref() != Some(spelling) {
                    link.character = Some(spelling.to_owned());
                }
            }
        }
        Ok(CastReading {
            names,
            pronouns,
            diagnostics: quotes.diagnostics,
            truncated: found.truncated,
        })
    }

    /// Estimate agreement from titles, given names and unquoted local co-occurrences.
    ///
    /// # Errors
    /// Rejects more than 10,000 scenes, 64 MiB total, incomplete reads and cancellation.
    pub fn agreement(
        &self,
        scenes: &[&str],
        context: &Context,
    ) -> Result<BTreeMap<&'a str, Option<PronounShape>>> {
        context.proceed()?;
        if scenes.len() > 10_000
            || scenes
                .iter()
                .try_fold(0usize, |n, scene| n.checked_add(scene.len()))
                .map_or(true, |bytes| bytes > 64 * 1024 * 1024)
        {
            return Err(NarrativeGraphError::InvalidReadLimits);
        }
        let mut counts = vec![[0usize; 2]; self.names.len()];
        for &text in scenes {
            let (mut found, quotes) = self.scan(text, context)?;
            if found.truncated {
                return Err(NarrativeGraphError::InvalidReadLimits);
            }
            found
                .names
                .retain(|(span, _)| quote_at(&quotes, span[0]).is_none());
            found
                .pronouns
                .retain(|span| quote_at(&quotes, span[0]).is_none());
            for (_, id) in &mut found.names {
                *id = id.map(|i| self.groups[i]);
            }
            count_agreement(text, &found, &mut counts, context)?;
        }
        Ok(self
            .names
            .iter()
            .zip(&self.groups)
            .map(|(&name, &group)| {
                let [male, female] = counts[group];
                let total = male + female;
                let hint = self.hints[group].or(if total < 3 {
                    None
                } else if male * 20 > total * 13 {
                    Some(PronounShape::Masculine)
                } else if female * 20 > total * 13 {
                    Some(PronounShape::Feminine)
                } else {
                    None
                });
                (name, hint)
            })
            .collect())
    }
}

fn count_agreement(
    text: &str,
    found: &Occurrences,
    counts: &mut [[usize; 2]],
    context: &Context,
) -> Result<()> {
    let mut names = found.names.as_slice();
    let mut pronouns = found.pronouns.as_slice();
    for [start, end] in segment::paragraphs(text) {
        context.proceed()?;
        if names.is_empty() || pronouns.is_empty() {
            break;
        }
        let (local, remaining) = names.split_at(names.partition_point(|(span, _)| span[0] < end));
        names = remaining;
        let (words, remaining) = pronouns.split_at(pronouns.partition_point(|span| span[0] < end));
        pronouns = remaining;
        if local.is_empty() || words.is_empty() {
            continue;
        }
        let unique = local.iter().all(|(_, id)| *id == local[0].1);
        let mut sentences = segment::sentences(&text[start..end], &ENGLISH).peekable();
        let mut floor = start;
        for &[a, b] in words {
            if !unique {
                while let Some((_, at)) =
                    sentences.next_if(|(line, at)| start + *at + line.len() <= a)
                {
                    floor = start + at;
                }
            }
            let window = &local[local.partition_point(|(span, _)| span[0] < floor)
                ..local.partition_point(|(span, _)| span[0] < a)];
            let Some(&([from, _], Some(group))) = window.first() else {
                continue;
            };
            if a - from > 200 || (!unique && window.iter().any(|(_, id)| *id != Some(group))) {
                continue;
            }
            match shape(&text[a..b].to_ascii_lowercase(), &ENGLISH) {
                Some(PronounShape::Masculine) => counts[group][0] += 1,
                Some(PronounShape::Feminine) => counts[group][1] += 1,
                _ => {}
            }
        }
    }
    context.proceed()
}
