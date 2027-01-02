use super::{CandidateKind, IdentityCandidate, IdentityObservation};
use crate::heuristic::{
    context::has_blank_line,
    entities::register::{classify, PronounClass},
    language_pack, segment,
};
use crate::{Context, DocumentAnalysis, Gender, Language, MentionKind, Options, Result};
use std::collections::BTreeMap;

type Span = [usize; 2];
pub(super) const MAX_OBSERVATIONS: usize = 10_000;
const LOOKBACK: usize = 300;
const LOOKAHEAD: usize = 100;
const MAX_DEPTH: u8 = 16;

/// Grammatical agreement of a surface form. These labels describe words only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "snake_case")
)]
pub enum PronounShape {
    Masculine,
    Feminine,
    Plural,
}

/// Evidence for a pronoun link or abstention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "snake_case")
)]
pub enum LinkBasis {
    Reader,
    AdjacentReflexive,
    UniqueName,
    QuotedName,
    ForwardReference,
    PreviousPronoun,
    Disputed,
    Unresolved,
}

/// Supplemental interpretation. The underlying document preserves the original reader result.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct PronounObservation {
    pub span: Span,
    pub shape: PronounShape,
    pub character: Option<String>,
    pub basis: LinkBasis,
    pub antecedent: Option<Span>,
    pub confidence: Option<f32>,
    pub depth: u8,
}

impl super::IdentityEvidence {
    /// Keep only links that agree with the most observed form for the identity. Ties abstain.
    pub fn consistent_pronouns(&self) -> impl Iterator<Item = &PronounObservation> {
        let mut votes = BTreeMap::<_, [usize; 2]>::new();
        for item in &self.pronouns {
            if let Some(id) = item.character.as_deref() {
                let tally = votes.entry(id).or_default();
                match item.shape {
                    PronounShape::Masculine => tally[0] += 1,
                    PronounShape::Feminine => tally[1] += 1,
                    PronounShape::Plural => {}
                }
            }
        }
        self.pronouns.iter().filter(move |item| {
            let Some(id) = item.character.as_deref() else {
                return false;
            };
            let [a, b] = votes[id];
            match item.shape {
                PronounShape::Masculine => a > b,
                PronounShape::Feminine => b > a,
                PronounShape::Plural => true,
            }
        })
    }
}

pub(super) fn shape(word: &str, pack: &super::super::LanguagePack) -> Option<PronounShape> {
    match classify(word, pack) {
        Some(PronounClass::Masculine) => Some(PronounShape::Masculine),
        Some(PronounClass::Feminine) => Some(PronounShape::Feminine),
        Some(PronounClass::Plural) => Some(PronounShape::Plural),
        _ if word == "himself" => Some(PronounShape::Masculine),
        _ if word == "hers" || word == "herself" => Some(PronounShape::Feminine),
        _ if word == "theirs" || word == "themselves" => Some(PronounShape::Plural),
        _ => None,
    }
}

pub(super) fn quote_at(quotes: &crate::prose::QuotationScopes, at: usize) -> Option<usize> {
    let i = quotes.spans.partition_point(|&(_, end)| end <= at);
    quotes
        .spans
        .get(i)
        .filter(|&&(a, b)| a <= at && at < b)
        .map(|_| quotes.boundaries.partition_point(|&edge| edge <= at))
}

struct Review<'a> {
    text: &'a str,
    names: Vec<(Span, Option<&'a str>)>,
    quotes: &'a crate::prose::QuotationScopes,
    profiles: BTreeMap<&'a str, Option<PronounShape>>,
    reader: Option<BTreeMap<Span, &'a crate::CharacterMention>>,
}

