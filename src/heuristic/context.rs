use super::dialogue::quotes::QuoteMap;
use super::entities::coreference::Sentence;
use super::entities::register::Register;
use super::entities::{self, identities, EntityCandidate};
use super::pack::{lists, LanguagePack};
use super::segment;
use crate::types::{CharacterProfile, DialogueLine, Options, ResolvedMention, ResolvedSpeaker};
use crate::{NarrativeGraphError, Result};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// What the caller knows before extraction: document-wide evidence about names, shared across
/// calls, and evidence about the one text being read.
///
/// ```
/// use narrative_graph::heuristic::{extract_aggregates_in, Context};
/// use narrative_graph::Options;
///
/// let mut context = Context::default().with_narrator("wren");
/// context.learn("Mrs. Chen waved. Then she fed the cat.");
/// let found = extract_aggregates_in("I met my mother, Nora.", &Options::default(), &context)
///     .unwrap();
/// assert!(found.iter().any(|a| a.relation == "mother_of"));
/// ```
#[derive(Debug, Default, Clone)]
pub struct Context {
    register: Register,
    narrator: Option<String>,
    mentions: Vec<ResolvedMention>,
    speakers: Vec<ResolvedSpeaker>,
    cancelled: Option<Arc<AtomicBool>>,
    threads: Option<usize>,
}

/// Shorter texts are read on one thread: starting more costs about as much as they save.
const THREADED_BYTES: usize = 64 * 1024;

impl Context {
    /// Resolve first-person narration to the supplied normalized name (lowercase, with underscores).
    pub fn with_narrator(mut self, canonical: &str) -> Self {
        self.narrator = Some(canonical.to_string());
        self
    }

    /// Offer identities resolved elsewhere, such as by a coreference model, for an English text.
    ///
    /// They fill gaps only. Words the reader already resolved, names that do not identify one
    /// known character, and evidence below [`Options::min_confidence`] are left alone. Relations
    /// that rest on this evidence report it in
    /// [`MentionEvidence::supplied`](crate::MentionEvidence::supplied).
    ///
    /// Spans address the text passed to the extraction call, so use a separate context per text.
    pub fn with_resolved_mentions(mut self, mentions: Vec<ResolvedMention>) -> Self {
        self.mentions = mentions;
        self
    }

    /// Offer speakers for quotations without a speech tag, under the same rules as
    /// [`Self::with_resolved_mentions`]. Each is weighed against the reader's own
    /// [`DialogueLine::confidence`]: one that agrees makes the line surer, and one that disagrees
    /// replaces a less likely guess.
    pub fn with_resolved_speakers(mut self, speakers: Vec<ResolvedSpeaker>) -> Self {
        self.speakers = speakers;
        self
    }

    /// Stop extraction with [`NarrativeGraphError::Cancelled`] soon after `flag` becomes true.
    pub fn with_cancellation(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancelled = Some(flag);
        self
    }

