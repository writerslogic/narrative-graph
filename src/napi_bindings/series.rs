use super::document::{
    to_napi_document, to_napi_fact, to_napi_profile, NapiCharacterProfile, NapiDocumentAnalysis,
    NapiFactOccurrence,
};
use super::offsets::Utf16Offsets;
use super::{failure, to_options, NapiOptions};
use crate::{ChapterPosition, Series};
use napi::bindgen_prelude::External;
use napi_derive::napi;
use std::collections::BTreeMap;

pub struct SeriesBinding {
    series: Series,
    offsets: BTreeMap<ChapterPosition, Utf16Offsets>,
}

#[napi(ts_return_type = "unknown")]
pub fn create_series(opts: Option<NapiOptions>) -> napi::Result<External<SeriesBinding>> {
    Ok(External::new(SeriesBinding {
        series: Series::new(to_options(opts)?),
        offsets: BTreeMap::new(),
    }))
}

#[napi]
pub fn update_series_chapter(
    #[napi(ts_arg_type = "unknown")] binding: &mut External<SeriesBinding>,
    book: f64,
    chapter: f64,
    revision: f64,
    text: String,
) -> napi::Result<bool> {
    let position = chapter_position(book, chapter)?;
    let revision = bounded_integer(revision, (1u64 << 53) - 1, "revision")?;
    if binding.series.chapter_revision(position) == Some(revision) {
        return Ok(false);
    }
    let offsets = Utf16Offsets::new(&text)?;
    let updated = binding
        .series
        .update_chapter(position, revision, &text)
        .map_err(failure)?;
    if updated {
        let document = binding
            .series
            .chapter(position)
            .expect("updated chapter is indexed");
        let offsets = offsets.for_document(document);
        binding.offsets.insert(position, offsets);
    }
    Ok(updated)
}

#[napi]
pub fn remove_series_chapter(
    #[napi(ts_arg_type = "unknown")] binding: &mut External<SeriesBinding>,
    book: f64,
    chapter: f64,
) -> napi::Result<bool> {
    let position = chapter_position(book, chapter)?;
    binding.offsets.remove(&position);
    Ok(binding.series.remove_chapter(position))
}

#[napi]
pub fn series_chapter(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
    book: f64,
    chapter: f64,
) -> napi::Result<Option<NapiDocumentAnalysis>> {
    let position = chapter_position(book, chapter)?;
    Ok(binding
        .series
        .chapter(position)
        .map(|document| to_napi_document(document.clone(), &binding.offsets[&position])))
}

#[napi]
pub fn series_aggregates(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
) -> Vec<NapiSeriesAggregate> {
    binding
        .series
        .aggregates()
        .into_iter()
        .map(|a| NapiSeriesAggregate {
            subject: a.subject,
            relation: a.relation,
            object: a.object,
            polarity: a.polarity.as_str().to_string(),
            confidence: f64::from(a.confidence),
            rules: a.rules,
            spans: a
                .spans
                .into_iter()
                .map(|s| NapiChapterSpan {
                    book: s.position.book,
                    chapter: s.position.chapter,
                    span: binding.offsets[&s.position].span(s.span),
                })
                .collect(),
        })
        .collect()
}

#[napi]
pub fn series_relationship_history(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
    person: String,
    other: String,
) -> Vec<NapiChapterFactOccurrence> {
    binding
        .series
        .relationship_history(&person, &other)
        .map(|(position, fact)| NapiChapterFactOccurrence {
            book: position.book,
            chapter: position.chapter,
            fact: to_napi_fact(fact.clone(), &binding.offsets[&position]),
        })
        .collect()
}

#[napi]
pub fn series_characters(
    #[napi(ts_arg_type = "unknown")] binding: &External<SeriesBinding>,
) -> Vec<NapiCharacterProfile> {
    binding
        .series
        .characters()
        .into_iter()
        .map(to_napi_profile)
        .collect()
}

fn chapter_position(book: f64, chapter: f64) -> napi::Result<ChapterPosition> {
    Ok(ChapterPosition {
        book: bounded_integer(book, u32::MAX.into(), "book")? as u32,
        chapter: bounded_integer(chapter, u32::MAX.into(), "chapter")? as u32,
    })
}

fn bounded_integer(value: f64, max: u64, name: &str) -> napi::Result<u64> {
    if (0.0..=max as f64).contains(&value) && value.fract() == 0.0 {
        Ok(value as u64)
    } else {
        Err(napi::Error::new(
            napi::Status::InvalidArg,
            format!("{name} must be an integer from 0 through {max}"),
        ))
    }
}

#[napi(object)]
pub struct NapiSeriesAggregate {
    pub subject: String,
    pub relation: String,
    pub object: String,
    pub polarity: String,
    pub confidence: f64,
    pub spans: Vec<NapiChapterSpan>,
    pub rules: Vec<String>,
}

#[napi(object)]
pub struct NapiChapterSpan {
    pub book: u32,
    pub chapter: u32,
    /// `[start, end)` in the chapter's UTF-16 code units.
    pub span: Vec<u32>,
}

#[napi(object)]
pub struct NapiChapterFactOccurrence {
    pub book: u32,
    pub chapter: u32,
    pub fact: NapiFactOccurrence,
}
