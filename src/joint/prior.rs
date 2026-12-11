use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::{CharacterMention, CharacterProfile, MentionKind};

use super::evidence::{Clause, Evidence};
use super::scene::{
    includes, norm, tag_head, trim, Passage, Source, Span, CLUSTER_AFFIXES, PARAGRAPH, PRONOUNS,
    REPORTING, WORD,
};

pub(super) const FIRST: &str = "i my me mine myself";
pub(super) const SECOND: &str = "you your yours yourself yourselves";
const THIRD: &str = "he she they his her him their them himself herself themselves";
const SUBJECTS: &str = "he she i they we";
const OTHER_TAGS: &str =
    "retort speak exclaim reply explain tell say ask cry whisper continue utter";

static SUBORDINATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:if|as|though|because|that)\s*$").unwrap());

struct Links {
    mentions: Vec<(Span, usize, String)>,
    anchors: Vec<BTreeMap<String, usize>>,
    people: Vec<bool>,
    counts: Vec<usize>,
}

fn unique<T: Ord>(values: BTreeSet<T>) -> Option<T> {
    (values.len() == 1).then(|| values.into_iter().next().unwrap())
}

pub(super) fn majority<T: Ord>(votes: &BTreeMap<T, usize>, extra: usize) -> Option<&T> {
    let mut best = None;
    let mut first = 0;
    let mut second = 0;
    for (id, &count) in votes {
        if count > first {
            second = first;
            first = count;
            best = Some(id);
        } else {
            second = second.max(count);
        }
    }
    best.filter(|_| second == 0 || first >= 2 * second + extra)
}

fn stripped(passage: &Passage<'_>, [mut a, mut b]: Span) -> Span {
    let raw = passage.source.part([a, b]);
    let value = trim(raw, CLUSTER_AFFIXES);
    a += raw.chars().count()
        - raw
            .trim_start_matches(|c| CLUSTER_AFFIXES.contains(c))
            .chars()
            .count();
    b = a + value.chars().count();
    [a, b]
}

impl Links {
    fn new(passage: &Passage<'_>, clusters: &[Vec<Span>]) -> Self {
        let mut mentions = Vec::new();
        let mut names: BTreeMap<Span, BTreeSet<&str>> = BTreeMap::new();
        for mention in passage
            .mentions()
            .filter(|m| m.kind != MentionKind::Pronoun)
        {
            names.entry(mention.span).or_default().insert(&mention.id);
        }
        let mut by_start = BTreeMap::<usize, Vec<(usize, &str)>>::new();
        for ([a, b], ids) in names {
            if let Some(id) = unique(ids) {
                by_start.entry(a).or_default().push((b, id));
            }
        }
        let mut anchors = vec![BTreeMap::new(); clusters.len()];
        let mut counts = vec![0; clusters.len()];
        let mut people = vec![false; clusters.len()];
        for (i, cluster) in clusters.iter().enumerate() {
            for &span in cluster {
                let [a, b] = stripped(passage, span);
                let surface = norm(passage.source.part([a, b]));
                if surface.is_empty() {
                    continue;
                }
                counts[i] += 1;
                people[i] |= includes(THIRD, &surface);
                if let Some(forms) = by_start.get(&a) {
                    let candidates = forms
                        .iter()
                        .filter(|(end, _)| end.abs_diff(b) <= 3)
                        .map(|&(_, id)| id)
                        .collect();
                    if let Some(id) = unique(candidates) {
                        *anchors[i].entry(id.to_owned()).or_default() += 1;
                    }
                }
                mentions.push(([a, b], i, surface));
            }
        }
        mentions.sort();
        Self {
            mentions,
            anchors,
            counts,
            people,
        }
    }

    fn within(&self, [left, right]: Span) -> impl Iterator<Item = &(Span, usize, String)> {
        let start = self.mentions.partition_point(|(span, _, _)| span[0] < left);
        self.mentions[start..]
            .iter()
            .take_while(move |(span, _, _)| span[0] < right)
    }

    fn directly_tagged(&self, passage: &Passage<'_>, index: usize) -> Option<usize> {
        let mut candidates = BTreeSet::new();
        for ([left, right], after) in passage.tag_regions(index, 96) {
            for &([a, b], cluster, ref surface) in self.within([left, right]) {
                if b > right
                    || passage.quoted(a)
                    || (includes(PRONOUNS, surface) && !includes(SUBJECTS, surface))
                {
                    continue;
                }
                let head = passage.source.part([left, a]);
                let tail = passage.source.part([b, right]);
                let plausible = if after {
                    let lead = trim(head, CLUSTER_AFFIXES).to_lowercase();
                    !PARAGRAPH.is_match(head)
                        && (includes(REPORTING, &lead) || (lead.is_empty() && tag_head(tail)))
                } else {
                    let trail = trim(tail, CLUSTER_AFFIXES).to_lowercase();
                    !PARAGRAPH.is_match(tail)
                        && (includes(REPORTING, &trail)
                            || (trail.is_empty()
                                && WORD.find_iter(head).last().is_some_and(|word| {
                                    includes(REPORTING, &word.as_str().to_lowercase())
                                })))
                };
                if plausible {
                    candidates.insert(cluster);
                }
            }
        }
        unique(candidates)
    }

