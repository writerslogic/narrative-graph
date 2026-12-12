//! Roster and window preparation for the multi-head narrative model: the reader's lines,
//! mentions and cast arranged into 2000-token windows with a 24-slot roster, the inputs the
//! model was trained on.

use std::collections::BTreeMap;

use anyhow::{ensure, Result};
use regex::Regex;
use tokenizers::Tokenizer;

use crate::{Dialogue, DocumentAnalysis, MentionKind};

mod canonical;
mod constraints;
mod evidence;
pub(crate) use evidence::Evidence;
mod layout;
mod lazy;
mod merge;
mod names;
pub(crate) mod nominal;
mod prior;
pub(crate) mod runtime;
pub(crate) mod scene;

pub(crate) type Assignments = BTreeMap<scene::Span, (String, MentionKind)>;

/// Inference stride between 2000-token windows, as in training.
pub(crate) const STRIDE: usize = 512;

fn prepare_identities(
    passage: &mut scene::Passage<'_>,
    evidence: &evidence::Evidence,
    overrides: &BTreeMap<String, String>,
    strict: bool,
    reporting_candidates: bool,
) {
    passage.corroborate(&evidence.clusters);
    if strict {
        constraints::isolate_named_collisions(passage, overrides);
    }
    canonical::apply(passage, &evidence.clusters);
    prior::apply(passage, evidence, reporting_candidates);
}

/// Windows for a manuscript from the reader's own analysis: quotations the reader left out are
/// recovered first, as the training data's were, then windows are prepared as in training.
pub(crate) fn document_windows<'a>(
    source: &'a scene::Source<'a>,
    document: &mut DocumentAnalysis,
    anchors: &'a mut Vec<Option<String>>,
    tokenizer: &Tokenizer,
) -> Result<(scene::Passage<'a>, Vec<scene::Scene>)> {
    names::clean_ids(source.text, document);
    let mut passage = scene::Passage::new(source, document)?;
    passage.recover_quotations();
    let mut lines = std::mem::take(&mut passage.lines);
    drop(passage);
    lines.sort_by_key(|line| line.span);
    for line in &mut lines {
        line.span = source.byte_span(line.span);
        for span in &mut line.spoken_spans {
            *span = source.byte_span(*span);
        }
    }
    document.dialogue = Dialogue::from_lines(lines);
    windows(source, document, anchors, tokenizer, None, true)
}

/// Windows prepared the way the training data was: roster preparation over the reader's
/// analysis (whose lines already include recovered quotations), then windows over the merged
/// lines using the roster's anchors. Returns the passage, its windows and the merged analysis.
pub(crate) fn training_windows<'a>(
    source: &'a scene::Source<'a>,
    document: &mut DocumentAnalysis,
    anchors: &'a mut Vec<Option<String>>,
    tokenizer: &Tokenizer,
    nominal: Option<&Regex>,
) -> Result<(scene::Passage<'a>, Vec<scene::Scene>)> {
    windows(source, document, anchors, tokenizer, nominal, false)
}

/// `raw` marks a reader other than the one the training data came from, whose clusters join
/// name forms that training clusters kept apart.
fn windows<'a>(
    source: &'a scene::Source<'a>,
    document: &mut DocumentAnalysis,
    anchors: &'a mut Vec<Option<String>>,
    tokenizer: &Tokenizer,
    nominal: Option<&Regex>,
    raw: bool,
) -> Result<(scene::Passage<'a>, Vec<scene::Scene>)> {
    *anchors = prepare_roster_with(source.text, document, Evidence::default(), raw)?;
    let mut passage = scene::Passage::new(source, document)?;
    passage.directional_tags = true;
    let scenes = passage.expand_and_encode(
        tokenizer,
        scene::LONG_TOKENS,
        STRIDE,
        true,
        nominal,
        Some(anchors.as_slice()),
    )?;
    Ok((passage, scenes))
}

/// Prepare the character and reporting evidence used before selecting a roster: the reader's
/// characters, mentions and lines after identity preparation, plus each line's anchor. Spans
/// are UTF-8 byte offsets. Kept for parity with the preparation that built the training data.
#[doc(hidden)]
pub(crate) fn prepare_roster(
    text: &str,
    document: &mut DocumentAnalysis,
    evidence: Evidence,
) -> Result<Vec<Option<String>>> {
    prepare_roster_with(text, document, evidence, false)
}

