//! Window planning and output decoding. The model scores one `[CLS] … [SEP]`
//! window at a time; everything here is runtime-free arithmetic over the
//! tokenizer's offsets and the raw output buffers, so it is unit-tested without
//! a model.

use super::manifest::{NarrativeModelError, NER_LABEL_NAMES, NOMINAL_LABEL_NAMES};

/// Mentions or quotations one window may carry; the pair matrices are quadratic in it.
pub const WINDOW_SPAN_LIMIT: usize = 512;

/// `(text, label, start, end)` for one entity-head span.
pub type EntitySpan = (String, String, usize, usize);

/// The whole request text tokenized once without special tokens.
pub(super) struct Tokens {
    pub ids: Vec<i64>,
    pub offsets: Vec<(usize, usize)>,
    pub words: Vec<Option<u32>>,
    pub cls: i64,
    pub sep: i64,
}

/// One window's token range plus the request mentions and quotes that fall
/// entirely inside it as `(request index, local start, local end)`, where local
/// positions count `[CLS]` as 0.
pub(super) struct WindowPlan {
    pub token_start: usize,
    pub token_end: usize,
    /// Byte range the window covers; window starts never decrease even when
    /// byte-level tokenizers give adjacent tokens overlapping offsets.
    pub start: usize,
    pub end: usize,
    pub mentions: Vec<(usize, usize, usize)>,
    pub quotes: Vec<(usize, usize, usize)>,
}

/// Model inputs for one window; empty span lists carry a `[CLS]` placeholder
/// because the graph needs at least one index per span input.
pub(super) struct WindowInputs {
    pub ids: Vec<i64>,
    pub mention_starts: Vec<i64>,
    pub mention_ends: Vec<i64>,
    pub quote_starts: Vec<i64>,
    pub quote_ends: Vec<i64>,
}

/// One decoded window. Windows advance by half a window, so consecutive
/// windows overlap and a mention may appear in two.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NarrativeWindow {
    /// Byte range the window's tokens cover; starts are non-decreasing.
    pub start: usize,
    pub end: usize,
    pub entities: Vec<EntitySpan>,
    /// Nominal person-mention byte spans ("her mother").
    pub nominals: Vec<(usize, usize)>,
    /// Indices into the request's mentions whose tokens lie inside this window, ascending.
    pub mentions: Vec<usize>,
    /// Indices into the request's quotes whose tokens lie inside this window, ascending.
    pub quotes: Vec<usize>,
    /// `antecedents[i][0]` scores "no antecedent" (always 0); `antecedents[i][j + 1]`
    /// scores window mention `j` as the antecedent of window mention `i` (`j < i`).
    pub antecedents: Vec<Vec<f32>>,
    /// `speakers[q][0]` scores "speaker outside the window"; `speakers[q][j + 1]`
    /// scores window mention `j` as the speaker of window quote `q`.
    pub speakers: Vec<Vec<f32>>,
}

/// Raw output buffers of one window run, already shape-checked: `entity` is
/// `[1, L, 9]`, `nominal` `[1, L, 3]`, `antecedent` `[m', m']`, and `speaker`
/// `[q', m' + 1]`, where `m'`/`q'` count the placeholder when the window has no
/// mentions/quotes.
pub(super) struct WindowOutputs<'a> {
    pub entity: &'a [f32],
    pub nominal: &'a [f32],
    pub antecedent: &'a [f32],
    pub speaker: &'a [f32],
}

/// Source-logit columns for each canonical label of both token heads.
pub(super) struct LabelOrder<'a> {
    pub entity: &'a [usize],
    pub nominal: &'a [usize],
}

