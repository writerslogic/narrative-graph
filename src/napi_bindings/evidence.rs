//! What the caller already knows about a text, with ranges in UTF-16 code units.

use super::confidence_from_js;
use crate::heuristic::Context;
use crate::types::{ResolvedMention, ResolvedSpeaker};
use napi_derive::napi;

/// What the caller knows about one text, such as a coreference model's output.
#[napi(object)]
pub struct NapiResolvedEvidence {
    /// The canonical ID of a first-person narrator.
    pub narrator: Option<String>,
    pub mentions: Option<Vec<NapiResolvedMention>>,
    pub speakers: Option<Vec<NapiResolvedSpeaker>>,
}

#[napi(object)]
pub struct NapiResolvedMention {
    /// `[start, end)` in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<f64>,
    /// A canonical ID, or any name the text or options give to exactly one character.
    pub name: String,
    /// From 0 to 1.
    pub confidence: f64,
}

#[napi(object)]
pub struct NapiResolvedSpeaker {
    /// The quoted words, as `[start, end)` in UTF-16 code units.
    #[napi(ts_type = "[number, number]")]
    pub quote: Vec<f64>,
    /// A canonical ID, or any name the text or options give to exactly one character.
    pub speaker: String,
    /// From 0 to 1.
    pub confidence: f64,
}

pub(super) fn to_context(
    text: &str,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<Context> {
    let Some(NapiResolvedEvidence {
        narrator,
        mentions,
        speakers,
    }) = evidence
    else {
        return Ok(Context::default());
    };
    let mut context = Context::default();
    if let Some(narrator) = narrator {
        context = context.with_narrator(&narrator);
    }
    let (mentions, speakers) = (mentions.unwrap_or_default(), speakers.unwrap_or_default());
    if mentions.is_empty() && speakers.is_empty() {
        return Ok(context);
    }
    // The byte offset of each UTF-16 unit that starts a character.
    let mut bytes = Vec::with_capacity(text.len() + 1);
    for (byte, c) in text.char_indices() {
        bytes.push(Some(byte));
        if c.len_utf16() == 2 {
            bytes.push(None);
        }
    }
    bytes.push(Some(text.len()));
    let span = |units: &[f64]| {
        let byte = |unit: f64| {
            (unit >= 0.0 && unit.fract() == 0.0)
                .then(|| bytes.get(unit as usize).copied().flatten())
                .flatten()
        };
        match units {
            &[start, end] => byte(start).zip(byte(end)).map(|(start, end)| [start, end]),
            _ => None,
        }
        .ok_or_else(|| {
            napi::Error::new(
                napi::Status::InvalidArg,
                format!("Invalid evidence span {units:?}"),
            )
        })
    };
    Ok(context
        .with_resolved_mentions(
            mentions
                .into_iter()
                .map(|m| {
                    Ok(ResolvedMention {
                        span: span(&m.span)?,
                        name: m.name,
                        confidence: confidence_from_js(m.confidence, "Evidence confidence")?,
                    })
                })
                .collect::<napi::Result<_>>()?,
        )
        .with_resolved_speakers(
            speakers
                .into_iter()
                .map(|s| {
                    Ok(ResolvedSpeaker {
                        quote: span(&s.quote)?,
                        speaker: s.speaker,
                        confidence: confidence_from_js(s.confidence, "Evidence confidence")?,
                    })
                })
                .collect::<napi::Result<_>>()?,
        ))
}
