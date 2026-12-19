#![cfg(feature = "pos")]
//! English part-of-speech accuracy on labeled fixtures. `english-dev.txt` tuned the rules;
//! `english-heldout.txt` was frozen before the rules were written and is never tuned on.

use narrative_graph::pos::{tag, PosTagging, Upos};

struct Item {
    text: String,
    /// Byte span and tag of each gold token.
    gold: Vec<(usize, usize, Upos)>,
}

fn load(source: &str) -> Vec<Item> {
    let lines: Vec<&str> = source
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    assert!(
        lines.len() % 2 == 0,
        "every item needs a text line and a token line"
    );
    lines
        .chunks(2)
        .map(|pair| {
            let (text, tokens) = (pair[0], pair[1]);
            let mut at = 0;
            let gold = tokens
                .split(' ')
                .map(|token| {
                    let (form, upos) = token.rsplit_once('/').expect("token is form/TAG");
                    let upos: Upos = upos
                        .parse()
                        .unwrap_or_else(|_| panic!("bad tag in {token}"));
                    at = text.len() - text[at..].trim_start().len();
                    assert!(
                        text[at..].starts_with(form),
                        "{form:?} does not follow position {at} of {text:?}"
                    );
                    let span = (at, at + form.len(), upos);
                    at += form.len();
                    span
                })
                .collect();
            assert!(text[at..].trim().is_empty(), "tokens do not cover {text:?}");
            Item {
                text: text.to_string(),
                gold,
            }
        })
        .collect()
}

/// Correct tokens, total tokens, and a line per error. A token whose span the tagger does not
/// reproduce counts as wrong.
fn score(items: &[Item]) -> (usize, usize, Vec<String>) {
    let mut correct = 0;
    let mut total = 0;
    let mut errors = Vec::new();
    for item in items {
        let PosTagging::Tagged { spans, .. } = tag(&item.text, "en").unwrap() else {
            panic!("English was not tagged");
        };
        for &(start, end, gold) in &item.gold {
            total += 1;
            let predicted = spans
                .iter()
                .find(|s| s.start == start && s.end == end)
                .map(|s| s.upos);
            if predicted == Some(gold) {
                correct += 1;
            } else {
                errors.push(format!(
                    "{:?} gold {gold} got {predicted:?} in {:?}",
                    &item.text[start..end],
                    item.text
                ));
            }
        }
    }
    (correct, total, errors)
}

#[test]
fn english_dev_accuracy() {
    let items = load(include_str!("pos/english-dev.txt"));
    let (correct, total, errors) = score(&items);
    if std::env::var_os("POS_ERRORS").is_some() {
        for error in &errors {
            eprintln!("{error}");
        }
    }
    let accuracy = correct as f64 / total as f64;
    eprintln!("dev: {correct}/{total} = {:.1}%", accuracy * 100.0);
    assert!(accuracy >= 0.97, "dev accuracy {accuracy:.3}");
}

#[test]
fn english_heldout_accuracy() {
    let items = load(include_str!("pos/english-heldout.txt"));
    let (correct, total, errors) = score(&items);
    if std::env::var_os("POS_ERRORS").is_some() {
        for error in &errors {
            eprintln!("{error}");
        }
    }
    let accuracy = correct as f64 / total as f64;
    eprintln!("held-out: {correct}/{total} = {:.1}%", accuracy * 100.0);
    // Measured 783/793 (98.7%) when the rules were frozen; the floor leaves room for rule changes.
    assert!(accuracy >= 0.95, "held-out accuracy {accuracy:.3}");
}

/// Tags from separately shipped Universal Dependencies models, scored through
/// [`narrative_graph::pos::tag_with_model`] on UD test sets the models were not trained on. Each
/// sentence's raw text is tagged, so the model's own tokenizer is scored too: a token counts as
/// right only when its span and its tag both match the gold token.
#[cfg(feature = "ud")]
mod models {
    use narrative_graph::pos::{tag_with_model, PosTagging, Upos};
    use narrative_graph::ud::{read_conllu, Sentence, UdModel};
    use std::collections::HashSet;
    use std::path::PathBuf;

