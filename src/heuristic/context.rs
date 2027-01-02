use super::dialogue::guesses;
use super::entities::coreference::Sentence;
use super::entities::register::Register;
use super::entities::{self, identities, EntityCandidate};
use super::pack::{lists, LanguagePack};
use super::segment;
use crate::types::{
    CharacterProfile, DialogueLine, DocumentAnalysis, Options, ResolvedAddressee, ResolvedMention,
    ResolvedSpeaker,
};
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
    addressees: Vec<ResolvedAddressee>,
    decisions: Vec<Decision>,
    cancelled: Option<Arc<AtomicBool>>,
    threads: Option<usize>,
}

/// What a model that read the whole scene says about one quotation, in place of Graph's answer.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(feature = "model"), allow(dead_code))]
pub(crate) struct Decision {
    pub quotes: Vec<[usize; 2]>,
    /// Graph's id of the speaker, or none where nobody is likely enough.
    pub speaker: Option<String>,
    pub chance: Option<f32>,
    /// The chance of each person who may be speaking.
    pub possible: Vec<(String, f32)>,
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

    /// Offer a known addressee for an unresolved spoken range in this source.
    pub fn with_resolved_addressees(mut self, addressees: Vec<ResolvedAddressee>) -> Self {
        self.addressees = addressees;
        self
    }

    /// This context without anything said about who speaks to whom.
    #[cfg(feature = "model")]
    pub(crate) fn without_speakers(&self) -> Self {
        Self {
            speakers: Vec::new(),
            addressees: Vec::new(),
            decisions: Vec::new(),
            ..self.clone()
        }
    }

    /// Put these answers in place of Graph's, in the order of the text.
    #[cfg(feature = "model")]
    pub(crate) fn with_decisions(mut self, decisions: Vec<Decision>) -> Self {
        self.decisions = decisions;
        self
    }