    fn first_person(&self, line: &crate::DialogueLine) -> Option<usize> {
        let mut candidates = BTreeSet::new();
        for &span in &line.spoken_spans {
            for &([_, b], cluster, ref surface) in self.within(span) {
                if b <= span[1]
                    && includes(FIRST, surface)
                    && (self.people[cluster] || !self.anchors[cluster].is_empty())
                {
                    candidates.insert(cluster);
                }
            }
        }
        unique(candidates)
    }
}

struct Geometry<T> {
    entries: Vec<(Span, T)>,
    max_width: usize,
}

impl<T: Copy + Ord> Geometry<T> {
    fn new(mut entries: Vec<(Span, T)>) -> Self {
        entries.sort();
        let max_width = entries.iter().map(|([a, b], _)| b - a).max().unwrap_or(0);
        Self { entries, max_width }
    }

    fn matching(&self, [a, b]: Span, threshold: f64) -> Option<T> {
        let first = self
            .entries
            .partition_point(|([c, _], _)| c + self.max_width <= a);
        let mut best = None;
        let mut max = 0.;
        let mut tie = false;
        for &([c, d], id) in self.entries[first..]
            .iter()
            .take_while(|([c, _], _)| *c < b)
        {
            let shared = b.min(d).saturating_sub(a.max(c));
            if shared == 0 {
                continue;
            }
            let ratio = shared as f64 / ((b - a) + (d - c) - shared) as f64;
            if ratio < threshold {
                continue;
            }
            if ratio > max {
                best = Some(id);
                max = ratio;
                tie = false;
            } else if ratio == max && best != Some(id) {
                tie = true;
            }
        }
        if tie {
            None
        } else {
            best
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Attribution {
    bounds: Span,
    id: String,
    verb: usize,
    explicit: bool,
    nominal: Span,
}

fn syntax(passage: &Passage<'_>, evidence: &Evidence, links: &Links) -> Vec<Attribution> {
    let linked = Geometry::new(
        links
            .mentions
            .iter()
            .map(|&(span, i, _)| (span, i))
            .collect(),
    );
    let known = Geometry::new(
        passage
            .mentions()
            .filter(|m| m.kind != MentionKind::Pronoun)
            .map(|m| (m.span, m.id.as_str()))
            .collect(),
    );
    let pronouns = Geometry::new(
        passage
            .mentions()
            .filter(|m| m.kind == MentionKind::Pronoun)
            .map(|m| (m.span, m.id.as_str()))
            .collect(),
    );
    let unprofiled = Geometry::new(
        passage
            .raw_mentions
            .iter()
            .filter(|m| {
                m.kind == MentionKind::Name
                    && !passage.profiles.contains_key(&m.id)
                    && super::scene::eligible_name(passage.source.part(m.span))
                    && super::canonical::bare_role(passage.source.part(m.span)).is_none()
            })
            .map(|m| (m.span, m.id.as_str()))
            .collect(),
    );
    let mut clauses = Vec::new();
    let lexical = native_clauses(passage, &evidence.clusters);
    for clause in evidence.clauses.iter().chain(&lexical) {
        let surface = passage.source.part(clause.verb).to_lowercase();
        if ![&surface, &clause.lemma]
            .iter()
            .any(|word| includes(REPORTING, word) || includes(OTHER_TAGS, word))
            || passage.quoted(clause.verb[0])
            || passage.quoted(clause.head[0])
            || includes(
                "it there you",
                &passage.source.part(clause.head).to_lowercase(),
            )
            || clause.complement
        {
            continue;
        }
        let cluster = linked
            .matching(clause.nominal, 0.5)
            .or_else(|| linked.matching(clause.head, 0.65));
        let explicit = if norm(passage.source.part(clause.head)) == "i" {
            passage.narrator.as_deref()
        } else {
            known
                .matching(clause.nominal, 0.65)
                .or_else(|| known.matching(clause.head, 0.7))
                .or_else(|| unprofiled.matching(clause.nominal, 0.8))
        };
        let name = explicit
            .or_else(|| {
                cluster.and_then(|i| unique(links.anchors[i].keys().collect()).map(String::as_str))
            })
            .or_else(|| pronouns.matching(clause.head, 1.))
            .map(str::to_owned)
            .or_else(|| {
                cluster
                    .filter(|i| links.anchors[*i].is_empty() && links.counts[*i] >= 2)
                    .map(|i| format!("coref:{i}"))
            });
        if let Some(id) = name {
            let span = [
                clause.nominal[0].min(clause.verb[0]),
                clause.nominal[1].max(clause.verb[1]),
            ];
            clauses.push(Attribution {
                bounds: span,
                id,
                verb: clause.verb[0],
                explicit: explicit.is_some(),
                nominal: clause.nominal,
            });
        }
    }
    clauses.sort();
    clauses.dedup();
    clauses
}

fn syntax_tag<'a>(
    passage: &Passage<'_>,
    index: usize,
    clauses: &'a [Attribution],
) -> (Option<&'a str>, Option<&'a str>, Vec<&'a Attribution>) {
    let mut votes = BTreeMap::new();
    let mut explicit = BTreeSet::new();
    let mut subjects = Vec::new();
    for ([left, right], after) in passage.regions(index, 100) {
        let introduces_next = after
            && passage
                .lines
                .get(index + 1)
                .is_some_and(|line| line.span[0] == right)
            && passage.source.part([left, right]).trim_end().ends_with(':');
        let first = clauses.partition_point(|tag| tag.bounds[0] < left);
        for tag in clauses[first..]
            .iter()
            .take_while(|tag| tag.bounds[0] < right)
        {
            let [a, b] = tag.bounds;
            if b > right {
                continue;
            }
            let tail = passage.source.part([b, right]);
            if introduces_next && !tail.contains(['.', '!', '?']) && !PARAGRAPH.is_match(tail) {
                continue;
            }
            let gap = passage
                .source
                .part(if after { [left, a] } else { [b, right] });
            if PARAGRAPH.is_match(gap) {
                continue;
            }
            let trim_gap = |text: &str| {
                text.chars()
                    .all(|c| c.is_whitespace() || ",:;—–()".contains(c))
            };
            let supported = if after {
                trim_gap(gap) || trim_gap(passage.source.part([left, tag.verb]))
            } else {
                gap.trim_end().ends_with([',', ':', '—'])
                    && right - b <= 32
                    && !gap.contains(['.', '?', '!'])
                    && !SUBORDINATE.is_match(passage.source.part([left, a]))
            };
            if supported {
                *votes.entry(tag.id.as_str()).or_default() += 2;
                if tag.explicit {
                    explicit.insert(tag.id.as_str());
                }
                subjects.push(tag);
            }
        }
    }
    (unique(explicit), majority(&votes, 0).copied(), subjects)
}

fn lexical_verb(source: &Source<'_>, [start, end]: Span) -> Option<(Span, String)> {
    let finder = |[left, right]: Span, forward: bool| {
        let text = source.part([left, right]);
        let mut words = WORD.find_iter(text);
        let first = if forward {
            words.next()?
        } else {
            words.by_ref().last()?
        };
        let prefix = if forward {
            &text[..first.start()]
        } else {
            &text[first.end()..]
        };
        let prefix =
            if forward && super::canonical::bare_role(source.part([start, end])) == Some("mlle") {
                prefix.strip_prefix('.').unwrap_or(prefix)
            } else {
                prefix
            };
        if prefix.is_empty()
            || !prefix.chars().all(char::is_whitespace)
            || PARAGRAPH.is_match(prefix)
        {
            return None;
        }
        let mut verb = first;
        if forward {
            for _ in 0..3 {
                let current = verb.as_str().to_lowercase();
                if !current.ends_with("ly")
                    && !includes("then again just had has have was were", &current)
                {
                    break;
                }
                let next = words.next()?;
                if !text[verb.end()..next.start()]
                    .chars()
                    .all(char::is_whitespace)
                {
                    return None;
                }
                verb = next;
            }
        }
        let form = verb.as_str().to_lowercase();
        let offset = left + text[..verb.start()].chars().count();
        if forward && includes("went goes go going", &form) {
            let particle = words.next()?;
            if particle.as_str().eq_ignore_ascii_case("on")
                && text[verb.end()..particle.start()]
                    .chars()
                    .all(char::is_whitespace)
            {
                return Some((
                    [offset, left + text[..particle.end()].chars().count()],
                    "continue".into(),
                ));
            }
        }
        includes(REPORTING, &form).then(|| ([offset, offset + form.chars().count()], form))
    };
    finder([end, (end + 34).min(source.len())], true)
        .or_else(|| finder([start.saturating_sub(22), start], false))
}

pub(super) fn native_clauses(passage: &Passage<'_>, clusters: &[Vec<Span>]) -> Vec<Clause> {
    let spans: BTreeSet<_> = clusters
        .iter()
        .flatten()
        .copied()
        .chain(passage.raw_mentions.iter().map(|m| m.span))
        .collect();
    spans
        .into_iter()
        .filter_map(|span| {
            let raw = passage.source.part(span);
            let words = norm(raw);
            if words.is_empty()
                || words.split_ascii_whitespace().count() > 5
                || passage.quoted(span[0])
                || (includes(PRONOUNS, &words) && !includes(SUBJECTS, &words))
            {
                return None;
            }
            let (verb, lemma) = lexical_verb(passage.source, span)?;
            Some(Clause {
                head: span,
                nominal: span,
                verb,
                lemma,
                complement: false,
            })
        })
        .collect()
}

fn add_reporting_candidates(passage: &mut Passage<'_>, subjects: BTreeSet<(Span, String)>) {
    let existing: BTreeSet<_> = passage.mentions().map(|mention| mention.span).collect();
    let mut counts = BTreeMap::<Span, usize>::new();
    for &(span, _) in &subjects {
        *counts.entry(span).or_default() += 1;
    }
    for (span, id) in subjects {
        let literal = trim(passage.source.part(span), CLUSTER_AFFIXES);
        let normalized = norm(literal);
        let mut words = normalized.split_ascii_whitespace();
        let head = words.next_back().unwrap_or_default();
        let anonymous_role = id.starts_with("coref:") && includes("general croupier", head);
        if existing.contains(&span)
            || counts[&span] != 1
            || literal.chars().count() > 64
            || words.count() > 4
            || !(super::constraints::role(head) || anonymous_role)
        {
            continue;
        }
        if !passage.profiles.contains_key(&id) {
            if !anonymous_role {
                continue;
            }
            passage.profiles.insert(
                id.clone(),
                CharacterProfile {
                    id: id.clone(),
                    aliases: vec![literal.to_owned()],
                    gender: None,
                    family: Vec::new(),
                },
            );
            passage.reporting_profiles.insert(id.clone());
        }
        passage.raw_mentions.push(CharacterMention {
            id,
            kind: MentionKind::Description,
            span,
        });
    }
    passage
        .raw_mentions
        .sort_by(|a, b| (a.span, &a.id).cmp(&(b.span, &b.id)));
}

pub(super) fn apply(passage: &mut Passage<'_>, evidence: &Evidence, reporting_candidates: bool) {
    let links = Links::new(passage, &evidence.clusters);
    let clauses = syntax(passage, evidence, &links);
    let mut reporting = Vec::with_capacity(passage.lines.len());
    let mut subjects = BTreeSet::new();
    for index in 0..passage.lines.len() {
        let (explicit, tag, matched) = syntax_tag(passage, index, &clauses);
        if let Some(id) = explicit
            .or_else(|| passage.name_anchor(index))
            .map(str::to_owned)
        {
            if !passage.profiles.contains_key(&id) {
                let aliases = passage
                    .raw_mentions
                    .iter()
                    .filter(|mention| mention.id == id)
                    .map(|mention| passage.source.part(mention.span).to_owned())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                passage.profiles.insert(
                    id.clone(),
                    CharacterProfile {
                        id: id.clone(),
                        aliases,
                        gender: None,
                        family: Vec::new(),
                    },
                );
            }
            passage.lines[index].speaker = Some(id.clone());
            if passage.lines[index].listener.as_deref() == Some(&id) {
                passage.lines[index].listener = None;
            }
            reporting.push(Some(id));
        } else {
            reporting.push(None);
            if passage.name_tag(index).is_none() {
                let direct = links.directly_tagged(passage, index);
                let original = &passage.lines[index];
                let linked = direct
                    .or_else(|| links.first_person(original))
                    .and_then(|cluster| majority(&links.anchors[cluster], 1))
                    .cloned();
                passage.lines[index].speaker = tag
                    .map(str::to_owned)
                    .or(linked)
                    .or_else(|| original.speaker.clone());
                if passage.lines[index].speaker == passage.lines[index].listener {
                    passage.lines[index].listener = None;
                }
            }
        }
        if reporting_candidates {
            subjects.extend(
                matched
                    .into_iter()
                    .filter(|tag| Some(&tag.id) == passage.lines[index].speaker.as_ref())
                    .map(|tag| (tag.nominal, tag.id.clone())),
            );
        }
    }
    passage.reporting = reporting;
    if !subjects.is_empty() {
        add_reporting_candidates(passage, subjects);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexical_clause_keeps_reporting_verbs_in_the_subject_segment() {
        for (text, subject, expected) in [
            ("Éva quietly replied to them.", [0, 3], Some("replied")),
            ("asked Éva quietly.", [6, 9], Some("asked")),
            ("Mara. She replied.", [0, 4], None),
            ("Mara\n\nreplied.", [0, 4], None),
        ] {
            let source = Source::new(text);
            let found = lexical_verb(&source, subject).map(|(span, _)| source.part(span));
            assert_eq!(found, expected);
        }
    }
}
