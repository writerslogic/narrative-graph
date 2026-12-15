use super::document::{
    to_napi_document, to_napi_fact, to_napi_profile, NapiCharacterProfile, NapiDocumentAnalysis,
    NapiFactOccurrence,
};
use super::evidence::{to_context, NapiResolvedEvidence};
use super::offsets::Utf16Offsets;
use super::{failure, to_options, NapiOptions};
use crate::{ChapterInput, ChapterPosition, Series, SeriesAggregate};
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
        .map(|a| to_napi_series_aggregate(a, &binding.offsets))
        .collect()
}

fn to_napi_series_aggregate(
    aggregate: SeriesAggregate,
    offsets: &BTreeMap<ChapterPosition, Utf16Offsets>,
) -> NapiSeriesAggregate {
    NapiSeriesAggregate {
        subject: aggregate.subject,
        relation: aggregate.relation,
        object: aggregate.object,
        polarity: aggregate.polarity.as_str().to_string(),
        confidence: f64::from(aggregate.confidence),
        rules: aggregate.rules,
        reported: aggregate.reported,
        spans: aggregate
            .spans
            .into_iter()
            .map(|s| NapiChapterSpan {
                book: s.position.book,
                chapter: s.position.chapter,
                span: offsets[&s.position].span(s.span),
            })
            .collect(),
    }
}

/// Reads each chapter whose text or evidence changed, on at most `workers` threads, and returns
/// how the graph changed. An error leaves the series unchanged.
#[napi]
pub fn refresh_series_chapters(
    #[napi(ts_arg_type = "unknown")] binding: &mut External<SeriesBinding>,
    chapters: Vec<NapiChapterInput>,
    workers: Option<f64>,
) -> napi::Result<NapiSeriesDelta> {
    let workers = bounded_integer(workers.unwrap_or(1.0), MAX_WORKERS, "workers")? as usize;
    let mut inputs = Vec::with_capacity(chapters.len());
    let mut tables = BTreeMap::new();
    for chapter in chapters {
        let position = chapter_position(chapter.book, chapter.chapter)?;
        let context = to_context(&chapter.text, chapter.evidence)?;
        tables.insert(position, Utf16Offsets::new(&chapter.text)?);
        inputs.push((position, chapter.text, context));
    }
    let inputs: Vec<_> = inputs
        .iter()
        .map(|(position, text, context)| ChapterInput {
            position: *position,
            text,
            context,
        })
        .collect();
    let binding = &mut **binding;
    let delta = binding
        .series
        .refresh_all(&inputs, workers)
        .map_err(failure)?;
    // A removed fact was stated only by the replaced texts, so their offsets still apply to it.
    let removed = delta
        .removed
        .into_iter()
        .map(|a| to_napi_series_aggregate(a, &binding.offsets))
        .collect();
    for &position in &delta.read {
        if let (Some(table), Some(document)) =
            (tables.remove(&position), binding.series.chapter(position))
        {
            binding
                .offsets
                .insert(position, table.for_document(document));
        }
    }
    let converted = |facts: Vec<SeriesAggregate>| {
        facts
            .into_iter()
            .map(|a| to_napi_series_aggregate(a, &binding.offsets))
            .collect()
    };
    Ok(NapiSeriesDelta {
        read: delta
            .read
            .iter()
            .map(|p| NapiChapterPosition {
                book: p.book,
                chapter: p.chapter,
            })
            .collect(),
        added: converted(delta.added),
        changed: converted(delta.changed),
        removed,
    })
}

const MAX_WORKERS: u64 = 256;

#[napi(object)]
pub struct NapiChapterInput {
    pub book: f64,
    pub chapter: f64,
    pub text: String,
    pub evidence: Option<NapiResolvedEvidence>,
}

#[napi(object)]
pub struct NapiChapterPosition {
    pub book: u32,
    pub chapter: u32,
}

#[napi(object)]
pub struct NapiSeriesDelta {
    /// Chapters that were read. Chapters with unchanged input are skipped.
    pub read: Vec<NapiChapterPosition>,
    pub added: Vec<NapiSeriesAggregate>,
    /// Facts whose evidence, confidence or source positions differ, as they now stand.
    pub changed: Vec<NapiSeriesAggregate>,
    /// Facts that no chapter supports any longer, as they last stood.
    pub removed: Vec<NapiSeriesAggregate>,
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
    /// No chapter's narration states the fact.
    pub reported: bool,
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