    /// Read one text on at most `threads` threads, where zero counts as one. The result is the same
    /// for any number.
    ///
    /// Without this, a text of 64 KiB or more uses the available cores, up to six. Shorter texts
    /// always use one thread. Set it to one when the caller already reads several texts at once.
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = Some(threads.max(1));
        self
    }

    /// Learn from every paragraph before extracting so all calls share the document's name evidence.
    pub fn learn(&mut self, text: &str) {
        observe_text(&mut self.register, text, &super::pack::ENGLISH);
    }

    pub(super) fn register(&self) -> &Register {
        &self.register
    }

    pub(super) fn narrator(&self) -> Option<&str> {
        self.narrator.as_deref()
    }

    pub(super) fn threads(&self, text: &str) -> usize {
        if text.len() < THREADED_BYTES {
            1
        } else {
            self.threads.unwrap_or_else(crate::parallel::available)
        }
    }

    pub(super) fn proceed(&self) -> Result<()> {
        match &self.cancelled {
            Some(flag) if flag.load(Ordering::Relaxed) => Err(NarrativeGraphError::Cancelled),
            _ => Ok(()),
        }
    }

    pub(super) fn validate(&self, text: &str) -> Result<()> {
        let spans = self.mentions.iter().map(|m| (m.span, m.confidence));
        let quotes = self.speakers.iter().map(|s| (s.quote, s.confidence));
        for (span, confidence) in spans.chain(quotes) {
            if span[0] >= span[1] || text.get(span[0]..span[1]).is_none() {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(span));
            }
            if !(0.0..=1.0).contains(&confidence) {
                return Err(NarrativeGraphError::InvalidEvidenceConfidence(confidence));
            }
        }
        Ok(())
    }

    /// Match the supplied names to the people the reader found.
    pub(super) fn supplied<'m>(
        &self,
        opts: &Options,
        characters: impl FnOnce() -> Vec<CharacterProfile>,
        mentions: impl Iterator<Item = &'m EntityCandidate>,
    ) -> Supplied<'_> {
        if self.mentions.is_empty() && self.speakers.is_empty() {
            return Supplied::default();
        }
        let floor = opts.min_confidence.unwrap_or(0.0);
        let known = Known::new(&characters(), mentions, opts);
        let mut mentions: Vec<_> = self
            .mentions
            .iter()
            .filter(|m| m.confidence >= floor)
            .filter_map(|m| Some((m, known.id(&m.name)?)))
            .collect();
        // On overlap the surer mention is tried first.
        mentions.sort_by(|(a, _), (b, _)| b.confidence.total_cmp(&a.confidence));
        mentions.sort_by_key(|(m, _)| m.span[0]);
        let mut speakers: Vec<_> = self
            .speakers
            .iter()
            .filter(|s| s.confidence >= floor)
            .filter_map(|s| Some((s, known.id(&s.speaker)?)))
            .collect();
        speakers.sort_by(|(a, _), (b, _)| b.confidence.total_cmp(&a.confidence));
        Supplied { mentions, speakers }
    }

    /// Identify everything in this context that can change what a text yields.
    pub(crate) fn fingerprint(&self, hasher: &mut impl Hasher) {
        self.register.hash(hasher);
        self.narrator.hash(hasher);
        for m in &self.mentions {
            (m.span, &m.name, m.confidence.to_bits()).hash(hasher);
        }
        self.mentions.len().hash(hasher);
        for s in &self.speakers {
            (s.quote, &s.speaker, s.confidence.to_bits()).hash(hasher);
        }
    }
}

/// The names by which each character can be supplied. A name two characters share selects neither.
struct Known {
    ids: BTreeSet<String>,
    forms: BTreeMap<String, Option<String>>,
}

impl Known {
    fn new<'m>(
        characters: &[CharacterProfile],
        mentions: impl Iterator<Item = &'m EntityCandidate>,
        opts: &Options,
    ) -> Self {
        let mut known = Self {
            ids: BTreeSet::new(),
            forms: BTreeMap::new(),
        };
        for profile in characters {
            known.add(&profile.id, &profile.id);
            for alias in &profile.aliases {
                known.add(alias, &profile.id);
            }
        }
        for mention in mentions.filter(|m| !m.pronoun) {
            known.add(&mention.text, &mention.normalized);
            known.add(&mention.normalized, &mention.normalized);
        }
        for (alias, id) in &opts.aliases {
            known.add(alias, id);
            known.add(id, id);
        }
        for member in &opts.cast {
            known.add(&member.id, &member.id);
        }
        known
    }

    fn add(&mut self, name: &str, id: &str) {
        self.ids.insert(id.to_string());
        self.forms
            .entry(identities::form(name))
            .and_modify(|known| {
                if known.as_deref() != Some(id) {
                    *known = None;
                }
            })
            .or_insert_with(|| Some(id.to_string()));
    }

    fn id(&self, name: &str) -> Option<String> {
        if self.ids.contains(name) {
            return Some(name.to_string());
        }
        self.forms.get(&identities::form(name))?.clone()
    }
}