pub(super) fn tokenize(
    tokenizer: &tokenizers::Tokenizer,
    text: &str,
) -> Result<Tokens, NarrativeModelError> {
    let encoding = tokenizer
        .encode(text, false)
        .map_err(|_| NarrativeModelError::execution("tokenization_failed"))?;
    let offsets = encoding.get_offsets().to_vec();
    let monotone = offsets
        .windows(2)
        .all(|pair| pair[0].0 <= pair[1].0 && pair[0].1 <= pair[1].1);
    if !monotone
        || offsets.iter().any(|&(a, b)| {
            a > b || b > text.len() || !text.is_char_boundary(a) || !text.is_char_boundary(b)
        })
    {
        return Err(NarrativeModelError::incompatible(
            "tokenizer_invalid_offsets",
        ));
    }
    let special = |token: &str| {
        tokenizer
            .token_to_id(token)
            .map(i64::from)
            .ok_or_else(|| NarrativeModelError::incompatible("model_profile_special_tokens"))
    };
    Ok(Tokens {
        ids: encoding.get_ids().iter().map(|&id| i64::from(id)).collect(),
        offsets,
        words: encoding.get_word_ids().to_vec(),
        cls: special("[CLS]").or_else(|_| special("<s>"))?,
        sep: special("[SEP]").or_else(|_| special("</s>"))?,
    })
}

/// Inclusive token span covering byte span `start..end`: the first token ending
/// after `start` through the last token starting before `end`. `None` when no
/// token overlaps the span.
pub(super) fn token_span(
    offsets: &[(usize, usize)],
    start: usize,
    end: usize,
) -> Option<(usize, usize)> {
    let first = offsets.partition_point(|&(_, token_end)| token_end <= start);
    let after_last = offsets.partition_point(|&(token_start, _)| token_start < end);
    (first < after_last).then(|| (first, after_last - 1))
}

pub(super) fn plan_windows(
    tokens: &Tokens,
    mentions: &[(usize, usize)],
    quotes: &[(usize, usize)],
    window: usize,
) -> Result<Vec<WindowPlan>, NarrativeModelError> {
    let spans = |byte_spans: &[(usize, usize)]| -> Vec<Option<(usize, usize)>> {
        byte_spans
            .iter()
            .map(|&(start, end)| token_span(&tokens.offsets, start, end))
            .collect()
    };
    let mentions = spans(mentions);
    let quotes = spans(quotes);
    let inside = |spans: &[Option<(usize, usize)>], a: usize, b: usize| {
        let local: Vec<_> = spans
            .iter()
            .enumerate()
            .filter_map(|(index, span)| {
                span.filter(|&(first, last)| first >= a && last < b)
                    .map(|(first, last)| (index, first - a + 1, last - a + 1))
            })
            .collect();
        if local.len() <= WINDOW_SPAN_LIMIT {
            Ok(local)
        } else {
            Err(NarrativeModelError::execution(
                "narrative_window_span_limit",
            ))
        }
    };
    let total = tokens.ids.len();
    if total == 0 {
        return Ok(Vec::new());
    }
    // Windows advance by half their length so every mention past the first half
    // window is scored once with a full half window of left context.
    let window = window.max(1);
    let stride = (window / 2).max(1);
    let mut plans = Vec::with_capacity(total.div_ceil(stride));
    let mut a = 0usize;
    let mut previous_start = 0usize;
    loop {
        let b = (a + window).min(total);
        let start = tokens.offsets[a].0.max(previous_start);
        let end = tokens.offsets[b - 1].1.max(start);
        previous_start = start;
        plans.push(WindowPlan {
            token_start: a,
            token_end: b,
            start,
            end,
            mentions: inside(&mentions, a, b)?,
            quotes: inside(&quotes, a, b)?,
        });
        if b == total {
            break;
        }
        a += stride;
    }
    Ok(plans)
}

pub(super) fn window_inputs(tokens: &Tokens, plan: &WindowPlan) -> WindowInputs {
    let mut ids = Vec::with_capacity(plan.token_end - plan.token_start + 2);
    ids.push(tokens.cls);
    ids.extend_from_slice(&tokens.ids[plan.token_start..plan.token_end]);
    ids.push(tokens.sep);
    let positions = |spans: &[(usize, usize, usize)], pick: fn(&(usize, usize, usize)) -> usize| {
        if spans.is_empty() {
            vec![0]
        } else {
            spans.iter().map(|span| pick(span) as i64).collect()
        }
    };
    WindowInputs {
        ids,
        mention_starts: positions(&plan.mentions, |span| span.1),
        mention_ends: positions(&plan.mentions, |span| span.2),
        quote_starts: positions(&plan.quotes, |span| span.1),
        quote_ends: positions(&plan.quotes, |span| span.2),
    }
}