impl Review<'_> {
    fn compatible(&self, id: &str, shape: PronounShape) -> bool {
        match self.profiles.get(id).copied().flatten() {
            Some(profile) => profile == shape,
            None => shape != PronounShape::Plural,
        }
    }

    fn competing_name(&self, last: &PronounObservation, pos: usize) -> bool {
        // A compatible cast name in intervening dialogue can interrupt a narrative chain.
        let first = self
            .names
            .partition_point(|(span, _)| span[0] < last.span[0]);
        self.names[first..]
            .iter()
            .take_while(|(span, _)| span[0] < pos)
            .any(|(_, id)| {
                id.map_or(true, |id| {
                    Some(id) != last.character.as_deref() && self.compatible(id, last.shape)
                })
            })
    }

    fn earlier(&self, item: &mut PronounObservation, word: &str, scope: Option<usize>) -> bool {
        let pos = item.span[0];
        let start = self
            .names
            .partition_point(|(s, _)| s[0] < pos.saturating_sub(LOOKBACK));
        let end = self.names.partition_point(|(s, _)| s[0] < pos);
        let mut nearest = None;
        let mut adjacent = None;
        let mut competing = false;
        let mut disputed = false;
        for &(span, id) in &self.names[start..end] {
            if span[1] > pos || quote_at(self.quotes, span[0]) != scope {
                continue;
            }
            let Some(id) = id else {
                disputed = true;
                continue;
            };
            if !self.compatible(id, item.shape) {
                continue;
            }
            if matches!(word, "himself" | "herself" | "themselves")
                && self.text[span[1]..pos].trim().is_empty()
            {
                adjacent = Some((span, id));
            }
            competing |= nearest.is_some_and(|(_, prior)| prior != id);
            nearest = Some((span, id));
        }
        if disputed || (competing && adjacent.is_none()) {
            item.basis = LinkBasis::Disputed;
            return true;
        }
        let Some((span, id)) = adjacent.or(nearest) else {
            return false;
        };
        item.antecedent = Some(span);
        item.character = Some(id.to_owned());
        item.basis = if adjacent.is_some() {
            LinkBasis::AdjacentReflexive
        } else if scope.is_some() {
            LinkBasis::QuotedName
        } else {
            LinkBasis::UniqueName
        };
        let exact = self.profiles.get(id).is_some_and(Option::is_some);
        let same = !has_blank_line(&self.text[span[0]..pos]);
        let distance = pos - span[0];
        item.confidence = Some(match word {
            _ if item.shape == PronounShape::Plural => 0.4,
            "his" | "her" | "himself" | "herself" | "their" => 0.4,
            _ if exact && same && distance < 80 => 0.85,
            _ if exact && distance < 200 => 0.70,
            _ if !exact && same => 0.55,
            _ if exact => 0.45,
            _ => 0.35,
        });
        true
    }

    fn forward(&self, item: &mut PronounObservation, sentence: &str, at: usize) {
        let [start, end] = item.span;
        let Some(prefix) = self.text.get(at..start) else {
            return;
        };
        if ![
            "when", "before", "after", "although", "while", "if", "once", "until",
        ]
        .iter()
        .any(|word| {
            prefix
                .get(..word.len())
                .is_some_and(|first| first.eq_ignore_ascii_case(word))
                && prefix[word.len()..].starts_with(char::is_whitespace)
        }) {
            return;
        }
        let sentence_end = at + sentence.len();
        let ceiling = sentence_end.min(start + LOOKAHEAD + 1);
        let Some(comma) = self
            .text
            .as_bytes()
            .get(end..ceiling)
            .and_then(|rest| rest.iter().position(|&b| b == b','))
        else {
            return;
        };
        let main = end + comma + 1;
        let next = sentence_end - self.text[main..sentence_end].trim_start().len();
        if next >= ceiling {
            return;
        }
        let lo = self.names.partition_point(|(span, _)| span[0] < next);
        let mut matching = self.names[lo..]
            .iter()
            .take_while(|(span, _)| span[0] < ceiling)
            .filter(|(span, id)| {
                span[1] <= sentence_end
                    && quote_at(self.quotes, span[0]).is_none()
                    && id.map_or(self.reader.is_some(), |id| self.compatible(id, item.shape))
            });
        let Some(&(span, Some(id))) = matching.next() else {
            return;
        };
        if span[0] != next || matching.next().is_some() {
            return;
        }
        item.character = Some(id.to_owned());
        item.antecedent = Some(span);
        item.basis = LinkBasis::ForwardReference;
        item.confidence = Some(0.30);
    }
}

pub(super) fn review(
    text: &str,
    opts: &Options,
    graph: &DocumentAnalysis,
    items: &[IdentityObservation],
    context: &Context,
) -> Result<(Vec<PronounObservation>, bool)> {
    if opts.language == Language::Chinese {
        return Ok((Vec::new(), false));
    }
    let quotes = crate::prose::quotation_scopes(text)
        .map_err(|_| crate::NarrativeGraphError::InvalidReaderEvidence)?;
    let mentions = graph
        .mentions
        .iter()
        .map(|m| (m.span, m))
        .collect::<BTreeMap<_, _>>();
    let mut names = Vec::new();
    for name in items
        .iter()
        .filter(|n| !n.pronoun && matches!(n.kind, CandidateKind::Person | CandidateKind::Unknown))
    {
        if names.len() == MAX_OBSERVATIONS {
            return Ok((Vec::new(), true));
        }
        let resolved = mentions
            .get(&name.span)
            .filter(|m| m.kind == MentionKind::Name && name.candidates.len() <= 1)
            .map(|m| m.id.as_str());
        names.push((name.span, resolved));
    }
    let index = Review {
        text,
        names,
        quotes: &quotes,
        profiles: graph
            .characters
            .iter()
            .map(|p| {
                let shape = p.gender.map(|gender| match gender {
                    Gender::Masculine => PronounShape::Masculine,
                    Gender::Feminine => PronounShape::Feminine,
                });
                (p.id.as_str(), shape)
            })
            .collect(),
        reader: Some(mentions),
    };
    let pronouns = items
        .iter()
        .filter(|m| m.pronoun)
        .map(|m| (m.span, m.candidates.as_slice()));
    review_pronouns(index, opts.language, pronouns, context)
}

