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
mod merge;
pub(crate) mod nominal;
mod prior;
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

/// The reader's analysis of `text` arranged into model windows. Spans inside the returned
/// passage are character offsets; `Source::byte_span` converts them.
pub(crate) fn prepare_windows<'a>(
    source: &'a scene::Source<'a>,
    document: &DocumentAnalysis,
    tokenizer: &Tokenizer,
    nominal: Option<&Regex>,
) -> Result<(scene::Passage<'a>, Vec<scene::Scene>)> {
    ensure!(
        source.text.len() <= 1_048_576,
        "window preparation accepts at most 1 MiB per input"
    );
    let evidence = evidence::Evidence::default();
    let mut passage = scene::Passage::new(source, document)?;
    passage.directional_tags = true;
    passage.expand(true);
    prepare_identities(&mut passage, &evidence, &Default::default(), true, true);
    let scenes =
        passage.expand_and_encode(tokenizer, scene::LONG_TOKENS, STRIDE, true, nominal, None)?;
    Ok((passage, scenes))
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
    *anchors = prepare_roster(source.text, document, Evidence::default())?;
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
    ensure!(
        text.len() <= 1_048_576,
        "roster preparation accepts at most 1 MiB per input"
    );
    let source = scene::Source::new(text);
    evidence.validate(source.len())?;
    let mut passage = scene::Passage::new(&source, document)?;
    passage.directional_tags = true;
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
mod parity {
    use crate::{Analysis, CharacterMention, CharacterProfile, Dialogue, DocumentAnalysis};

    #[derive(serde::Deserialize)]
    struct Input {
        text: String,
        reader: Reader,
        #[serde(default)]
        evidence: super::Evidence,
    }

    #[derive(serde::Deserialize)]
    struct Reader {
        characters: Vec<CharacterProfile>,
        mentions: Vec<CharacterMention>,
        dialogue: Dialogue,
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
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let Input {
                text,
                reader,
                evidence,
            } = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let mut document = DocumentAnalysis {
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
            };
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
