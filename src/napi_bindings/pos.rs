//! Part-of-speech tags with UTF-16 ranges.

use super::failure;
use super::offsets::Utf16Offsets;
use crate::pos::{tag, PosQuality, PosTagging};
use napi_derive::napi;

#[napi(object)]
pub struct NapiPosSpan {
    /// UTF-16 code units: `text.slice(start, end)` is the token.
    pub start: u32,
    pub end: u32,
    /// A Universal Dependencies tag such as `NOUN`, `PROPN` or `SYM`.
    #[napi(ts_type = "import('./bindings/Upos.js').Upos")]
    pub upos: String,
    /// Universal Dependencies features such as `Number=Plur`, or `_` for none.
    pub feats: String,
}

#[napi(object)]
pub struct NapiPosTagging {
    #[napi(ts_type = "'tagged' | 'unsupported'")]
    pub status: String,
    /// `"approximate"` when tagged; absent when unsupported.
    #[napi(ts_type = "import('./bindings/PosQuality.js').PosQuality")]
    pub quality: Option<String>,
    /// Every token in order; empty when unsupported.
    pub spans: Vec<NapiPosSpan>,
}

/// Tags every token of `text` with a Universal Dependencies part of speech. `language` is a BCP 47
/// tag such as `"en-GB"`; only English is tagged, and every other language, including the ones the
/// extractor reads, is `{ status: "unsupported" }` rather than read with English rules.
#[napi]
pub fn tag_parts_of_speech(text: String, language: String) -> napi::Result<NapiPosTagging> {
    let PosTagging::Tagged { quality, spans } = tag(&text, &language).map_err(failure)? else {
        return Ok(NapiPosTagging {
            status: "unsupported".to_string(),
            quality: None,
            spans: Vec::new(),
        });
    };
    let offsets = Utf16Offsets::new(&text)?;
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