pub(super) fn review_cast<'a>(
    text: &'a str,
    names: Vec<(Span, Option<&'a str>)>,
    pronouns: &[Span],
    profiles: BTreeMap<&'a str, Option<PronounShape>>,
    quotes: &crate::prose::QuotationScopes,
    context: &Context,
) -> Result<Vec<PronounObservation>> {
    let index = Review {
        text,
        names,
        quotes,
        profiles,
        reader: None,
    };
    let spans = pronouns.iter().map(|&span| (span, &[][..]));
    let (links, clipped) = review_pronouns(index, Language::English, spans, context)?;
    debug_assert!(!clipped);
    Ok(links)
}

fn review_pronouns<'a>(
    index: Review<'_>,
    language: Language,
    pronouns: impl Iterator<Item = (Span, &'a [IdentityCandidate])>,
    context: &Context,
) -> Result<(Vec<PronounObservation>, bool)> {
    let text = index.text;
    let pack = language_pack(language, false);
    let mut sentences = segment::sentences(text, pack).peekable();
    let mut left = MAX_OBSERVATIONS - index.names.len();
    let mut links: Vec<PronounObservation> = Vec::new();
    let mut prior = [None::<usize>; 6];
    let mut clipped = false;
    for (span, candidates) in pronouns {
        context.proceed()?;
        let [a, b] = span;
        let word = text[a..b].to_lowercase();
        if language == Language::Spanish && !matches!(word.as_str(), "él" | "ella") {
            continue;
        }
        let Some(class) = shape(&word, pack) else {
            continue;
        };
        if left == 0 {
            clipped = true;
            break;
        }
        left -= 1;
        let mut entry = PronounObservation {
            span,
            shape: class,
            character: None,
            basis: LinkBasis::Unresolved,
            antecedent: None,
            confidence: None,
            depth: 0,
        };
        let scope = quote_at(index.quotes, a);
        let slot = usize::from(scope.is_some()) * 3
            + match class {
                PronounShape::Masculine => 0,
                PronounShape::Feminine => 1,
                PronounShape::Plural => 2,
            };
        let current = index
            .reader
            .as_ref()
            .and_then(|mentions| mentions.get(&entry.span))
            .filter(|m| m.kind == MentionKind::Pronoun);
        if let Some(m) = current {
            entry.basis = LinkBasis::Reader;
            entry.character = Some(m.id.clone());
            entry.confidence = m.confidence;
            entry.antecedent = candidates
                .iter()
                .find(|c| c.id == m.id)
                .and_then(|c| c.antecedent);
        } else if !candidates.is_empty() {
            entry.basis = LinkBasis::Disputed;
        } else if language == Language::English
            && !index.earlier(&mut entry, &word, scope)
            && !matches!(word.as_str(), "himself" | "herself" | "themselves")
        {
            if scope.is_none() && index.names.last().is_some_and(|(name, _)| name[0] > b) {
                while sentences
                    .next_if(|(line, at)| *at + line.len() <= a)
                    .is_some()
                {
                    context.proceed()?;
                }
                if let Some(&(sentence, at)) = sentences.peek() {
                    index.forward(&mut entry, sentence, at);
                }
            }
            if let Some(prior_link) = prior[slot].map(|i| &links[i]).filter(|last| {
                entry.character.is_none()
                    && last.depth < MAX_DEPTH
                    && a - last.span[0] <= LOOKBACK
                    && quote_at(index.quotes, last.span[0]) == scope
                    && !has_blank_line(&text[last.span[0]..a])
                    && last.character.is_some()
                    && (index.reader.is_some() || !index.competing_name(last, a))
            }) {
                entry.character.clone_from(&prior_link.character);
                entry.basis = LinkBasis::PreviousPronoun;
                entry.confidence = Some(0.30);
                entry.antecedent = Some(prior_link.span);
                entry.depth = prior_link.depth + 1;
            }
        }
        prior[slot] = Some(links.len());
        links.push(entry);
    }
    context.proceed()?;
    Ok((links, clipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze_document;

    #[test]
    fn neutral_cast_links_obey_forward_bounds_and_quoted_competition() {
        for distance in [99, 100, 101] {
            let text = format!(
                "When they left,{}Éli waited.{}They turned. “Kit!” A sign greeted them.",
                " ".repeat(distance - "they left,".len()),
                " ".repeat(300 - "Éli waited.".len()),
            );
            let span = |word: &str| {
                let start = text.find(word).unwrap();
                [start, start + word.len()]
            };
            let quotes = crate::prose::quotation_scopes(&text).unwrap();
            let neutral = Some(PronounShape::Plural);
            for rival in [None, neutral] {
                let links = review_cast(
                    &text,
                    vec![(span("Éli"), Some("Éli")), (span("Kit"), Some("Kit"))],
                    &[span("they"), span("They"), span("them")],
                    BTreeMap::from([("Éli", neutral), ("Kit", rival)]),
                    &quotes,
                    &Context::default(),
                )
                .unwrap();
                assert_eq!(links[0].antecedent, (distance <= 100).then(|| span("Éli")));
                assert_eq!(links[1].antecedent, Some(span("Éli")));
                assert_eq!(links[1].confidence, Some(0.4));
                assert_eq!(links[2].antecedent, rival.is_none().then(|| span("They")));
            }
        }
    }

    #[test]
    fn fallback_respects_unicode_distance_scope_abstention_and_depth() {
        let opts = Options::default();
        let mut graph = analyze_document("Nora entered.", &opts).unwrap();
        let mut name = graph
            .mentions
            .iter()
            .find(|m| m.kind == MentionKind::Name)
            .unwrap()
            .clone();
        name.span = [0, 4];
        let id = name.id.clone();
        graph.mentions = vec![name];
        let occurrence = |start: usize, len: usize, pronoun: bool| IdentityObservation {
            span: [start, start + len],
            kind: CandidateKind::Person,
            pronoun,
            quoted: false,
            candidates: Vec::new(),
        };
        for distance in [LOOKBACK - 1, LOOKBACK, LOOKBACK + 1] {
            let text = format!("Nora 🐉{}she", " ".repeat(distance - "Nora 🐉".len()));
            let (links, clipped) = review(
                &text,
                &opts,
                &graph,
                &[occurrence(0, 4, false), occurrence(distance, 3, true)],
                &Context::default(),
            )
            .unwrap();
            assert!(!clipped);
            assert_eq!(links[0].character.is_some(), distance <= LOOKBACK);
        }
        let text = "Nora left. “She stayed.” “She returned.”";
        let items = [
            occurrence(0, 4, false),
            occurrence(text.find("She").unwrap(), 3, true),
            occurrence(text.rfind("She").unwrap(), 3, true),
        ];
        let (observed, _) = review(text, &opts, &graph, &items, &Context::default()).unwrap();
        assert_eq!(observed.len(), 2);
        assert!(observed.iter().all(|p| p.basis == LinkBasis::Unresolved));

        let mut text = "Nora ".to_owned();
        let mut items = vec![occurrence(0, 4, false)];
        for _ in 0..=MAX_DEPTH + 1 {
            text.push_str(&" ".repeat(170));
            items.push(occurrence(text.len(), 3, true));
            text.push_str("she");
        }
        let (links, _) = review(&text, &opts, &graph, &items, &Context::default()).unwrap();
        assert_eq!(links[0].basis, LinkBasis::UniqueName);
        assert_eq!(links[MAX_DEPTH as usize].character, Some(id));
        assert_eq!(links[MAX_DEPTH as usize].depth, MAX_DEPTH);
        assert_eq!(links[MAX_DEPTH as usize + 1].basis, LinkBasis::Unresolved);
    }

    #[test]
    fn a_forward_name_must_own_the_only_compatible_main_subject() {
        let options = Options::default();
        let mut graph = analyze_document("Nora arrived.", &options).unwrap();
        let mut n = graph
            .mentions
            .iter()
            .find(|m| m.kind == MentionKind::Name)
            .unwrap()
            .clone();
        let input = "When she left, Nora stayed.";
        let a = input.find("Nora").unwrap();
        n.span = [a, a + 4];
        graph.mentions = vec![n];
        let mut occurrences = [[5, 8], [a, a + 4]].map(|span| IdentityObservation {
            span,
            pronoun: span[0] == 5,
            kind: CandidateKind::Person,
            quoted: false,
            candidates: Vec::new(),
        });
        let decide = |items: &[IdentityObservation]| {
            review(input, &options, &graph, items, &Context::default())
                .unwrap()
                .0
                .remove(0)
        };
        let link = decide(&occurrences);
        assert_eq!(link.basis, LinkBasis::ForwardReference);
        assert_eq!(link.antecedent, Some([a, a + 4]));
        occurrences[1].candidates = ["nora", "nora_jones"]
            .map(|id| super::super::IdentityCandidate {
                id: id.into(),
                confidence: None,
                antecedent: None,
                descriptive: false,
            })
            .into();
        assert!(decide(&occurrences).character.is_none());
    }
}
