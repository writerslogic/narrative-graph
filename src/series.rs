use crate::heuristic::{analyze_document_in, Context};
use crate::types::{
    CharacterProfile, DocumentAnalysis, FactOccurrence, FamilyLink, Gender, Options, Polarity,
};
use crate::Result;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// The order of a chapter in a series. Keep this key when editing the chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ChapterPosition {
    pub book: u32,
    pub chapter: u32,
}

/// Evidence positions are relative to each chapter's own input text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ChapterSpan {
    pub position: ChapterPosition,
    pub span: [usize; 2],
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct SeriesAggregate {
    pub subject: String,
    pub relation: String,
    pub object: String,
    pub polarity: Polarity,
    pub confidence: f32,
    pub spans: Vec<ChapterSpan>,
    pub rules: Vec<String>,
    /// No chapter's narration states the fact.
    #[cfg_attr(feature = "serde", serde(default))]
    pub reported: bool,
}

/// What a refresh changed, so a caller can patch its own graph instead of rebuilding it.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct SeriesDelta {
    /// Chapters that were read. Chapters with unchanged input are skipped.
    pub read: Vec<ChapterPosition>,
    pub added: Vec<SeriesAggregate>,
    /// Facts whose evidence, confidence or source positions differ, as they now stand.
    pub changed: Vec<SeriesAggregate>,
    /// Facts that no chapter supports any longer, as they last stood.
    pub removed: Vec<SeriesAggregate>,
}

/// One chapter's input to [`Series::refresh_all`].
#[derive(Debug, Clone, Copy)]
pub struct ChapterInput<'a> {
    pub position: ChapterPosition,
    pub text: &'a str,
    pub context: &'a Context,
}

impl ChapterInput<'_> {
    fn revision(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.text.hash(&mut hasher);
        self.context.fingerprint(&mut hasher);
        hasher.finish()
    }
}

type Fact = (String, String, String, Polarity);

fn facts(chapter: &DocumentAnalysis) -> impl Iterator<Item = Fact> + '_ {
    chapter.analysis.aggregates.iter().map(|fact| {
        (
            fact.subject.clone(),
            fact.relation.clone(),
            fact.object.clone(),
            fact.polarity,
        )
    })
}

/// An incremental graph over independently extracted chapters. Set stable
/// canonical IDs in [`Options::aliases`] for characters known by multiple names.
#[derive(Debug, Default)]
pub struct Series {
    options: Options,
    chapters: BTreeMap<ChapterPosition, (u64, DocumentAnalysis)>,
    facts: BTreeMap<Fact, BTreeMap<ChapterPosition, usize>>,
}

impl Series {
    pub fn new(options: Options) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    /// Insert or replace a chapter. Pass the same revision for identical
    /// inputs to reuse the cached analysis. Returns whether extraction ran.
    pub fn update_chapter(
        &mut self,
        position: ChapterPosition,
        revision: u64,
        text: &str,
    ) -> Result<bool> {
        self.update_chapter_in(position, revision, text, &Context::default())
    }

    /// The revision identifies the chapter text and its supplied context.
    pub fn update_chapter_in(
        &mut self,
        position: ChapterPosition,
        revision: u64,
        text: &str,
        context: &Context,
    ) -> Result<bool> {
        if self.chapter_revision(position) == Some(revision) {
            return Ok(false);
        }
        let next = analyze_document_in(text, &self.options, context)?;
        self.insert(position, revision, next);
        Ok(true)
    }

    /// Read a chapter if its text or context changed, and report how the graph changed.
    ///
    /// A chapter can be any unit that reads on its own, such as a scene. Pronouns and speakers
    /// depend on the surrounding text, so a paragraph is too small a unit.
    pub fn refresh_chapter(
        &mut self,
        position: ChapterPosition,
        text: &str,
        context: &Context,
    ) -> Result<SeriesDelta> {
        let input = ChapterInput {
            position,
            text,
            context,
        };
        self.refresh_all(&[input], 1)
    }