pub(super) fn decode_window(
    text: &str,
    tokens: &Tokens,
    plan: &WindowPlan,
    order: &LabelOrder<'_>,
    outputs: WindowOutputs<'_>,
) -> NarrativeWindow {
    let (a, b) = (plan.token_start, plan.token_end);
    let length = b - a + 2;
    let mut offsets = Vec::with_capacity(length);
    offsets.push((0, 0));
    offsets.extend_from_slice(&tokens.offsets[a..b]);
    offsets.push((0, 0));
    let mut words = Vec::with_capacity(length);
    words.push(None);
    words.extend_from_slice(&tokens.words[a..b]);
    words.push(None);
    let entity_labels = argmax_labels(outputs.entity, length, NER_LABEL_NAMES.len(), order.entity);
    let nominal_labels = argmax_labels(
        outputs.nominal,
        length,
        NOMINAL_LABEL_NAMES.len(),
        order.nominal,
    );
    let nominals = decode_bio(
        &nominal_labels,
        &offsets,
        &words,
        text,
        &NOMINAL_LABEL_NAMES,
    )
    .into_iter()
    .map(|(_, _, start, end)| (start, end))
    .collect();
    let m = plan.mentions.len();
    let antecedents = (0..m)
        .map(|i| {
            let mut row = Vec::with_capacity(m + 1);
            row.push(0.0);
            row.extend_from_slice(&outputs.antecedent[i * m..(i + 1) * m]);
            row
        })
        .collect();
    let stride = m.max(1) + 1;
    let speakers = (0..plan.quotes.len())
        .map(|q| outputs.speaker[q * stride..q * stride + m + 1].to_vec())
        .collect();
    let mut entities = decode_bio(&entity_labels, &offsets, &words, text, &NER_LABEL_NAMES);
    attach_person_titles(&mut entities, text);
    NarrativeWindow {
        start: plan.start,
        end: plan.end,
        entities,
        nominals,
        mentions: plan.mentions.iter().map(|span| span.0).collect(),
        quotes: plan.quotes.iter().map(|span| span.0).collect(),
        antecedents,
        speakers,
    }
}

/// Per-token argmax over `[1, length, labels]` logits, returned as canonical
/// label indices; ties go to the earlier canonical label.
fn argmax_labels(logits: &[f32], length: usize, labels: usize, order: &[usize]) -> Vec<usize> {
    (0..length)
        .map(|token| {
            let base = token * labels;
            let mut best = (0usize, f32::NEG_INFINITY);
            for (canonical, &source) in order.iter().enumerate() {
                if logits[base + source] > best.1 {
                    best = (canonical, logits[base + source]);
                }
            }
            best.0
        })
        .collect()
}

fn entity_type(label: &str) -> &str {
    label.find('-').map_or(label, |pos| &label[pos + 1..])
}

/// Keep a completed span trimmed of surrounding whitespace when it holds a
/// letter or digit.
fn flush_entity(entities: &mut Vec<EntitySpan>, text: &str, label: &str, start: usize, end: usize) {
    if let Some(span) = text.get(start..end) {
        let trimmed = span.trim();
        let leading = span.len() - span.trim_start().len();
        if trimmed.chars().any(char::is_alphanumeric) {
            entities.push((
                trimmed.into(),
                label.into(),
                start + leading,
                start + leading + trimmed.len(),
            ));
        }
    }
}

/// Group per-token BIO labels into `(text, type, start, end)` spans. A `(0, 0)`
/// offset marks a special token and closes any open span. A token repeating the
/// previous word id is a subword continuation: it takes the word's first-token
/// label (the only one the model is trained on) and only extends the span.
pub(super) fn decode_bio(
    predicted: &[usize],
    offsets: &[(usize, usize)],
    words: &[Option<u32>],
    text: &str,
    label_names: &[&str],
) -> Vec<EntitySpan> {
    let mut entities = Vec::new();
    let mut current: Option<&str> = None;
    let (mut start, mut end) = (0usize, 0usize);
    let mut previous_word = None;
    for (i, &label) in predicted.iter().enumerate().take(offsets.len()) {
        if offsets[i].0 == offsets[i].1 {
            if let Some(kind) = current.take() {
                flush_entity(&mut entities, text, kind, start, end);
            }
            previous_word = None;
            continue;
        }
        let word = words.get(i).copied().flatten();
        let continuation = word.is_some() && word == previous_word;
        previous_word = word;
        if continuation {
            if current.is_some() {
                end = offsets[i].1;
            }
            continue;
        }
        let name = label_names.get(label).copied().unwrap_or("O");
        let kind = entity_type(name);
        if name.starts_with("I-") && current == Some(kind) {
            end = offsets[i].1;
            continue;
        }
        if let Some(open) = current.take() {
            flush_entity(&mut entities, text, open, start, end);
        }
        if name.starts_with("B-") || name.starts_with("I-") {
            current = Some(kind);
            start = offsets[i].0;
            end = offsets[i].1;
        }
    }
    if let Some(kind) = current {
        flush_entity(&mut entities, text, kind, start, end);
    }
    entities
}

