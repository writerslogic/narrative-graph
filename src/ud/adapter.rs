//! Universal Dependencies trees as the extractor's [`SyntaxToken`]s.
//!
//! UD hangs an adposition off its noun (`obl` + `case`) and a copula off its predicate (`cop`); the
//! extractor reads them the other way round, as spaCy's English scheme does, so both are hoisted.
//! A multiword token keeps one word, its first governed from outside, so that spans stay disjoint.

use super::{feature, UdWord};
use crate::syntax::{Dependency, SyntaxKind, SyntaxToken};

/// Relations a copula takes over from its predicate.
const CLAUSAL: [&str; 9] = [
    "nsubj", "csubj", "aux", "mark", "advmod", "expl", "cc", "punct", "advcl",
];

fn base(deprel: &str) -> &str {
    deprel.split(':').next().unwrap_or(deprel)
}

fn kind(word: &UdWord) -> SyntaxKind {
    let form = feature(&word.feats, "VerbForm");
    match word.upos.as_str() {
        "VERB" => match form {
            Some("Inf") => SyntaxKind::Infinitive,
            Some("Part" | "Ger") => SyntaxKind::Participle,
            _ => SyntaxKind::Verb,
        },
        "AUX" => SyntaxKind::Auxiliary,
        "ADJ" => SyntaxKind::Adjective,
        "NOUN" | "PROPN" | "PRON" | "NUM" => SyntaxKind::Nominal,
        "PUNCT" | "SYM" => SyntaxKind::Punctuation,
        _ => SyntaxKind::Other,
    }
}

fn dependency(word: &UdWord) -> Dependency {
    let negative = feature(&word.feats, "Polarity") == Some("Neg");
    match word.deprel.as_str() {
        "root" => Dependency::Root,
        "nsubj:pass" | "csubj:pass" => Dependency::PassiveSubject,
        "aux:pass" => Dependency::PassiveAuxiliary,
        "acl:relcl" => Dependency::RelativeClause,
        "nmod:poss" => Dependency::Possessor,
        "compound:prt" => Dependency::Particle,
        "obl:tmod" | "nmod:tmod" | "obl:npmod" => Dependency::Temporal,
        rel => match base(rel) {
            "nsubj" | "csubj" => Dependency::Subject,
            "obj" => Dependency::Object,
            "iobj" => Dependency::IndirectObject,
            "ccomp" => Dependency::Complement,
            "xcomp" => Dependency::OpenComplement,
            "acl" | "advcl" => Dependency::Clause,
            "conj" => Dependency::Conjunct,
            "aux" => Dependency::Auxiliary,
            "mark" => Dependency::Marker,
            "advmod" if negative => Dependency::Negation,
            "advmod" => Dependency::Adverb,
            "expl" if rel == "expl" => Dependency::Expletive,
            "cc" => Dependency::Coordinator,
            _ => Dependency::Other,
        },
    }
}

