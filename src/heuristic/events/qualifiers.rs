use super::syntax::{adverb, participle, tokenize, Token};
use crate::{
    DocumentAnalysis, Factuality, Proposition, PropositionLinkKind, PropositionQualifier,
    PropositionQualifierKind, SemanticRole,
};
use std::collections::BTreeSet;

use PropositionQualifierKind::{
    AppliesFrom, AppliesUntil, Habitual, PastPerfect, Prospective, Retrospective,
    UnresolvedPerspective,
};

const CONTEXT_BYTES: usize = 384;

pub(super) fn qualify(text: &str, document: &mut DocumentAnalysis, threads: usize) {
    let mut anchors: Vec<_> = document.propositions.iter().map(|p| p.predicate).collect();
    anchors.sort_unstable();
    anchors.dedup();
    crate::parallel::pieces(&mut document.propositions, threads, |propositions| {
        qualify_each(text, &anchors, propositions);
    });
    let prior: BTreeSet<_> = document
        .propositions
        .iter()
        .filter(|p| p.factuality == Factuality::Hypothetical)
        .filter(|p| p.qualifiers.iter().any(|q| q.kind == PastPerfect))
        .map(|p| p.predicate)
        .collect();
    let consequence: BTreeSet<_> = document
        .propositions
        .iter()
        .filter(|p| p.factuality == Factuality::Hypothetical)
        .filter(|p| {
            let mut tokens = Vec::new();
            tokenize(&text[p.span[0]..p.span[1]], p.span[0], &[], &mut tokens);
            tokens
                .windows(3)
                .any(|words| words[0].is("would") && words[1].is("have") && participle(words[2]))
        })
        .map(|p| p.predicate)
        .collect();
    let counterfactual: BTreeSet<_> = document
        .proposition_links
        .iter()
        .filter(|l| l.kind == PropositionLinkKind::Condition)
        .filter(|l| prior.contains(&l.from) && consequence.contains(&l.to))
        .flat_map(|l| [l.from, l.to])
        .collect();
    for p in &mut document.propositions {
        if counterfactual.contains(&p.predicate) {
            p.factuality = Factuality::Counterfactual;
        }
    }
}

fn qualify_each(text: &str, anchors: &[[usize; 2]], propositions: &mut [Proposition]) {
    let mut tokens = Vec::new();
    for p in propositions {
        let boundaries: Vec<_> = p
            .arguments
            .iter()
            .filter(|a| a.role == SemanticRole::Time)
            .filter_map(|a| {
                let phrase = text.get(a.span[0]..a.span[1])?;
                let first = phrase.split_whitespace().next()?;
                let kind =
                    if first.eq_ignore_ascii_case("since") || first.eq_ignore_ascii_case("from") {
                        AppliesFrom
                    } else if first.eq_ignore_ascii_case("until") {
                        AppliesUntil
                    } else {
                        return None;
                    };
                Some((kind, a.span))
            })
            .collect();
        for (kind, span) in boundaries {
            add(p, kind, span);
        }
        let [start, end] = p.predicate;
        let mut lo = start
            .saturating_sub(CONTEXT_BYTES)
            .max(p.span[0].saturating_sub(64));
        let mut hi = end.saturating_add(CONTEXT_BYTES).min(p.span[1]);
        while !text.is_char_boundary(lo) {
            lo += 1;
        }
        while !text.is_char_boundary(hi) {
            hi -= 1;
        }
        tokenize(&text[lo..hi], lo, &[], &mut tokens);
        let at = tokens.partition_point(|t| t.span[0] < start);
        if tokens.get(at).map(|t| t.span) != Some([start, end]) {
            continue;
        }
        let i = anchors.partition_point(|a| a[0] < start);
        let left = i
            .checked_sub(1)
            .map_or(p.span[0], |j| p.span[0].max(anchors[j][1]));
        let next = anchors.partition_point(|a| a[0] <= start);
        let right = anchors.get(next).map_or(p.span[1], |a| p.span[1].min(a[0]));
        let head = tokens.partition_point(|t| t.span[0] < left).min(at);
        let tail = tokens.partition_point(|t| t.span[0] < right).max(at + 1);
        let clause = &tokens[head..tail];
        let verb = at - head;

        // The parser gives "used to" its own enclosing proposition, outside the infinitive's span.
        if matches!(&tokens[..at], [.., used, to] if used.is("used") && to.is("to")) {
            let passive = tokens[..at - 2]
                .iter()
                .rev()
                .find(|t| !adverb(**t) && !t.is("not"))
                .is_some_and(|t| {
                    t.in_set(&[
                        "am", "are", "is", "was", "were", "be", "been", "being", "got", "get",
                        "gets",
                    ])
                });
            if !passive {
                add(
                    p,
                    Habitual,
                    [tokens[at - 2].span[0], tokens[at - 1].span[1]],
                );
            }
        }
        if matches!(&clause[..verb], [.., would, later] if would.is("would") && later.is("later")) {
            add(
                p,
                Prospective,
                [clause[verb - 2].span[0], clause[verb - 1].span[1]],
            );
        }
        if participle(clause[verb])
            || clause[verb].in_set(&[
                "been", "come", "done", "gone", "grown", "heard", "known", "seen", "shown",
                "spoken", "stood", "thought", "worn",
            ])
        {
            if let Some(had) = clause[..verb]
                .iter()
                .rev()
                .find(|t| !adverb(**t) && !t.in_set(&["not", "never", "been"]))
            {
                if had.is("had") {
                    add(p, PastPerfect, [had.span[0], end]);
                }
            }
        }

        for (j, pair) in clause.windows(2).enumerate() {
            let [a, b] = [pair[0], pair[1]];
            if !((a.is("every")
                && b.in_set(&[
                    "monday",
                    "tuesday",
                    "wednesday",
                    "thursday",
                    "friday",
                    "saturday",
                    "sunday",
                    "day",
                    "week",
                    "month",
                    "year",
                    "morning",
                    "evening",
                    "night",
                ]))
                || (a.in_set(&["years", "months", "weeks", "days", "hours"]) && b.is("earlier")))
            {
                continue;
            }
            let adjacent = if j + 1 < verb {
                let rest = &clause[j + 2..verb];
                !rest.is_empty()
                    && (rest[0].is(",")
                        || rest[0].word.chars().next().is_some_and(char::is_uppercase)
                        || rest[0].in_set(&["he", "she", "they", "we", "i", "you", "it"]))
                    && !rest[usize::from(rest[0].is(","))..]
                        .iter()
                        .copied()
                        .any(clause_boundary)
                    && (j == 0
                        || !clause[j - 1].lexical()
                        || clause[j - 1]
                            .in_set(&["many", "several", "two", "three", "four", "five"]))
            } else if j > verb {
                !clause[verb + 1..j].iter().copied().any(clause_boundary)
                    && clause.get(j + 2).map_or(true, |t| {
                        !t.lexical()
                            || t.in_set(&[
                                "at", "in", "after", "before", "until", "with", "without",
                            ])
                    })
            } else {
                false
            };
            if adjacent {
                add(
                    p,
                    if a.is("every") {
                        Habitual
                    } else {
                        Retrospective
                    },
                    [a.span[0], b.span[1]],
                );
            }
        }
        if p.utterance.is_none()
            && p.factuality == Factuality::Question
            && clause
                .iter()
                .take(verb + 1)
                .any(|t| t.in_set(&["was", "were", "did", "had"]))
        {
            if let Some(deictic) = clause[verb + 1..]
                .iter()
                .take_while(|t| !clause_boundary(**t))
                .find(|t| t.in_set(&["here", "now", "today"]))
            {
                add(p, UnresolvedPerspective, deictic.span);
            }
        }
    }
}