/// Titles the entity head leaves outside a person span ("Mr." before "Darcy").
/// This list matches the one the model's evaluation and training decode used.
const TITLES: &[&str] = &[
    "mr",
    "mrs",
    "miss",
    "ms",
    "mme",
    "mlle",
    "dr",
    "sir",
    "lady",
    "lord",
    "madam",
    "madame",
    "monsieur",
    "colonel",
    "captain",
    "major",
    "general",
    "sergeant",
    "professor",
    "aunt",
    "uncle",
    "king",
    "queen",
    "prince",
    "princess",
    "judge",
    "reverend",
    "rev",
    "st",
    "saint",
];

fn is_title(word: &str) -> bool {
    TITLES.contains(&word.trim_end_matches('.').to_lowercase().as_str())
}

/// Start of a capitalized title directly before `start`, separated by at most
/// one period and one space, and not reaching back before `floor`.
fn title_before(text: &str, start: usize, floor: usize) -> Option<usize> {
    let head = text.get(floor..start)?;
    let gap = head.trim_end_matches(['.', ' ']);
    let separator = &head[gap.len()..];
    if separator.chars().filter(|&ch| ch == '.').count() > 1
        || separator.chars().filter(|&ch| ch == ' ').count() > 1
        || separator.is_empty()
    {
        return None;
    }
    let word_start = gap
        .rfind(|ch: char| !ch.is_alphabetic())
        .map_or(0, |index| {
            index + gap[index..].chars().next().map_or(1, char::len_utf8)
        });
    let word = &gap[word_start..];
    (word.chars().next()?.is_uppercase() && is_title(word)).then_some(floor + word_start)
}

