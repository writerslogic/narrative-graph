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
    let scenes = passage.expand_and_encode(tokenizer, scene::LONG_TOKENS, STRIDE, true, nominal)?;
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
    document.dialogue = Dialogue::from_lines(crate::heuristic::merge_interrupted(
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
        &crate::heuristic::pack::ENGLISH,
        crate::heuristic::QuoteMerging::Frozen,
    ));
    Ok(anchors)
}
