use super::offsets::Utf16Offsets;
use crate::narrative_model::{NarrativeFailureKind, NarrativeModelError};
use crate::speaker_model::{SpeakerAnalysis, SpeakerModel};
use napi::bindgen_prelude::{Buffer, External};
use napi_derive::napi;

/// The error message is the model's stable failure code.
pub(super) fn model_failure(error: NarrativeModelError) -> napi::Error {
    let status = match error.kind {
        NarrativeFailureKind::Execution => napi::Status::GenericFailure,
        NarrativeFailureKind::Unavailable | NarrativeFailureKind::Incompatible => {
            napi::Status::InvalidArg
        }
    };
    napi::Error::new(status, error.code)
}

#[napi(ts_return_type = "unknown")]
pub fn load_speaker_model(directory: String) -> napi::Result<External<SpeakerModel>> {
    SpeakerModel::load(directory)
        .map(External::new)
        .map_err(model_failure)
}

#[napi(ts_return_type = "unknown")]
pub fn speaker_model_from_bytes(
    manifest: Buffer,
    model: Buffer,
    tokenizer: Buffer,
) -> napi::Result<External<SpeakerModel>> {
    SpeakerModel::from_bytes(&manifest, &model, &tokenizer)
        .map(External::new)
        .map_err(model_failure)
}

/// Returns the analysis as JSON with UTF-16 offsets into `text`.
#[napi]
pub fn analyze_speakers_napi(
    #[napi(ts_arg_type = "unknown")] model: &External<SpeakerModel>,
    text: String,
) -> napi::Result<String> {
    let mut analysis = model.analyze(&text).map_err(model_failure)?;
    let offsets = Utf16Offsets::new(&text)?;
    to_utf16(&mut analysis, &offsets);
    serde_json::to_string(&analysis).map_err(super::failure)
}

fn to_utf16(analysis: &mut SpeakerAnalysis, offsets: &Utf16Offsets) {
    let convert = |start: &mut usize, end: &mut usize| {
        let span = offsets.span([*start, *end]);
        *start = span[0] as usize;
        *end = span[1] as usize;
    };
    for quote in &mut analysis.quotes {
        convert(&mut quote.start, &mut quote.end);
    }
    for character in &mut analysis.characters {
        for (start, end) in &mut character.mentions {
            convert(start, end);
        }
    }
}