fn attach_person_titles(entities: &mut [EntitySpan], text: &str) {
    let mut floor = 0;
    for entity in entities.iter_mut() {
        if entity.1 == "PER" {
            let skipped = text[entity.2..entity.3]
                .find(char::is_alphanumeric)
                .unwrap_or(0);
            let start = entity.2 + skipped;
            let start = title_before(text, start, floor).unwrap_or(if skipped > 0 {
                start
            } else {
                entity.2
            });
            if start != entity.2 {
                entity.2 = start;
                entity.0 = text[start..entity.3].trim().into();
            }
        }
        floor = entity.3;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: usize = super::super::manifest::DEFAULT_WINDOW_TOKENS;
    const IDENTITY_ENTITY: [usize; 9] = [0, 1, 2, 3, 4, 5, 6, 7, 8];
    const IDENTITY_NOMINAL: [usize; 3] = [0, 1, 2];
    const ORDER: LabelOrder<'static> = LabelOrder {
        entity: &IDENTITY_ENTITY,
        nominal: &IDENTITY_NOMINAL,
    };

    /// One token per whitespace-separated word, in order.
    fn tokens(text: &str) -> Tokens {
        let mut offsets = Vec::new();
        let mut start = None;
        for (index, ch) in text.char_indices().chain([(text.len(), ' ')]) {
            match (ch.is_whitespace(), start) {
                (false, None) => start = Some(index),
                (true, Some(s)) => {
                    offsets.push((s, index));
                    start = None;
                }
                _ => {}
            }
        }
        Tokens {
            ids: (0..offsets.len() as i64).collect(),
            words: (0..offsets.len() as u32).map(Some).collect(),
            offsets,
            cls: 101,
            sep: 102,
        }
    }

    fn one_hot(labels: &[usize], width: usize) -> Vec<f32> {
        labels
            .iter()
            .flat_map(|&label| (0..width).map(move |j| if j == label { 1.0 } else { 0.0 }))
            .collect()
    }

    #[test]
    fn token_spans_cover_partial_and_multi_token_byte_ranges() {
        let offsets = tokens("Alice met her mother").offsets;
        assert_eq!(token_span(&offsets, 0, 5), Some((0, 0)));
        assert_eq!(token_span(&offsets, 10, 20), Some((2, 3)));
        assert_eq!(token_span(&offsets, 1, 3), Some((0, 0)));
        assert_eq!(token_span(&offsets, 5, 6), None);
        assert_eq!(token_span(&offsets, 0, 20), Some((0, 3)));
    }

    #[test]
    fn windows_cut_at_the_training_length_and_keep_only_enclosed_spans() {
        let text: String = (0..WINDOW + 3)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let tokens = tokens(&text);
        let word = |i: usize| tokens.offsets[i];
        let straddling = (word(WINDOW - 1).0, word(WINDOW).1);
        let mentions = [word(0), word(5), straddling, word(WINDOW + 1)];
        let quotes = [(word(1).0, word(3).1)];
        let plans = plan_windows(&tokens, &mentions, &quotes, WINDOW).unwrap();
        assert_eq!(plans.len(), 2);
        assert_eq!((plans[0].token_start, plans[0].token_end), (0, WINDOW));
        assert_eq!(plans[0].mentions, vec![(0, 1, 1), (1, 6, 6)]);
        assert_eq!(plans[0].quotes, vec![(0, 2, 4)]);
        // The second window starts half a window later, so the mention that
        // straddled the first boundary is now whole inside it.
        let half = WINDOW / 2;
        assert_eq!(
            (plans[1].token_start, plans[1].token_end),
            (half, WINDOW + 3)
        );
        assert_eq!(
            plans[1].mentions,
            vec![
                (2, WINDOW - half, WINDOW - half + 1),
                (3, WINDOW - half + 2, WINDOW - half + 2)
            ]
        );
        assert!(plans[1].quotes.is_empty());
        let inputs = window_inputs(&tokens, &plans[1]);
        assert_eq!(inputs.ids.len(), WINDOW + 3 - half + 2);
        assert_eq!(inputs.ids[0], 101);
        assert_eq!(inputs.ids[1], half as i64);
        assert_eq!(inputs.quote_starts, vec![0]);
        assert_eq!(inputs.quote_ends, vec![0]);
    }

    #[test]
    fn a_window_holds_at_most_the_span_limit() {
        let text: String = (0..WINDOW_SPAN_LIMIT + 1)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let tokens = tokens(&text);
        for count in [
            WINDOW_SPAN_LIMIT - 1,
            WINDOW_SPAN_LIMIT,
            WINDOW_SPAN_LIMIT + 1,
        ] {
            let mentions = &tokens.offsets[..count];
            let planned = plan_windows(&tokens, mentions, &[], WINDOW_SPAN_LIMIT + 1);
            assert_eq!(planned.is_ok(), count <= WINDOW_SPAN_LIMIT, "{count}");
        }
    }

    #[test]
    fn decoding_maps_heads_back_to_bytes_and_prepends_the_no_antecedent_column() {
        let text = "Alice told her mother";
        let tokens = tokens(text);
        let mentions = [(0, 5), (11, 14), (11, 21)];
        let plans = plan_windows(&tokens, &mentions, &[(6, 21)], WINDOW).unwrap();
        let entity = one_hot(&[0, 3, 0, 0, 0, 0], 9);
        let nominal = one_hot(&[0, 0, 0, 1, 2, 0], 3);
        let antecedent = vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.5, 0.0, 0.0];
        let speaker = vec![0.1, 3.0, 0.2, 0.3];
        let window = decode_window(
            text,
            &tokens,
            &plans[0],
            &ORDER,
            WindowOutputs {
                entity: &entity,
                nominal: &nominal,
                antecedent: &antecedent,
                speaker: &speaker,
            },
        );
        assert_eq!((window.start, window.end), (0, text.len()));
        assert_eq!(window.entities, vec![("Alice".into(), "PER".into(), 0, 5)]);
        assert_eq!(window.nominals, vec![(11, 21)]);
        assert_eq!(window.mentions, vec![0, 1, 2]);
        assert_eq!(window.quotes, vec![0]);
        assert_eq!(window.antecedents[1], vec![0.0, 2.0, 0.0, 0.0]);
        assert_eq!(window.speakers, vec![vec![0.1, 3.0, 0.2, 0.3]]);
    }

    #[test]
    fn permuted_source_columns_decode_to_canonical_labels() {
        let text = "Alice spoke";
        let tokens = tokens(text);
        let plans = plan_windows(&tokens, &[], &[], WINDOW).unwrap();
        // The export lists I-NOM, O, B-NOM; the decode must still find B-PER via
        // the entity order and ignore the nominal head's permuted "O" column.
        let nominal_order = [1, 2, 0];
        let order = LabelOrder {
            entity: &IDENTITY_ENTITY,
            nominal: &nominal_order,
        };
        let window = decode_window(
            text,
            &tokens,
            &plans[0],
            &order,
            WindowOutputs {
                entity: &one_hot(&[0, 3, 0, 0], 9),
                nominal: &one_hot(&[1, 1, 1, 1], 3),
                antecedent: &[0.0],
                speaker: &[],
            },
        );
        assert_eq!(window.entities.len(), 1);
        assert!(window.nominals.is_empty());
    }

    #[test]
    fn overlapping_byte_level_offsets_still_give_monotone_window_ranges() {
        // Byte-level BPE splits a multi-byte character into pieces whose offsets
        // overlap: the second piece starts before the first one ends.
        let offsets = vec![(0, 2), (2, 5), (4, 5), (5, 7), (8, 10)];
        let tokens = Tokens {
            ids: (0..offsets.len() as i64).collect(),
            words: (0..offsets.len() as u32).map(Some).collect(),
            offsets,
            cls: 0,
            sep: 2,
        };
        let plans = plan_windows(&tokens, &[], &[], 2).unwrap();
        let ranges: Vec<_> = plans.iter().map(|plan| (plan.start, plan.end)).collect();
        assert_eq!(ranges, [(0, 5), (2, 5), (4, 7), (5, 10)]);
    }

    #[test]
    fn placeholder_outputs_are_dropped_when_a_window_has_no_mentions() {
        let text = "Nobody spoke";
        let tokens = tokens(text);
        let plans = plan_windows(&tokens, &[], &[(0, 12)], WINDOW).unwrap();
        let inputs = window_inputs(&tokens, &plans[0]);
        assert_eq!(inputs.mention_starts, vec![0]);
        let window = decode_window(
            text,
            &tokens,
            &plans[0],
            &ORDER,
            WindowOutputs {
                entity: &[0.0; 4 * 9],
                nominal: &[0.0; 4 * 3],
                antecedent: &[0.0],
                speaker: &[0.7, 0.1],
            },
        );
        assert!(window.antecedents.is_empty());
        assert_eq!(window.speakers, vec![vec![0.7]]);
    }

    #[test]
    fn bio_spans_join_subwords_and_titles_attach_to_people() {
        let text = "Mr. Darcy met Eliza beth";
        // Tokens: Mr. | Darcy | met | Eliza | beth (same word as Eliza)
        let offsets = vec![(0, 0), (0, 3), (4, 9), (10, 13), (14, 19), (20, 24), (0, 0)];
        let words = vec![None, Some(0), Some(1), Some(2), Some(3), Some(3), None];
        let mut spans = decode_bio(
            &[0, 0, 3, 0, 3, 0, 0],
            &offsets,
            &words,
            text,
            &NER_LABEL_NAMES,
        );
        attach_person_titles(&mut spans, text);
        assert_eq!(
            spans,
            vec![
                ("Mr. Darcy".into(), "PER".into(), 0, 9),
                ("Eliza beth".into(), "PER".into(), 14, 24),
            ]
        );
        // An I- label of another type starts a new span; punctuation-only spans drop.
        let offsets = vec![(0, 5), (6, 12), (13, 14)];
        let spans = decode_bio(
            &[7, 4, 3],
            &offsets,
            &[],
            "Paris London .",
            &NER_LABEL_NAMES,
        );
        assert_eq!(
            spans,
            vec![
                ("Paris".into(), "LOC".into(), 0, 5),
                ("London".into(), "PER".into(), 6, 12),
            ]
        );
    }
}