    /// Read every chapter whose text or context changed, on at most `workers` threads.
    ///
    /// The last input wins when a position repeats. Chapters that are not listed stay as they are.
    ///
    /// # Errors
    ///
    /// Returns the error of the earliest chapter that fails and leaves the series unchanged.
    pub fn refresh_all(
        &mut self,
        chapters: &[ChapterInput<'_>],
        workers: usize,
    ) -> Result<SeriesDelta> {
        let latest: BTreeMap<_, _> = chapters.iter().map(|c| (c.position, c)).collect();
        let pending: Vec<_> = latest
            .into_values()
            .map(|chapter| (chapter, chapter.revision()))
            .filter(|(chapter, revision)| {
                self.chapter_revision(chapter.position) != Some(*revision)
            })
            .collect();
        let analyses = read_all(&pending, &self.options, workers)?;

        let mut touched: BTreeSet<Fact> = analyses.iter().flat_map(facts).collect();
        for (chapter, _) in &pending {
            touched.extend(self.chapter(chapter.position).into_iter().flat_map(facts));
        }
        let before: Vec<_> = touched.iter().map(|fact| self.aggregate(fact)).collect();
        let mut delta = SeriesDelta::default();
        for ((chapter, revision), analysis) in pending.into_iter().zip(analyses) {
            delta.read.push(chapter.position);
            self.insert(chapter.position, revision, analysis);
        }
        for (fact, before) in touched.iter().zip(before) {
            match (before, self.aggregate(fact)) {
                (None, Some(now)) => delta.added.push(now),
                (Some(before), None) => delta.removed.push(before),
                (Some(before), Some(now)) if before != now => delta.changed.push(now),
                _ => {}
            }
        }
        Ok(delta)
    }

    fn insert(&mut self, position: ChapterPosition, revision: u64, next: DocumentAnalysis) {
        self.remove_chapter(position);
        for (index, key) in facts(&next).enumerate() {
            self.facts.entry(key).or_default().insert(position, index);
        }
        self.chapters.insert(position, (revision, next));
    }

    pub fn remove_chapter(&mut self, position: ChapterPosition) -> bool {
        let Some((_, chapter)) = self.chapters.remove(&position) else {
            return false;
        };
        for key in facts(&chapter) {
            let references = self
                .facts
                .get_mut(&key)
                .expect("chapter fact missing from series index");
            references.remove(&position);
            if references.is_empty() {
                self.facts.remove(&key);
            }
        }
        true
    }

    pub fn chapter(&self, position: ChapterPosition) -> Option<&DocumentAnalysis> {
        self.chapters.get(&position).map(|(_, analysis)| analysis)
    }

    pub fn chapter_revision(&self, position: ChapterPosition) -> Option<u64> {
        self.chapters.get(&position).map(|(revision, _)| *revision)
    }

    pub fn chapters(&self) -> impl Iterator<Item = (ChapterPosition, &DocumentAnalysis)> {
        self.chapters
            .iter()
            .map(|(&position, (_, analysis))| (position, analysis))
    }

    pub fn relationship_history<'a>(
        &'a self,
        person: &'a str,
        other: &'a str,
    ) -> impl Iterator<Item = (ChapterPosition, &'a FactOccurrence)> {
        self.chapters().flat_map(move |(position, chapter)| {
            chapter
                .relationship_history(person, other)
                .map(move |fact| (position, fact))
        })
    }

    /// Facts across all books, ordered by the position of their first evidence.
    pub fn aggregates(&self) -> Vec<SeriesAggregate> {
        let mut result: Vec<_> = self
            .facts
            .keys()
            .filter_map(|fact| self.aggregate(fact))
            .collect();
        result.sort_by_key(|a| a.spans[0]);
        result
    }

    fn aggregate(&self, fact: &Fact) -> Option<SeriesAggregate> {
        let chapters = self.facts.get(fact)?;
        let (subject, relation, object, polarity) = fact;
        let mut aggregate = SeriesAggregate {
            subject: subject.clone(),
            relation: relation.clone(),
            object: object.clone(),
            polarity: *polarity,
            confidence: 0.0,
            spans: Vec::new(),
            rules: Vec::new(),
            reported: true,
        };
        for (&position, &index) in chapters {
            let evidence = &self.chapters[&position].1.analysis.aggregates[index];
            aggregate.confidence = aggregate.confidence.max(evidence.confidence);
            aggregate.reported &= evidence.reported;
            aggregate.spans.extend(
                evidence
                    .spans
                    .iter()
                    .map(|&span| ChapterSpan { position, span }),
            );
            for rule in &evidence.rules {
                if !aggregate.rules.contains(rule) {
                    aggregate.rules.push(rule.clone());
                }
            }
        }
        Some(aggregate)
    }

    pub fn characters(&self) -> Vec<CharacterProfile> {
        #[derive(Default)]
        struct Evidence<'a> {
            aliases: BTreeSet<&'a str>,
            genders: BTreeSet<Gender>,
            family: BTreeSet<(&'a str, &'a str)>,
        }
        let mut seen: BTreeMap<&str, Evidence<'_>> = BTreeMap::new();
        for (_, chapter) in self.chapters() {
            for character in &chapter.characters {
                let evidence = seen.entry(&character.id).or_default();
                evidence
                    .aliases
                    .extend(character.aliases.iter().map(String::as_str));
                evidence.genders.extend(character.gender);
                evidence.family.extend(
                    character
                        .family
                        .iter()
                        .map(|link| (link.role.as_str(), link.relative.as_str())),
                );
            }
        }
        seen.into_iter()
            .map(|(id, evidence)| CharacterProfile {
                id: id.to_string(),
                aliases: evidence.aliases.into_iter().map(str::to_string).collect(),
                gender: (evidence.genders.len() == 1).then(|| *evidence.genders.first().unwrap()),
                family: evidence
                    .family
                    .into_iter()
                    .map(|(role, relative)| FamilyLink {
                        role: role.to_string(),
                        relative: relative.to_string(),
                    })
                    .collect(),
            })
            .collect()
    }
}

/// Read chapters in order of position, sharing them among the workers as each becomes free.
fn read_all(
    pending: &[(&ChapterInput<'_>, u64)],
    options: &Options,
    workers: usize,
) -> Result<Vec<DocumentAnalysis>> {
    let read =
        |chapter: &ChapterInput<'_>| analyze_document_in(chapter.text, options, chapter.context);
    let workers = workers.min(pending.len());
    if workers <= 1 {
        return pending.iter().map(|(chapter, _)| read(chapter)).collect();
    }
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let work = || {
        let mut done = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some((chapter, _)) = pending.get(index) else {
                break;
            };
            let analysis = read(chapter);
            if analysis.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            done.push((index, analysis));
        }
        done
    };
    let mut done: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        threads
            .into_iter()
            .flat_map(|thread| match thread.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    });
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, analysis)| analysis).collect()
}