/// The extractor's tokens for parsed words, in source order. `words` must be what
/// [`super::UdModel::parse`] returns for the same text.
pub fn syntax_tokens(words: &[UdWord]) -> Vec<SyntaxToken> {
    let n = words.len();
    let mut heads: Vec<Option<usize>> = words.iter().map(|w| w.head.filter(|&h| h < n)).collect();
    let mut deps: Vec<Dependency> = words.iter().map(dependency).collect();
    let mut kinds: Vec<SyntaxKind> = words.iter().map(kind).collect();

    // An adposition governs its noun: `allée -> à -> Paris`.
    for c in 0..n {
        if base(&words[c].deprel) != "case" {
            continue;
        }
        let Some(noun) = heads[c] else { continue };
        let agent = words[noun].deprel == "obl:agent";
        heads[c] = heads[noun];
        deps[c] = if agent {
            Dependency::AgentPhrase
        } else if heads[c].is_none() {
            Dependency::Root
        } else {
            Dependency::Preposition
        };
        heads[noun] = Some(c);
        deps[noun] = Dependency::PrepositionalObject;
    }
    // A copula governs its predicate and the clause around it: `Elle -> est -> heureuse`.
    for c in 0..n {
        if base(&words[c].deprel) != "cop" {
            continue;
        }
        let Some(predicate) = heads[c] else { continue };
        if heads[predicate] == Some(c) {
            continue;
        }
        heads[c] = heads[predicate];
        deps[c] = deps[predicate];
        kinds[c] = SyntaxKind::Auxiliary;
        heads[predicate] = Some(c);
        deps[predicate] = Dependency::Predicate;
        for d in 0..n {
            if d != c && heads[d] == Some(predicate) && CLAUSAL.contains(&base(&words[d].deprel)) {
                heads[d] = Some(c);
            }
        }
    }

    // One word per surface token: the first whose governor lies outside it. A dropped word's
    // dependents go to its own governor, an ancestor, so no cycle can form.
    let mut keep = vec![true; n];
    let mut group_head = vec![usize::MAX; n];
    let mut start = 0;
    while start < n {
        let mut end = start + 1;
        while end < n && words[end].span == words[start].span {
            end += 1;
        }
        if end - start > 1 {
            let inside = |h: Option<usize>| h.is_some_and(|h| (start..end).contains(&h));
            let kept = (start..end).find(|&i| !inside(heads[i])).unwrap_or(start);
            for i in start..end {
                if i != kept {
                    keep[i] = false;
                    group_head[i] = kept;
                }
            }
        }
        start = end;
    }
    // Where a dependent of `h` attaches once dropped words are gone.
    let resolve = |mut h: usize| {
        for _ in 0..n {
            if keep[h] {
                return Some(h);
            }
            match heads[h] {
                Some(up) => h = up,
                None => return Some(group_head[h]),
            }
        }
        None
    };
    let stand_in: Vec<Option<usize>> = (0..n).map(resolve).collect();
    let mut index = vec![usize::MAX; n];
    let mut next = 0;
    for i in 0..n {
        if keep[i] {
            index[i] = next;
            next += 1;
        }
    }
    (0..n)
        .filter(|&i| keep[i])
        .map(|i| {
            let mut governor = heads[i].and_then(|h| stand_in[h]);
            if governor == Some(i) {
                governor = None;
            }
            let head = governor.map_or(index[i], |h| index[h]);
            SyntaxToken {
                span: words[i].span,
                head,
                kind: kinds[i],
                dependency: if head == index[i] {
                    Dependency::Root
                } else if deps[i] == Dependency::Root {
                    Dependency::Other
                } else {
                    deps[i]
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(
        span: [usize; 2],
        upos: &str,
        feats: &str,
        head: Option<usize>,
        deprel: &str,
    ) -> UdWord {
        UdWord {
            span,
            form: String::new(),
            lemma: String::new(),
            upos: upos.into(),
            feats: feats.into(),
            head,
            deprel: deprel.into(),
            sentence: 0,
        }
    }

    #[test]
    fn adpositions_and_copulas_govern_and_a_multiword_token_keeps_one_word() {
        // "Marie est allée au marché." with `au` = `à` + `le`.
        let words = [
            word([0, 5], "PROPN", "", Some(2), "nsubj"),
            word([6, 9], "AUX", "VerbForm=Fin", Some(2), "aux"),
            word([10, 15], "VERB", "VerbForm=Part", None, "root"),
            word([16, 18], "ADP", "", Some(5), "case"),
            word([16, 18], "DET", "", Some(5), "det"),
            word([19, 25], "NOUN", "", Some(2), "obl"),
            word([25, 26], "PUNCT", "", Some(2), "punct"),
        ];
        let tokens = syntax_tokens(&words);
        assert_eq!(tokens.len(), 6);
        let au = &tokens[3];
        assert_eq!((au.head, au.dependency), (2, Dependency::Preposition));
        assert_eq!(
            (tokens[4].head, tokens[4].dependency),
            (3, Dependency::PrepositionalObject)
        );
        assert_eq!(
            (tokens[2].head, tokens[2].kind),
            (2, SyntaxKind::Participle)
        );
        assert_eq!(tokens[0].dependency, Dependency::Subject);

        // "Elle est heureuse."
        let words = [
            word([0, 4], "PRON", "", Some(2), "nsubj"),
            word([5, 8], "AUX", "", Some(2), "cop"),
            word([9, 17], "ADJ", "", None, "root"),
            word([17, 18], "PUNCT", "", Some(2), "punct"),
        ];
        let tokens = syntax_tokens(&words);
        assert_eq!(
            (tokens[1].head, tokens[1].dependency),
            (1, Dependency::Root)
        );
        assert_eq!(
            (tokens[2].head, tokens[2].dependency),
            (1, Dependency::Predicate)
        );
        assert_eq!(tokens[0].head, 1);
    }
}