    /// The gold surface tokens of a sentence over its own text, each tagged with its syntactic head
    /// word, or `None` when the forms do not spell the text.
    fn gold_tokens(s: &Sentence) -> Option<Vec<(usize, usize, Upos)>> {
        let mut at = 0;
        let mut out = Vec::new();
        for token in &s.surface {
            at += s.text[at..].len() - s.text[at..].trim_start().len();
            if !s.text[at..].starts_with(&token.form) {
                return None;
            }
            let end = at + token.form.len();
            let words = token.words.clone();
            let head = words
                .clone()
                .find(|&w| {
                    let governor = s.words[w].head;
                    governor == 0 || !words.contains(&(governor - 1))
                })
                .unwrap_or(words.start);
            let upos = s.words[head].upos.parse().expect("gold tag is UPOS");
            out.push((at, end, upos));
            at = end;
        }
        Some(out)
    }

    #[test]
    #[ignore = "reads UD r2.19 test sets from UD_TREEBANKS_DIR and models from UD_MODELS_DIR"]
    fn model_tags_on_held_out_treebanks() {
        let dir = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
        let (treebanks, models) = (dir("UD_TREEBANKS_DIR"), dir("UD_MODELS_DIR"));
        let sets = [
            ("de", "UD_German-GSD/de_gsd-ud-test.conllu"),
            ("es", "UD_Spanish-AnCora/es_ancora-ud-test.conllu"),
            ("es", "UD_Spanish-GSD/es_gsd-ud-test.conllu"),
            ("fr", "UD_French-GSD/fr_gsd-ud-test.conllu"),
            ("fr", "UD_French-Sequoia/fr_sequoia-ud-test.conllu"),
            ("it", "UD_Italian-MarkIT/it_markit-ud-test.conllu"),
            ("it", "UD_Italian-Valico/it_valico-ud-test.conllu"),
            ("pt", "UD_Portuguese-Bosque/pt_bosque-ud-test.conllu"),
            (
                "pt",
                "UD_Portuguese-Porttinari/pt_porttinari-ud-test.conllu",
            ),
        ];
        let mut loaded: Option<(&str, UdModel)> = None;
        for (language, file) in sets {
            if loaded.as_ref().map(|(l, _)| *l) != Some(language) {
                let bytes = std::fs::read(models.join(format!("{language}.ngud"))).expect(language);
                loaded = Some((language, UdModel::from_bytes(&bytes).expect(language)));
            }
            let model = &loaded.as_ref().expect("loaded above").1;
            let source = std::fs::read_to_string(treebanks.join(file)).expect(file);
            let (mut gold, mut found, mut right, mut skipped) = (0usize, 0usize, 0usize, 0usize);
            for s in read_conllu(&source) {
                let Some(tokens) = gold_tokens(&s) else {
                    skipped += 1;
                    continue;
                };
                let PosTagging::Tagged { spans, .. } = tag_with_model(&s.text, model).unwrap()
                else {
                    panic!("a model always tags");
                };
                let expected: HashSet<_> = tokens.iter().copied().collect();
                gold += tokens.len();
                found += spans.len();
                right += spans
                    .iter()
                    .filter(|t| expected.contains(&(t.start, t.end, t.upos)))
                    .count();
            }
            let f1 = 2.0 * right as f64 / (gold + found) as f64;
            eprintln!(
                "{file}: UPOS F1 {:.1}% ({right}/{gold} gold, {right}/{found} tagged, {skipped} sentences skipped)",
                100.0 * f1
            );
            assert!(gold > 5_000 && skipped * 100 < gold, "{file}");
            assert!(f1 > 0.90, "{file}: {f1}");
        }
    }
}
