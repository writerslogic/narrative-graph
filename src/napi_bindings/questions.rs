//! Questions about uncertain speakers, with ranges in UTF-16 code units.

use super::evidence::{to_context, NapiResolvedEvidence, NapiResolvedSpeaker};
use super::offsets::Utf16Offsets;
use super::{confidence_from_js, failure, to_options, NapiOptions};
use crate::heuristic::analyze_document_in;
use crate::questions::{AskedLine, AskedPerson, SpeakerQuestion};
use napi_derive::napi;

#[napi(object)]
pub struct NapiSpeakerQuestion {
    pub prompt: String,
    #[napi(ts_type = "[number, number]")]
    pub passage: Vec<u32>,
    /// The passage's spoken lines in order, numbered from one in the prompt.
    pub lines: Vec<NapiAskedLine>,
    /// The possible speakers, lettered from A in the prompt.
    pub people: Vec<NapiAskedPerson>,
}

#[napi(object)]
pub struct NapiAskedLine {
    #[napi(ts_type = "[number, number]")]
    pub quote: Vec<u32>,
    /// The position in `people` of a speaker that is already certain.
    pub known: Option<u32>,
}

#[napi(object)]
pub struct NapiAskedPerson {
    pub id: String,
    pub name: String,
}

/// Asks about every line whose speaker is missing or less certain than `certain`, 0.85 by default.
#[napi]
pub fn speaker_questions(
    text: String,
    opts: Option<NapiOptions>,
    certain: Option<f64>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<Vec<NapiSpeakerQuestion>> {
    let options = to_options(opts)?;
    let certain = confidence_from_js(certain.unwrap_or(0.85), "certain")?;
    let context = to_context(&text, evidence)?;
    let document = analyze_document_in(&text, &options, &context).map_err(failure)?;
    let offsets = Utf16Offsets::new(&text)?;
    Ok(document
        .speaker_questions(&text, certain)
        .into_iter()
        .map(|question| NapiSpeakerQuestion {
            prompt: question.prompt(&text),
            passage: offsets.span(question.passage),
            lines: question
                .lines
                .into_iter()
                .map(|line| NapiAskedLine {
                    quote: offsets.span(line.quote),
                    known: line.known.map(|known| known as u32),
                })
                .collect(),
            people: question
                .people
                .into_iter()
                .map(|AskedPerson { id, name }| NapiAskedPerson { id, name })
                .collect(),
        })
        .collect())
}

/// `reply` is JSON such as `{"1":"A","2":"C"}`; `confidence` is how often this answerer is right, from 0 to 1.
#[napi]
pub fn speaker_answers(
    question: NapiSpeakerQuestion,
    reply: String,
    confidence: f64,
) -> napi::Result<Vec<NapiResolvedSpeaker>> {
    let confidence = confidence_from_js(confidence, "confidence")?;
    let range = |units: &[u32]| match units {
        &[start, end] => Ok([start as usize, end as usize]),
        _ => Err(napi::Error::new(
            napi::Status::InvalidArg,
            format!("Invalid question span {units:?}"),
        )),
    };
    let question = SpeakerQuestion {
        passage: range(&question.passage)?,
        lines: question
            .lines
            .iter()
            .map(|line| {
                Ok(AskedLine {
                    quote: range(&line.quote)?,
                    known: line.known.map(|known| known as usize),
                })
            })
            .collect::<napi::Result<_>>()?,
        people: question
            .people
            .into_iter()
            .map(|NapiAskedPerson { id, name }| AskedPerson { id, name })
            .collect(),
    };
    Ok(question
        .answers(&reply, confidence)
        .into_iter()
        .map(|answer| NapiResolvedSpeaker {
            quote: answer.quote.iter().map(|&unit| unit as f64).collect(),
            speaker: answer.speaker,
            confidence: f64::from(answer.confidence),
        })
        .collect())
}