#[derive(Default)]
pub(super) struct Supplied<'c> {
    mentions: Vec<(&'c ResolvedMention, String)>,
    speakers: Vec<(&'c ResolvedSpeaker, String)>,
}

impl Supplied<'_> {
    /// Add supplied identities for words that no mention in `entities` covers.
    pub fn complete<'m>(
        &self,
        sentence: &Sentence<'_>,
        entities: &'m [EntityCandidate],
        pack: &LanguagePack,
    ) -> Cow<'m, [EntityCandidate]> {
        let mut completed = Cow::Borrowed(entities);
        let end = sentence.start + sentence.text.len();
        let first = self
            .mentions
            .partition_point(|(m, _)| m.span[0] < sentence.start);
        for (m, id) in self.mentions[first..]
            .iter()
            .take_while(|(m, _)| m.span[0] < end)
            .filter(|(m, _)| m.span[1] <= end)
        {
            let [start, end] = m.span.map(|at| at - sentence.start);
            if completed.iter().any(|e| start < e.end && e.start < end) {
                continue;
            }
            let text = &sentence.text[start..end];
            let at = completed.partition_point(|e| e.start < start);
            completed.to_mut().insert(
                at,
                EntityCandidate {
                    text: text.to_string(),
                    normalized: id.clone(),
                    start,
                    end,
                    pronoun: lists(pack.pronouns, text) || lists(pack.first_person_pronouns, text),
                    quoted: sentence.quotes.inside(start),
                    supplied: Some(m.confidence),
                },
            );
        }
        completed
    }

    /// Weigh the supplied speakers against what the reader inferred. Speech tags always stand, an
    /// agreeing speaker makes the line surer, and a disagreeing one replaces a less likely guess. A
    /// line is never spoken by its own listener. `joins` maps each identity to the one that keeps it.
    pub fn attribute(&self, lines: &mut [DialogueLine], joins: &BTreeMap<String, String>) {
        if self.speakers.is_empty() {
            return;
        }
        let person = |id: &str| joins.get(id).map_or_else(|| id.to_string(), Clone::clone);
        for line in lines
            .iter_mut()
            .filter(|l| l.tag_span.is_none() && !l.supplied)
        {
            let spoken = |quote: [usize; 2]| {
                line.spoken_spans
                    .iter()
                    .any(|span| span[0] < quote[1] && quote[0] < span[1])
            };
            let found = self
                .speakers
                .iter()
                .find(|(s, id)| spoken(s.quote) && line.listener.as_ref() != Some(id));
            let Some((supplied, id)) = found else {
                continue;
            };
            let chance = match (&line.speaker, line.confidence) {
                (None, _) => supplied.confidence,
                // Nothing says how likely this speaker is, so there is nothing to weigh.
                (Some(_), None) => continue,
                (Some(speaker), Some(own)) => {
                    let (own, other) = (f64::from(own), f64::from(supplied.confidence));
                    let neither = (1.0 - own) * (1.0 - other);
                    let share = |right: f64, rest: f64| {
                        let chance = if right + rest > 0.0 {
                            right / (right + rest)
                        } else {
                            0.0
                        };
                        (chance * 1_000.0).round() as f32 / 1_000.0
                    };
                    if person(speaker) == person(id) {
                        line.confidence = Some(share(own * other, neither));
                        continue;
                    }
                    let (kept, replaced) = (own * (1.0 - other), other * (1.0 - own));
                    if replaced <= kept {
                        line.confidence = Some(share(kept, replaced + neither));
                        continue;
                    }
                    share(replaced, kept + neither)
                }
            };
            line.speaker = Some(id.clone());
            line.supplied = true;
            line.confidence = Some(chance);
        }
    }
}

/// True when any line is blank (whitespace only), independent of line-ending style.
pub(super) fn has_blank_line(text: &str) -> bool {
    let mut newlines = 0;
    for c in text.chars() {
        match c {
            '\n' => {
                newlines += 1;
                if newlines == 2 {
                    return true;
                }
            }
            c if c.is_whitespace() => {}
            _ => newlines = 0,
        }
    }
    false
}

// Exclude quoted vocatives from the evidence used to resolve narrative pronouns.
pub(super) fn observe_text(register: &mut Register, text: &str, pack: &LanguagePack) {
    let mut open = None;
    let mut previous_end = 0usize;
    let paragraph_break = if has_blank_line(text) { 2 } else { 1 };
    for (sent_text, sent_start) in segment::split_sentences(text, pack) {
        if text[previous_end..sent_start].matches('\n').count() >= paragraph_break
            && sent_text
                .trim_start()
                .starts_with(super::dialogue::quotes::is_speech_mark)
        {
            open = None;
        }
        previous_end = sent_start + sent_text.len();
        let quotes = QuoteMap::scan_carrying(sent_text, open);
        open = quotes.opener_at_end;

        if segment::is_heading(text, sent_text, sent_start) {
            continue;
        }
        let named = entities::mentions_for_register(sent_text, pack);
        let mentions: Vec<_> = named.iter().filter(|m| !quotes.inside(m.start)).collect();
        let pronouns: Vec<_> = entities::extract_pronouns(sent_text, pack)
            .into_iter()
            .filter(|p| !quotes.inside(p.start))
            .map(|p| (p.text, p.start))
            .collect();
        register.observe(sent_text, &mentions, &pronouns, pack);
    }
}