    pub(super) fn attribute_addressees(
        &self,
        document: &mut DocumentAnalysis,
        opts: &Options,
    ) -> BTreeSet<[usize; 2]> {
        let mut applied = BTreeSet::new();
        if self.addressees.is_empty() {
            return applied;
        }
        let known = Known::new(&document.characters, std::iter::empty(), opts);
        let floor = opts.min_confidence.unwrap_or(0.0);
        let mut by_quote = BTreeMap::<_, Vec<_>>::new();
        for item in &self.addressees {
            if item.confidence >= floor && item.confidence > 0.0 {
                if let Some(id) = known.id(&item.addressee) {
                    by_quote
                        .entry(item.quote)
                        .or_default()
                        .push((id, item.confidence));
                }
            }
        }
        for line in document
            .dialogue
            .lines
            .iter_mut()
            .filter(|line| line.listener.is_none())
        {
            let mut candidates = line
                .spoken_spans
                .iter()
                .filter_map(|quote| by_quote.get(quote))
                .flatten()
                .filter(|(id, _)| line.speaker.as_ref() != Some(id))
                .peekable();
            let Some((id, chance)) = candidates.peek().copied() else {
                continue;
            };
            let mut best = (id, chance);
            let mut tied = false;
            for (id, chance) in candidates {
                match chance.total_cmp(best.1) {
                    std::cmp::Ordering::Greater => {
                        best = (id, chance);
                        tied = false;
                    }
                    std::cmp::Ordering::Equal if id != best.0 => tied = true,
                    _ => {}
                }
            }
            if !tied {
                line.listener = Some(best.0.clone());
                line.listener_confidence = Some(*best.1);
                applied.insert(line.span);
            }
        }
        if !applied.is_empty() {
            document.dialogue.unattributed = document
                .dialogue
                .lines
                .iter()
                .filter(|line| line.speaker.is_none() || line.listener.is_none())
                .count();
        }
        applied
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

    /// The threads for work that is worth sharing out in any text.
    #[cfg(feature = "model")]
    pub(crate) fn workers(&self) -> usize {
        self.threads.unwrap_or_else(crate::parallel::available)
    }

    pub(crate) fn proceed(&self) -> Result<()> {
        match &self.cancelled {
            Some(flag) if flag.load(Ordering::Relaxed) => Err(NarrativeGraphError::Cancelled),
            _ => Ok(()),
        }
    }

    pub(super) fn validate(&self, text: &str) -> Result<()> {
        let spans = self.mentions.iter().map(|m| (m.span, m.confidence));
        let quotes = self.speakers.iter().map(|s| (s.quote, s.confidence));
        let addressees = self.addressees.iter().map(|s| (s.quote, s.confidence));
        for (span, confidence) in spans.chain(quotes).chain(addressees) {
            if span[0] >= span[1] || text.get(span[0]..span[1]).is_none() {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(span));
            }
            if !(0.0..=1.0).contains(&confidence) {
                return Err(NarrativeGraphError::InvalidEvidenceConfidence(confidence));
            }
        }
        for decision in &self.decisions {
            for &[a, b] in &decision.quotes {
                if a >= b || text.get(a..b).is_none() {
                    return Err(NarrativeGraphError::InvalidEvidenceSpan([a, b]));
                }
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
        let decisions = &self.decisions[..];
        if self.mentions.is_empty() && self.speakers.is_empty() {
            return Supplied {
                decisions,
                ..Supplied::default()
            };
        }
        let floor = opts.min_confidence.unwrap_or(0.0);
        let known = Known::new(&characters(), mentions, opts);
        let strongest_first = |a: f32, b: f32| b.partial_cmp(&a).expect("validated confidence");
        let mut mentions: Vec<_> = self
            .mentions
            .iter()
            .filter(|m| m.confidence >= floor)
            .filter_map(|m| Some((m, known.id(&m.name)?)))
            .collect();
        mentions.sort_by(|(a, _), (b, _)| strongest_first(a.confidence, b.confidence));
        mentions.sort_by_key(|(m, _)| m.span[0]);
        let mut speakers: Vec<_> = self
            .speakers
            .iter()
            .filter(|s| s.confidence >= floor)
            .filter_map(|s| Some((s, known.id(&s.speaker)?)))
            .collect();
        speakers.sort_by(|(a, _), (b, _)| strongest_first(a.confidence, b.confidence));
        Supplied {
            mentions,
            speakers,
            decisions,
        }
    }

    /// Identify everything in this context that can change what a text yields.
    pub(crate) fn fingerprint(&self, hasher: &mut impl Hasher) {
        self.register.hash(hasher);
        self.narrator.hash(hasher);
        for m in &self.mentions {
            (m.span, &m.name, m.confidence.to_bits()).hash(hasher);
        }
        self.mentions.len().hash(hasher);
        for a in &self.addressees {
            (a.quote, &a.addressee, a.confidence.to_bits()).hash(hasher);
        }
        self.addressees.len().hash(hasher);
        for s in &self.speakers {
            (s.quote, &s.speaker, s.confidence.to_bits()).hash(hasher);
        }
        for d in &self.decisions {
            (&d.quotes, &d.speaker, d.chance.map(f32::to_bits)).hash(hasher);
            for (who, chance) in &d.possible {
                (who, chance.to_bits()).hash(hasher);
            }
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
    decisions: &'c [Decision],
}

impl<'c> Supplied<'c> {
    /// Put the answers of a model that read the scene in place of the reader's own, and its chances
    /// in place of those in `said`, one entry for each line.
    pub fn decide(
        &self,
        lines: &mut [DialogueLine],
        mut said: Option<&mut Vec<BTreeMap<&'c str, f32>>>,
    ) {
        let mut next = 0;
        for (i, line) in lines.iter_mut().enumerate() {
            let shares = |decision: &Decision| {
                decision.quotes.iter().any(|quote| {
                    line.spoken_spans
                        .iter()
                        .any(|span| span[0] < quote[1] && quote[0] < span[1])
                })
            };
            let ends_before = |decision: &Decision| {
                decision
                    .quotes
                    .last()
                    .map_or(true, |quote| quote[1] <= line.span[0])
            };
            while self.decisions.get(next).is_some_and(ends_before) {
                next += 1;
            }
            let ahead = self.decisions[next..]
                .iter()
                .take_while(|d| d.quotes.first().is_some_and(|q| q[0] < line.span[1]));
            let own = |decision: &&Decision| {
                let mut quotes = decision.quotes.iter();
                quotes.any(|quote| line.spoken_spans.contains(quote))
            };
            let Some(decision) = ahead
                .clone()
                .find(own)
                .or_else(|| ahead.clone().find(|decision| shares(decision)))
            else {
                continue;
            };
            line.speaker.clone_from(&decision.speaker);
            line.confidence = decision.chance;
            line.possible_speakers.clear();
            if line.speaker.is_none() {
                line.tag_span = None;
            } else {
                let possible = decision.possible.iter();
                line.possible_speakers =
                    guesses::likeliest(possible.map(|(who, p)| (who.as_str(), *p)));
            }
            if line.listener == line.speaker {
                line.listener = None;
                line.listener_confidence = None;
            }
            if let Some(said) = said.as_mut().and_then(|said| said.get_mut(i)) {
                *said = decision
                    .possible
                    .iter()
                    .map(|(who, chance)| (who.as_str(), *chance))
                    .collect();
            }
        }
    }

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
            line.possible_speakers.clear();
            let chance = match (&line.speaker, line.confidence) {
                (None, _) => supplied.confidence,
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

pub(super) fn observe_text(register: &mut Register, text: &str, pack: &LanguagePack) {
    let mut carry = super::dialogue::quotes::Carry::new(text, pack);
    for (sent_text, sent_start) in segment::split_sentences(text, pack) {
        let quotes = carry.scan(text, sent_text, sent_start, pack).quotes;

        if segment::is_heading(text, sent_text, sent_start, pack) {
            continue;
        }
        let named = entities::mentions_for_register(sent_text, pack);
        let mentions: Vec<_> = named.iter().filter(|m| !quotes.inside(m.start)).collect();
        let pronouns: Vec<_> = entities::extract_pronouns(sent_text, pack, Default::default())
            .into_iter()
            .filter(|p| !quotes.inside(p.start))
            .map(|p| (p.text, p.start))
            .collect();
        register.observe(sent_text, &mentions, &pronouns, pack);
    }
}

impl Context {
    pub(super) fn same_inputs(&self, other: &Self) -> bool {
        self.register == other.register
            && self.narrator == other.narrator
            && self.mentions == other.mentions
            && self.speakers == other.speakers
            && self.addressees == other.addressees
            && self.decisions == other.decisions
    }

    pub(super) fn detached(mut self) -> Self {
        self.cancelled = None;
        self
    }

    pub(super) fn scene_context(&self) -> Self {
        Self {
            register: self.register.clone(),
            narrator: self.narrator.clone(),
            threads: self.threads,
            cancelled: self.cancelled.clone(),
            ..Self::default()
        }
    }

    pub(super) fn localize(&self, base: &Context, [start, end]: [usize; 2]) -> Result<Self> {
        let mut local = base.scene_context();
        local.cancelled.clone_from(&self.cancelled);
        local.threads = self.threads;
        let within = |span: [usize; 2]| -> Result<bool> {
            if span[1] <= start || span[0] >= end {
                return Ok(false);
            }
            if span[0] < start || span[1] > end {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(span));
            }
            Ok(true)
        };
        let shift = |span: [usize; 2]| span.map(|pos| pos - start);
        for m in &self.mentions {
            if within(m.span)? {
                local.mentions.push(ResolvedMention {
                    span: shift(m.span),
                    ..m.clone()
                });
            }
        }
        for s in &self.speakers {
            if within(s.quote)? {
                local.speakers.push(ResolvedSpeaker {
                    quote: shift(s.quote),
                    ..s.clone()
                });
            }
        }
        for a in &self.addressees {
            if within(a.quote)? {
                local.addressees.push(ResolvedAddressee {
                    quote: shift(a.quote),
                    ..a.clone()
                });
            }
        }
        for decision in &self.decisions {
            let mut count = 0;
            for &span in &decision.quotes {
                count += usize::from(within(span)?);
            }
            if count > 0 {
                if count != decision.quotes.len() {
                    return Err(NarrativeGraphError::InvalidReaderEvidence);
                }
                let mut rebased = decision.clone();
                rebased.quotes.iter_mut().for_each(|s| *s = shift(*s));
                local.decisions.push(rebased);
            }
        }
        Ok(local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heuristic::{entities::coreference::Document, pack::ENGLISH, words::WordTable};

    const TEXT: &str = "\"He left.\"";
    const QUOTE: [usize; 2] = [1, TEXT.len() - 1];

    fn line() -> DialogueLine {
        DialogueLine {
            speaker: None,
            listener: None,
            span: [0, TEXT.len()],
            spoken_spans: vec![QUOTE],
            tag_span: None,
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        }
    }

    #[test]
    fn equal_zero_confidences_keep_the_first_correction() {
        let mut opts = Options::default();
        let mut context = Context::default();
        for (name, confidence) in [("ada", -0.0), ("ben", 0.0)] {
            opts.aliases.insert(name.into(), name.into());
            context.mentions.push(ResolvedMention {
                span: [1, 3],
                name: name.into(),
                confidence,
            });
            context.speakers.push(ResolvedSpeaker {
                quote: QUOTE,
                speaker: name.into(),
                confidence,
            });
        }
        context.validate(TEXT).unwrap();
        let words = WordTable::new(TEXT);
        let doc = Document::read(&words, &opts, &ENGLISH, &context, false).unwrap();
        let supplied = context.supplied(&opts, Vec::new, std::iter::empty());
        let mentions = supplied.complete(&doc.sentences[0], &[], &ENGLISH);
        assert_eq!(mentions[0].normalized, "ada");
        let mut lines = [line()];
        supplied.attribute(&mut lines, &BTreeMap::new());
        assert_eq!(lines[0].speaker.as_deref(), Some("ada"));
    }

    #[test]
    fn speaker_correction_discards_confidence_in_the_removed_listener() {
        let decisions = [Decision {
            quotes: vec![QUOTE],
            speaker: Some("ada".into()),
            chance: Some(1.0),
            possible: Vec::new(),
        }];
        let supplied = Supplied {
            decisions: &decisions,
            ..Supplied::default()
        };
        let mut lines = [DialogueLine {
            listener: Some("ada".into()),
            listener_confidence: Some(0.1),
            ..line()
        }];
        supplied.decide(&mut lines, None);
        assert_eq!(lines[0].speaker.as_deref(), Some("ada"));
        assert_eq!(lines[0].listener, None);
        assert_eq!(lines[0].listener_confidence, None);
        assert!(lines[0].is_surely_attributed());
    }
}