fn prepare_roster_with(
    text: &str,
    document: &mut DocumentAnalysis,
    evidence: Evidence,
    raw: bool,
) -> Result<Vec<Option<String>>> {
    ensure!(
        text.len() <= 1_048_576,
        "roster preparation accepts at most 1 MiB per input"
    );
    let source = scene::Source::new(text);
    evidence.validate(source.len())?;
    let mut passage = scene::Passage::new(&source, document)?;
    passage.directional_tags = true;
    if raw {
        passage.name_modifiers = Some(constraints::modifier_words(text));
    }
    prepare_identities(&mut passage, &evidence, &Default::default(), true, true);
    let anchors = (0..passage.lines.len())
        .map(|index| passage.anchor(index).map(str::to_owned))
        .collect();
    document.characters = passage.profiles.into_values().collect();
    document.mentions = passage
        .raw_mentions
        .into_iter()
        .map(|mut mention| {
            mention.span = source.byte_span(mention.span);
            mention
        })
        .collect();
    document.dialogue = Dialogue::from_lines(merge::merge_interrupted(
        text,
        passage
            .lines
            .into_iter()
            .map(|mut line| {
                line.span = source.byte_span(line.span);
                for span in &mut line.spoken_spans {
                    *span = source.byte_span(*span);
                }
                line
            })
            .collect(),
    ));
    Ok(anchors)
}

#[cfg(test)]
fn parity_input(path: &std::path::Path) -> (String, crate::DocumentAnalysis) {
    let input: parity::Input = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    (input.text, parity::document(input.reader))
}

#[cfg(test)]
mod parity {
    use crate::{Analysis, CharacterMention, CharacterProfile, Dialogue, DocumentAnalysis};

    #[derive(serde::Deserialize)]
    pub(super) struct Input {
        pub text: String,
        pub reader: Reader,
        #[serde(default)]
        evidence: super::Evidence,
    }

    #[derive(serde::Deserialize)]
    pub(super) struct Reader {
        characters: Vec<CharacterProfile>,
        mentions: Vec<CharacterMention>,
        dialogue: Dialogue,
    }

    pub(super) fn document(reader: Reader) -> DocumentAnalysis {
        DocumentAnalysis {
            analysis: Analysis {
                candidates: Vec::new(),
                aggregates: Vec::new(),
                conflicts: Vec::new(),
            },
            characters: reader.characters,
            mentions: reader.mentions,
            dialogue: reader.dialogue,
            timeline: Vec::new(),
            events: Vec::new(),
            knowledge: Vec::new(),
            locks: Vec::new(),
            transfers: Vec::new(),
            attributes: Vec::new(),
            propositions: Vec::new(),
            proposition_links: Vec::new(),
        }
    }

    /// Writes `prepare_roster` output for every `*.json` input in `JOINT_ROSTER_IN` to
    /// `JOINT_ROSTER_OUT`, in the original `prepare_roster` example's format, so the
    /// preparation can be compared with the build that produced the training data.
    #[test]
    #[ignore = "needs JOINT_ROSTER_IN and JOINT_ROSTER_OUT"]
    fn roster_preparation_matches_the_training_build() {
        let input = std::path::PathBuf::from(std::env::var_os("JOINT_ROSTER_IN").unwrap());
        let output = std::path::PathBuf::from(std::env::var_os("JOINT_ROSTER_OUT").unwrap());
        std::fs::create_dir_all(&output).unwrap();
        for entry in std::fs::read_dir(&input).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().map_or(true, |e| e != "json") {
                continue;
            }
            let Input {
                text,
                reader,
                evidence,
            } = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let mut document = document(reader);
            if let Some(windows) = std::env::var_os("JOINT_WINDOWS_OUT") {
                let tokenizer = super::scene::tokenizer(
                    std::path::Path::new(&std::env::var_os("JOINT_TOKENIZER").unwrap()),
                    super::scene::LONG_TOKENS,
                )
                .unwrap();
                let nominal = std::env::var_os("JOINT_NOMINAL").and_then(|bundle| {
                    super::nominal::open(std::path::Path::new(&bundle)).unwrap()
                });
                let source = super::scene::Source::new(&text);
                let mut merged = document.clone();
                let mut anchors = Vec::new();
                let (_, scenes) = super::training_windows(
                    &source,
                    &mut merged,
                    &mut anchors,
                    &tokenizer,
                    nominal.as_ref(),
                )
                .unwrap();
                let rows: Vec<_> = scenes
                    .iter()
                    .map(|scene| {
                        serde_json::json!({
                            "ids": scene.ids, "quote": scene.quotes, "name": scene.names,
                            "mention": scene.mentions, "kind": scene.kind, "linked": scene.linked,
                            "cue": scene.cue, "roster": scene.roster, "qindex": scene.turns,
                        })
                    })
                    .collect();
                std::fs::create_dir_all(&windows).unwrap();
                std::fs::write(
                    std::path::Path::new(&windows).join(path.file_name().unwrap()),
                    serde_json::to_vec(&rows).unwrap(),
                )
                .unwrap();
            }
            let anchors = super::prepare_roster(&text, &mut document, evidence).unwrap();
            let result = serde_json::json!({
                "characters": document.characters,
                "mentions": document.mentions,
                "dialogue": document.dialogue,
                "anchors": anchors,
            });
            std::fs::write(
                output.join(path.file_name().unwrap()),
                serde_json::to_vec(&result).unwrap(),
            )
            .unwrap();
        }
    }
}

