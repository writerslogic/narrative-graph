use super::forms::{identity_tokens, title_gender, valid_surface};
use super::CandidateKind;
use crate::{Context, NarrativeGraphError::InvalidReaderEvidence, Result};
use std::collections::{BTreeMap, BTreeSet};

/// Observed spellings of one inferred identity.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MentionGroup {
    /// Each exact spelling and its number of occurrences in this group.
    pub surfaces: Vec<(String, usize)>,
}

struct Mention<'a> {
    surface: &'a str,
    key: Vec<String>,
    title: Option<bool>,
    vector: Vec<f64>,
}

/// Group compatible surfaces in deterministic order. Nonzero vectors must have
/// cosine similarity of at least 0.45 to a group's existing mean context.
///
/// # Errors
/// Rejects more than 10,000 mentions, blank surfaces, controls, and surfaces
/// over 256 bytes. Vectors must be finite with at most 4,096 values each and
/// 1,048,576 in total. Nonzero vectors must agree in length. Honors cancellation.
pub fn group_mentions(
    mentions: &[(&str, &[f64])],
    kind: CandidateKind,
    context: &Context,
) -> Result<Vec<MentionGroup>> {
    context.proceed()?;
    if mentions.len() > 10_000 {
        return Err(InvalidReaderEvidence);
    }
    let person = kind == CandidateKind::Person;
    let mut dimensions = None;
    let mut remaining = 1_048_576usize;
    let mut ordered = Vec::with_capacity(mentions.len());
    for &(surface, values) in mentions {
        context.proceed()?;
        if !valid_surface(surface) || values.len() > 4096 {
            return Err(InvalidReaderEvidence);
        }
        remaining = remaining
            .checked_sub(values.len())
            .ok_or(InvalidReaderEvidence)?;
        let vector = normalize(values, &mut dimensions)?;
        let mut key = identity_tokens(kind, surface);
        if !person {
            key.sort_unstable();
            key.dedup();
        }
        ordered.push(Mention {
            surface,
            key,
            title: if person { title_gender(surface) } else { None },
            vector,
        });
    }
    ordered.sort_unstable_by(|a, b| {
        b.key
            .len()
            .cmp(&a.key.len())
            .then_with(|| a.surface.cmp(b.surface))
            .then_with(|| {
                a.vector
                    .iter()
                    .zip(&b.vector)
                    .map(|(x, y)| x.total_cmp(y))
                    .find(|order| !order.is_eq())
                    .unwrap_or_else(|| a.vector.len().cmp(&b.vector.len()))
            })
    });

    let mut groups = Vec::new();
    let mut index = BTreeMap::<&str, Vec<usize>>::new();
    for mention in &mut ordered {
        context.proceed()?;
        if let Some(id) = find_match(mention, person, &groups, &index, context)? {
            groups[id].add(mention);
        } else {
            let id = groups.len();
            let mut group = Group::default();
            group.add(mention);
            // Shorter forms can only remove tokens, so index the first form once.
            for token in group.shortest {
                let ids = index.entry(token).or_default();
                if ids.last() != Some(&id) {
                    ids.push(id);
                }
            }
            groups.push(group);
        }
    }
    context.proceed()?;
    Ok(groups
        .into_iter()
        .map(|group| MentionGroup {
            surfaces: group.surfaces,
        })
        .collect())
}

fn normalize(values: &[f64], dimensions: &mut Option<usize>) -> Result<Vec<f64>> {
    let mut scale = 0.0_f64;
    for &value in values {
        if !value.is_finite() {
            return Err(InvalidReaderEvidence);
        }
        scale = scale.max(value.abs());
    }
    if scale == 0.0 {
        return Ok(Vec::new());
    }
    if dimensions.is_some_and(|len| len != values.len()) {
        return Err(InvalidReaderEvidence);
    }
    *dimensions = Some(values.len());
    let mut vector: Vec<_> = values.iter().map(|x| x / scale).collect();
    let norm = vector.iter().map(|x| x * x).sum::<f64>().sqrt();
    for x in &mut vector {
        *x /= norm;
    }
    Ok(vector)
}

fn find_match(
    mention: &Mention<'_>,
    person: bool,
    groups: &[Group<'_>],
    index: &BTreeMap<&str, Vec<usize>>,
    context: &Context,
) -> Result<Option<usize>> {
    let mut rarest: Option<&[usize]> = None;
    for token in &mention.key {
        let Some(ids) = index.get(token.as_str()) else {
            return Ok(None);
        };
        if rarest.map_or(true, |list| ids.len() < list.len()) {
            rarest = Some(ids);
        }
    }
    let mut candidate = None;
    let mut ambiguous = false;
    let mut exact = None;
    for &id in rarest.unwrap_or_default() {
        context.proceed()?;
        let group = &groups[id];
        if matches!((group.title, mention.title), (Some(a), Some(b)) if a != b)
            || !group.compatible(&mention.key, person)
            || !similar(&group.centroid, &mention.vector)
        {
            continue;
        }
        ambiguous |= candidate.replace(id).is_some();
        let same = match mention.key.as_slice() {
            [token] => group.singles.contains(token.as_str()),
            key => key == group.shortest,
        };
        if same && exact.replace(id).is_some() {
            return Ok(None);
        }
    }
    Ok(if ambiguous { exact } else { candidate })
}

#[derive(Default)]
struct Group<'a> {
    surfaces: Vec<(String, usize)>,
    shortest: &'a [String],
    singles: BTreeSet<&'a str>,
    title: Option<bool>,
    centroid: Vec<f64>,
    contexts: usize,
}

impl<'a> Group<'a> {
    fn compatible(&self, key: &[String], person: bool) -> bool {
        if key.len() == 1 {
            // The posting already guarantees membership in the longest form.
            return !person
                || key.first() == self.shortest.first()
                || key.first() == self.shortest.last();
        }
        if person && (key.first() != self.shortest.first() || key.last() != self.shortest.last()) {
            return false;
        }
        // Multi-token forms arrive longest first and must form a chain of
        // subsequences. For sorted, deduplicated place names this is set inclusion.
        let mut previous = self.shortest.iter();
        key.iter().all(|part| previous.any(|token| token == part))
    }

    fn add(&mut self, mention: &'a mut Mention<'_>) {
        if self.shortest.is_empty() || mention.key.len() > 1 {
            self.shortest = &mention.key;
        }
        if let [token] = mention.key.as_slice() {
            self.singles.insert(token);
        }
        self.title = self.title.or(mention.title);
        match self.surfaces.last_mut() {
            Some((surface, count)) if surface.as_str() == mention.surface => *count += 1,
            _ => self.surfaces.push((mention.surface.to_owned(), 1)),
        }
        if mention.vector.is_empty() {
            return;
        }
        if self.centroid.is_empty() {
            self.centroid = std::mem::take(&mut mention.vector);
        } else {
            let n = self.contexts as f64;
            for (mean, x) in self.centroid.iter_mut().zip(&mention.vector) {
                *mean = (*mean * n + x) / (n + 1.0);
            }
        }
        self.contexts += 1;
    }
}

fn similar(mean: &[f64], vector: &[f64]) -> bool {
    if mean.is_empty() || vector.is_empty() {
        return true;
    }
    let (mut dot, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (x, y) in mean.iter().zip(vector) {
        dot += x * y;
        left += x * x;
        right += y * y;
    }
    dot / (left.sqrt() * right.sqrt()) >= 0.45
}
