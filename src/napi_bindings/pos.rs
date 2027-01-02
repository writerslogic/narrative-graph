//! Part-of-speech tags with UTF-16 ranges.

use super::failure;
use super::offsets::Utf16Offsets;
use crate::pos::{self, PosQuality, PosTagging};
use napi_derive::napi;

#[napi(object)]
pub struct NapiPosSpan {
    pub start: u32,
    pub end: u32,
    #[napi(ts_type = "import('./bindings/Upos.js').Upos")]
    pub upos: String,
    pub feats: String,
}

#[napi(object)]
pub struct NapiPosTagging {
    #[napi(ts_type = "'tagged' | 'unsupported'")]
    pub status: String,
    /// `"approximate"` when tagged; absent when unsupported.
    #[napi(ts_type = "import('./bindings/PosQuality.js').PosQuality")]
    pub quality: Option<String>,
    pub spans: Vec<NapiPosSpan>,
}

/// English only. Other languages return `{ status: "unsupported", spans: [] }`.
#[napi]
pub fn tag_parts_of_speech(text: String, language: String) -> napi::Result<NapiPosTagging> {
    to_napi_tagging(&text, pos::tag(&text, &language).map_err(failure)?)
}

/// Return the same tags and ranges with empty feature strings.
#[napi]
pub fn tag_without_features(text: String, language: String) -> napi::Result<NapiPosTagging> {
    to_napi_tagging(
        &text,
        pos::tag_without_features(&text, &language).map_err(failure)?,
    )
}

fn to_napi_tagging(text: &str, result: PosTagging) -> napi::Result<NapiPosTagging> {
    let PosTagging::Tagged { quality, spans } = result else {
        return Ok(NapiPosTagging {
            status: "unsupported".to_string(),
            quality: None,
            spans: Vec::new(),
        });
    };
    let offsets = Utf16Offsets::new(text)?;
    let quality = match quality {
        PosQuality::Approximate => "approximate",
    };
    Ok(NapiPosTagging {
        status: "tagged".to_string(),
        quality: Some(quality.to_string()),
        spans: spans
            .into_iter()
            .map(|span| {
                let range = offsets.span([span.start, span.end]);
                NapiPosSpan {
                    start: range[0],
                    end: range[1],
                    upos: span.upos.as_str().to_string(),
                    feats: span.feats,
                }
            })
            .collect(),
    })
}
