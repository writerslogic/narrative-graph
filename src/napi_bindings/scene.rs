use super::analysis::{to_napi_candidate, NapiTripleCandidate};
use super::document::{to_napi_document, NapiDocumentAnalysis};
use super::evidence::{to_context, NapiResolvedEvidence};
use super::offsets::Utf16Offsets;
use super::{failure, to_options, NapiOptions};
use crate::{analyze_long_document_in, GapKind, Options, ReadLimits};
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Task};
use napi_derive::napi;

#[napi(object)]
pub struct NapiSupportedAddress {
    pub speaker: String,
    pub addressee: String,
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<u32>,
}

#[napi(object)]
pub struct NapiRangeGap {
    #[napi(ts_type = "[number, number]")]
    pub span: Vec<u32>,
    #[napi(ts_type = "'section_budget' | 'boundary_context' | 'split_token'")]
    pub reason: String,
}

#[napi(object)]
pub struct NapiTurnObservation {
    /// Index of the line with its pieces, reporting tag, uncertainty and possible speakers.
    pub line: u32,
    /// Index in document.story.voices for a uniquely identified source frame.
    pub voice: Option<u32>,
    pub disputed_voice: bool,
    pub speaker: Option<String>,
    pub addressees: Vec<String>,
}

#[napi(object)]
pub struct NapiSceneRead {
    pub schema: u32,
    pub document: NapiDocumentAnalysis,
    #[napi(ts_type = "Array<[number, number]>")]
    pub sections: Vec<Vec<u32>>,
    #[napi(ts_type = "Array<[number, number]>")]
    pub changed: Vec<Vec<u32>>,
    pub gaps: Vec<NapiRangeGap>,
    pub turns: Vec<NapiTurnObservation>,
    /// Compact aggregates and knowledge are document.analysis.aggregates and document.knowledge.
    pub endings: Vec<NapiTripleCandidate>,
    pub addresses: Vec<NapiSupportedAddress>,
    #[napi(ts_type = "Array<[number, number]>")]
    pub cross_voice_spans: Vec<Vec<u32>>,
}

pub struct SceneTask {
    text: String,
    options: Options,
    evidence: Option<NapiResolvedEvidence>,
}

/// Analyze one bounded scene locally, returning UTF-16 coordinates and explicit gaps.
#[napi(ts_return_type = "Promise<NapiSceneRead>")]
pub fn analyze_scene_napi(
    text: String,
    opts: Option<NapiOptions>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<AsyncTask<SceneTask>> {
    let limits = ReadLimits::default();
    if text.len() > limits.section_bytes * limits.max_sections {
        return Err(napi::Error::new(
            napi::Status::InvalidArg,
            "Scene exceeds the byte budget",
        ));
    }
    Ok(AsyncTask::new(SceneTask {
        text,
        options: to_options(opts)?,
        evidence,
    }))
}

impl Task for SceneTask {
    type Output = NapiSceneRead;
    type JsValue = NapiSceneRead;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        let context = to_context(&self.text, self.evidence.take())?;
        let read = analyze_long_document_in(
            &self.text,
            &self.options,
            &context,
            &[],
            ReadLimits::default(),
        )
        .map_err(failure)?;
        let offsets = Utf16Offsets::new(&self.text)?;
        let spans = |values: Vec<[usize; 2]>| {
            values
                .into_iter()
                .map(|s| offsets.span(s))
                .collect::<Vec<_>>()
        };
        let gaps = read
            .gaps
            .into_iter()
            .map(|gap| NapiRangeGap {
                span: offsets.span(gap.span),
                reason: match gap.reason {
                    GapKind::SectionBudget => "section_budget",
                    GapKind::BoundaryContext => "boundary_context",
                    GapKind::SplitToken => "split_token",
                }
                .to_owned(),
            })
            .collect();
        let turns = read
            .document
            .supported_turns()
            .enumerate()
            .map(|(index, turn)| {
                let line = u32::try_from(index).map_err(|_| {
                    napi::Error::from_reason("Turn index exceeds JavaScript limits")
                })?;
                Ok(NapiTurnObservation {
                    line,
                    voice: turn
                        .voice_index
                        .map(u32::try_from)
                        .transpose()
                        .map_err(|_| {
                            napi::Error::from_reason("Voice index exceeds JavaScript limits")
                        })?,
                    disputed_voice: turn.disputed_voice,
                    speaker: turn.speaker.map(String::from),
                    addressees: turn.addressees.to_vec(),
                })
            })
            .collect::<napi::Result<_>>()?;
        let endings = read
            .document
            .timeline
            .iter()
            .filter(|entry| entry.is_state_ending())
            .map(|entry| to_napi_candidate(entry.candidate.clone(), &offsets))
            .collect();
        Ok(NapiSceneRead {
            schema: 1,
            sections: spans(read.sections),
            changed: spans(read.changed),
            gaps,
            turns,
            endings,
            addresses: read
                .document
                .supported_addresses()
                .into_iter()
                .map(|pair| NapiSupportedAddress {
                    speaker: pair.speaker,
                    addressee: pair.addressee,
                    span: offsets.span(pair.span),
                })
                .collect(),
            cross_voice_spans: read
                .document
                .cross_voice_spans()
                .into_iter()
                .map(|s| offsets.span(s))
                .collect(),
            document: to_napi_document(read.document, &offsets),
        })
    }

    fn resolve(&mut self, _: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output)
    }
}