#[cfg(test)]
mod end_to_end {
    use super::parity_input;

    fn var(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var_os(name).unwrap())
    }

    /// Calls `visit` with the file stem, passage and windows of every roster input in
    /// `JOINT_ROSTER_IN`, prepared from the recorded training reader, or with `JOINT_FROM_TEXT`
    /// from this build's reader.
    fn each_input(
        visit: &mut dyn FnMut(String, &super::scene::Passage<'_>, &[super::scene::Scene]),
    ) {
        let tokenizer =
            super::scene::tokenizer(&var("JOINT_TOKENIZER"), super::scene::LONG_TOKENS).unwrap();
        let mut inputs: Vec<_> = std::fs::read_dir(var("JOINT_ROSTER_IN"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .collect();
        inputs.sort();
        for path in inputs {
            let (text, mut document) = parity_input(&path);
            let source = super::scene::Source::new(&text);
            let mut anchors = Vec::new();
            let (passage, scenes) = if std::env::var("JOINT_FROM_TEXT").is_ok_and(|v| v == "1") {
                document = crate::heuristic::analyze_document_as_trained(
                    &text,
                    &crate::Options::default(),
                )
                .unwrap();
                super::document_windows(&source, &mut document, &mut anchors, &tokenizer)
            } else {
                super::training_windows(&source, &mut document, &mut anchors, &tokenizer, None)
            }
            .unwrap();
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            visit(stem, &passage, &scenes);
        }
    }

    /// Speaker predictions of a multi-head export (`JOINT_MODEL`) for every roster input,
    /// written to `JOINT_PREDICTIONS` in predict_quotes.py's format, keyed by the file stem, so
    /// they can be scored like the SageMaker predictions.
    #[test]
    #[ignore = "needs JOINT_MODEL, JOINT_TOKENIZER, JOINT_ROSTER_IN and JOINT_PREDICTIONS"]
    fn speakers_match_the_scored_predictions() {
        let model =
            super::runtime::MultiHead::from_bytes(&std::fs::read(var("JOINT_MODEL")).unwrap())
                .unwrap();
        let mut result = serde_json::Map::new();
        each_input(&mut |stem, passage, scenes| {
            let choices = model.speakers(scenes).unwrap();
            let rows: serde_json::Map<_, _> = choices
                .into_iter()
                .map(|(turn, choice)| {
                    let span = super::runtime::first_spoken(passage, turn);
                    (
                        turn.to_string(),
                        serde_json::json!({
                            "name": choice.speaker,
                            "prob": (choice.probability * 10_000.).round() / 10_000.,
                            "span": span,
                        }),
                    )
                })
                .collect();
            result.insert(stem, rows.into());
        });
        std::fs::write(
            var("JOINT_PREDICTIONS"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }

    /// Each preparation stage for the recorded training reader ("rev14") and this build's
    /// reader ("main") on every roster input, written to `JOINT_STAGES_OUT/<stem>.json`: the
    /// reader's characters, mentions and lines; the prepared characters, merged lines and
    /// anchors; and each window's turns and roster. Locates where the two readers' windows
    /// diverge.
    #[test]
    #[ignore = "needs JOINT_TOKENIZER, JOINT_ROSTER_IN and JOINT_STAGES_OUT"]
    fn reader_stages() {
        let tokenizer =
            super::scene::tokenizer(&var("JOINT_TOKENIZER"), super::scene::LONG_TOKENS).unwrap();
        let out = var("JOINT_STAGES_OUT");
        std::fs::create_dir_all(&out).unwrap();
        let mut inputs: Vec<_> = std::fs::read_dir(var("JOINT_ROSTER_IN"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .collect();
        inputs.sort();
        for path in inputs {
            let (text, recorded) = parity_input(&path);
            let source = super::scene::Source::new(&text);
            let fresh =
                crate::heuristic::analyze_document_as_trained(&text, &crate::Options::default())
                    .unwrap();
            let mut stages = serde_json::Map::new();
            for (name, mut document) in [("rev14", recorded), ("main", fresh)] {
                let raw = serde_json::json!({
                    "characters": document.characters,
                    "mentions": document.mentions,
                    "lines": document.dialogue.lines,
                });
                let mut anchors = Vec::new();
                let windows: Vec<_> = {
                    let (_, scenes) = if name == "main" {
                        super::document_windows(&source, &mut document, &mut anchors, &tokenizer)
                    } else {
                        super::training_windows(
                            &source,
                            &mut document,
                            &mut anchors,
                            &tokenizer,
                            None,
                        )
                    }
                    .unwrap();
                    scenes
                        .iter()
                        .map(|scene| serde_json::json!({"turns": scene.turns, "roster": scene.roster}))
                        .collect()
                };
                stages.insert(
                    name.to_string(),
                    serde_json::json!({
                        "raw": raw,
                        "prepared": {
                            "characters": document.characters,
                            "lines": document.dialogue.lines,
                            "anchors": anchors,
                        },
                        "windows": windows,
                    }),
                );
            }
            std::fs::write(
                out.join(path.file_name().unwrap()),
                serde_json::to_vec(&stages).unwrap(),
            )
            .unwrap();
        }
    }

    /// The scorer's line spans and native aliases (line_spans.py and native_aliases.py formats,
    /// keyed by file stem) for the same windows, written to `JOINT_SCORER_OUT/spans.json` and
    /// `aliases.json`, so predictions from this build's reader are scored against its own lines.
    #[test]
    #[ignore = "needs JOINT_TOKENIZER, JOINT_ROSTER_IN and JOINT_SCORER_OUT"]
    fn scorer_inputs() {
        let (mut spans, mut aliases) = (serde_json::Map::new(), serde_json::Map::new());
        each_input(&mut |stem, passage, scenes| {
            let mut lines = serde_json::Map::new();
            let mut names: Vec<(String, Vec<(String, usize)>)> = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            for scene in scenes {
                for &turn in &scene.turns {
                    lines.insert(
                        turn.to_string(),
                        serde_json::json!(passage.lines[turn].spoken_spans),
                    );
                }
                for ((mention, &slot), &kind) in
                    scene.references.iter().zip(&scene.linked).zip(&scene.kind)
                {
                    if slot == 0 || kind != 0 || !seen.insert(mention.span[0]) {
                        continue;
                    }
                    let id = &scene.roster[slot as usize - 1];
                    let surface = passage.source.part(mention.span).to_string();
                    let at = names
                        .iter()
                        .position(|(name, _)| name == id)
                        .unwrap_or_else(|| {
                            names.push((id.clone(), Vec::new()));
                            names.len() - 1
                        });
                    let counts = &mut names[at].1;
                    match counts.iter_mut().find(|(text, _)| *text == surface) {
                        Some((_, count)) => *count += 1,
                        None => counts.push((surface, 1)),
                    }
                }
            }
            let ranked: serde_json::Map<_, _> = names
                .into_iter()
                .map(|(id, mut counts)| {
                    // Counter.most_common: by count, ties in first-seen order.
                    counts.sort_by_key(|count| std::cmp::Reverse(count.1));
                    let surfaces: Vec<_> = counts.into_iter().map(|(text, _)| text).collect();
                    (id, serde_json::json!(surfaces))
                })
                .collect();
            spans.insert(stem.clone(), lines.into());
            aliases.insert(stem, ranked.into());
        });
        let out = var("JOINT_SCORER_OUT");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("spans.json"), serde_json::to_vec(&spans).unwrap()).unwrap();
        std::fs::write(
            out.join("aliases.json"),
            serde_json::to_vec(&aliases).unwrap(),
        )
        .unwrap();
    }
}