fn clause_boundary(t: Token<'_>) -> bool {
    !t.lexical()
        || t.in_set(&[
            "and", "but", "or", "that", "because", "when", "although", "while", "if",
        ])
}

fn add(p: &mut Proposition, kind: PropositionQualifierKind, cue: [usize; 2]) {
    let qualifier = PropositionQualifier { kind, cue };
    if !p.qualifiers.contains(&qualifier) {
        p.qualifiers.push(qualifier);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze_document, Options};

    fn evidence(text: &str) -> Vec<(&str, PropositionQualifierKind, &str)> {
        let doc = analyze_document(text, &Options::default()).unwrap();
        doc.propositions
            .into_iter()
            .flat_map(|p| {
                let predicate = &text[p.predicate[0]..p.predicate[1]];
                p.qualifiers
                    .into_iter()
                    .map(move |q| (predicate, q.kind, &text[q.cue[0]..q.cue[1]]))
            })
            .collect()
    }

    #[test]
    fn qualifiers_ground_only_the_matching_lexical_predicate() {
        for (text, expected) in [
            (
                "Éva used to open the gate.",
                vec![("open", Habitual, "used to")],
            ),
            (
                "Years earlier, Éva opened the gate.",
                vec![("opened", Retrospective, "Years earlier")],
            ),
            (
                "Every Sunday, Éva opened the gate.",
                vec![("opened", Habitual, "Every Sunday")],
            ),
            (
                "Éva opened the gate, but Ben closed it every Sunday.",
                vec![("closed", Habitual, "every Sunday")],
            ),
            (
                "Éva remembered that she had opened the gate years earlier.",
                vec![
                    ("opened", PastPerfect, "had opened"),
                    ("opened", Retrospective, "years earlier"),
                ],
            ),
            (
                "Éva would later open the gate.",
                vec![("open", Prospective, "would later")],
            ),
            (
                "Éva had already closed it.",
                vec![("closed", PastPerfect, "had already closed")],
            ),
            (
                "Why was she here now?",
                vec![("was", UnresolvedPerspective, "here")],
            ),
        ] {
            assert_eq!(evidence(text), expected, "{text}");
        }
    }

    #[test]
    fn qualifiers_preserve_literal_usage_and_direct_questions() {
        let literal = "Ada arrived later.";
        let doc = analyze_document(literal, &Options::default()).unwrap();
        assert!(doc
            .propositions
            .iter()
            .any(|p| &literal[p.predicate[0]..p.predicate[1]] == "arrived"));
        for text in [
            "Éva was used to cold weather.",
            "The key was used to open the gate.",
            "The clerk read every Sunday newspaper.",
            "Every Sunday brought a surprise.",
            "Éva had a key. She arrived later.",
            "The later train arrived.",
            "Éva asked, “Why was she here now?”",
            "Why was Éva upset?",
            "Is she here now?",
            "Perhaps Éva remembered the gate.",
        ] {
            assert_eq!(evidence(text), [], "{text}");
        }
    }
}
