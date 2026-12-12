use std::collections::{BTreeMap, BTreeSet};

use anyhow::{anyhow, ensure, Context, Result};
use regex::Regex;
use tokenizers::{Tokenizer, TruncationParams};

use crate::{CharacterMention, CharacterProfile, DialogueLine, DocumentAnalysis, MentionKind};

use super::lazy::Lazy;

pub(crate) type Span = [usize; 2];

const MAX_CAST: usize = 24;
const MAX_TURNS: usize = 48;
const MAX_WINDOW: usize = 4700;
const MIN_WINDOW: usize = 2500;
const MARGIN: usize = 550;
pub(super) const LEGACY_TOKENS: usize = 1536;
pub(crate) const LONG_TOKENS: usize = 2000;
const PASSAGE_TOKENS: usize = 1856;
const MAX_MENTIONS: usize = 96;

pub(super) const REPORTING: &str = "said says asked asks cried cries replied replies answered answers exclaimed exclaims shouted shouts called calls whispered whispers continued continues interrupted interrupts inquired inquires demanded demands returned rejoined added adds repeated pronounced hallooed screamed muttered murmured observed remarked retorted sobbed snapped growled laughed began pleaded urged insisted declared resumed saying answering asking remarking responded uttered";
pub(super) const PRONOUNS: &str = "i me my mine myself you your yours yourself yourselves he him his himself she her hers herself it its itself we us our ours ourselves they them their theirs themselves";
// The titles the training data joined to a following name (scenes.py HONORIFICS).
const HONORIFICS: &str = "mr mrs ms miss dr prof rev captain sir dame lord lady";
const NOT_NAMES: &str = "and but for nor yes no oh well please come go stop where who why how whose which here there chapter part volume would should might may can shall let look then now the this that when what have will could some indeed";
const ROLE_ADJECTIVES: &str = "young little old older younger eldest smallest small tall short thin stout fat elderly lonely poor dear good lovely charming beautiful pretty handsome grave dark fair strange american english french foreign latter former first second third one-eyed blind red under middle-aged";
pub(super) const ROLES: &str = "artist painter man gentleman woman lady boy girl child lad interlocutor mother father son daughter brother sister wife husband uncle aunt stranger clergyman pastor companion friend soldier detective officer captain servant master maid nurse sailor doctor teacher gentlewoman";
pub(super) const NAME_AFFIXES: &str = " \n\r\t,:;—";
pub(super) const CLUSTER_AFFIXES: &str = " \t\r\n:;,—–.\"'’”‘“()";

pub(super) static WORD: Lazy<Regex> = Lazy::new(|| Regex::new(r"[\p{L}\p{N}]+").unwrap());
static PRONOUN: Lazy<Regex> =
    Lazy::new(|| Regex::new(&format!(r"(?i)\b(?:{})\b", variants(PRONOUNS))).unwrap());
static DESCRIPTIONS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(
        r"(?i)\b(?:the|a|an|his|her|my|your|their|our|this|that) +(?:(?:{}) +){{0,4}}(?:{})\b",
        variants(ROLE_ADJECTIVES),
        variants(ROLES)
    ))
    .unwrap()
});
static PERSON: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:the|a|an|this|that)\s+(?:(?:little|young|small|old|thin|tall|elderly|stout|strange|poor|short)\s+){0,3}(?:man|gentleman|woman|lady|girl|boy|child|stranger|officer|clergyman|captain)\b").unwrap()
});
static POSSESSIVE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^\s*['’]\s*s\b").unwrap());
static IMMEDIATE_POSSESSIVE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^['’]s\b").unwrap());
pub(super) static PARAGRAPH: Lazy<Regex> = Lazy::new(|| Regex::new(r"\n[ \t\r]*\n").unwrap());
static SCENE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?im)\n\s*\n\s*\n|^\s*(?:chapter\s+[\w .]+|(?:\*\s*){3})$").unwrap());

fn variants(words: &str) -> String {
    words.replace(' ', "|")
}

pub(super) fn includes(words: &str, value: &str) -> bool {
    words.split_ascii_whitespace().any(|word| word == value)
}

pub(super) fn norm(value: &str) -> String {
    WORD.find_iter(value)
        .map(|word| {
            word.as_str()
                .to_lowercase()
                .replace('ß', "ss")
                .replace('ς', "σ")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn tag_head(text: &str) -> bool {
    let mut words = WORD.find_iter(text).map(|m| m.as_str().to_lowercase());
    words.next().is_some_and(|word| {
        includes(REPORTING, &word)
            || ((word.ends_with("ly") || word == "then")
                && words.next().is_some_and(|w| includes(REPORTING, &w)))
    })
}

pub(super) fn trim<'a>(value: &'a str, affixes: &str) -> &'a str {
    value.trim_matches(|c| affixes.contains(c))
}

pub(crate) struct Source<'a> {
    pub text: &'a str,
    bytes: Vec<usize>,
}

impl<'a> Source<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text
                .char_indices()
                .map(|(at, _)| at)
                .chain([text.len()])
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.bytes.len() - 1
    }

    pub fn byte_span(&self, [a, b]: Span) -> Span {
        [self.bytes[a], self.bytes[b]]
    }

    pub fn span(&self, [a, b]: Span) -> Result<Span> {
        Ok([
            self.bytes
                .binary_search(&a)
                .map_err(|_| anyhow!("invalid span start"))?,
            self.bytes
                .binary_search(&b)
                .map_err(|_| anyhow!("invalid span end"))?,
        ])
    }

    pub fn part(&self, range: Span) -> &'a str {
        if range[0] > range[1] {
            return "";
        }
        let [a, b] = self.byte_span(range);
        &self.text[a..b]
    }
}

#[cfg_attr(test, derive(Clone))]
pub(crate) struct Passage<'a> {
    pub source: &'a Source<'a>,
    pub profiles: BTreeMap<String, CharacterProfile>,
    pub raw_mentions: Vec<CharacterMention>,
    pub lines: Vec<DialogueLine>,
    pub native: BTreeSet<Span>,
    spoken: Vec<Span>,
    cuts: Vec<usize>,
    pub directional_tags: bool,
    /// Words that precede names without belonging to them (see `constraints::modifier_words`);
    /// set only for readers whose clusters were not built like the training data's.
    pub name_modifiers: Option<BTreeSet<String>>,
    pub narrator: Option<String>,
    pub reporting: Vec<Option<String>>,
    pub reporting_profiles: BTreeSet<String>,
    pub fixed: super::Assignments,
}

#[derive(Clone)]
pub(crate) struct Mention {
    pub span: Span,
    pub identity: Option<String>,
    pub kind: MentionKind,
}

pub(crate) struct Scene {
    pub ids: Vec<i64>,
    pub quotes: Vec<[i64; 2]>,
    pub names: Vec<[i64; 2]>,
    pub mentions: Vec<[i64; 2]>,
    pub kind: Vec<i64>,
    pub linked: Vec<i64>,
    pub cue: Vec<bool>,
    pub roster: Vec<String>,
    pub turns: Vec<usize>,
    /// The window's mention candidates, in the order of `mentions`.
    pub references: Vec<Mention>,
    /// Token span of the whole passage after the roster prefix (`[0, 1]` when it projects to none).
    pub passage: [i64; 2],
}

struct EncodingMode {
    body: Span,
    long: bool,
}

impl<'a> Passage<'a> {
    pub fn new(source: &'a Source<'a>, document: &DocumentAnalysis) -> Result<Self> {
        let mut lines = document.dialogue.lines.clone();
        for line in &mut lines {
            line.span = source.span(line.span)?;
            ensure!(
                line.span[0] < line.span[1] && !line.spoken_spans.is_empty(),
                "invalid dialogue span"
            );
            for span in &mut line.spoken_spans {
                *span = source.span(*span)?;
                ensure!(
                    line.span[0] <= span[0] && span[0] < span[1] && span[1] <= line.span[1],
                    "invalid spoken span"
                );
            }
        }
        lines.sort_by_key(|line| line.span);
        let spoken = spoken_coverage(&lines);
        let native = lines.iter().map(|line| line.span).collect();
        let mut raw_mentions = document.mentions.clone();
        for mention in &mut raw_mentions {
            mention.span = source.span(mention.span)?;
            ensure!(mention.span[0] < mention.span[1], "invalid mention span");
        }
        raw_mentions.sort_by(|a, b| (a.span, &a.id).cmp(&(b.span, &b.id)));
        let cuts = SCENE
            .find_iter(source.text)
            .map(|m| source.span([m.start(), m.end()]).map(|range| range[1]))
            .collect::<Result<_>>()?;
        Ok(Self {
            source,
            profiles: document
                .characters
                .iter()
                .map(|p| (p.id.clone(), p.clone()))
                .collect(),
            raw_mentions,
            lines,
            native,
            spoken,
            cuts,
            directional_tags: false,
            name_modifiers: None,
            narrator: None,
            reporting: Vec::new(),
            reporting_profiles: BTreeSet::new(),
            fixed: BTreeMap::new(),
        })
    }

    pub fn mentions(&self) -> impl Iterator<Item = &CharacterMention> {
        self.raw_mentions
            .iter()
            .filter(|m| self.profiles.contains_key(&m.id))
    }

    pub fn mentions_in(&self, [left, right]: Span) -> impl Iterator<Item = &CharacterMention> {
        let start = self.raw_mentions.partition_point(|m| m.span[0] < left);
        self.raw_mentions[start..]
            .iter()
            .take_while(move |m| m.span[0] < right)
            .filter(|m| self.profiles.contains_key(&m.id))
    }

    pub fn corroborate(&mut self, clusters: &[Vec<Span>]) {
        let mut supported: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for group in clusters.iter().filter(|group| group.len() > 1) {
            for &[a, b] in group {
                supported.entry(b).or_default().push(a);
            }
        }
        let mut names: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for mention in &self.raw_mentions {
            if mention.kind != MentionKind::Name || self.profiles.contains_key(&mention.id) {
                continue;
            }
            let [a, b] = mention.span;
            if supported
                .get(&b)
                .is_some_and(|starts| starts.iter().any(|&c| 2 * (b - a.max(c)) >= b - a.min(c)))
            {
                names
                    .entry(mention.id.clone())
                    .or_default()
                    .insert(self.source.part(mention.span).to_owned());
            }
        }
        for (id, aliases) in names {
            self.profiles.insert(
                id.clone(),
                CharacterProfile {
                    id,
                    aliases: aliases.into_iter().collect(),
                    gender: None,
                    family: Vec::new(),
                },
            );
        }
    }

    pub fn quoted(&self, offset: usize) -> bool {
        let i = self.spoken.partition_point(|span| span[0] <= offset);
        i > 0 && self.spoken[i - 1][1] > offset
    }

    pub fn quote_anchor(&self, [start, end]: Span) -> Option<&str> {
        let index = self
            .lines
            .partition_point(|line| line.span[0] <= start)
            .checked_sub(1)?;
        self.lines[index]
            .spoken_spans
            .iter()
            .any(|&[a, b]| a <= start && end <= b)
            .then(|| self.anchor(index))
            .flatten()
    }

    pub fn regions(&self, index: usize, width: usize) -> Vec<(Span, bool)> {
        let q = &self.lines[index];
        let lower = index.checked_sub(1).map_or(0, |i| self.lines[i].span[1]);
        let upper = self
            .lines
            .get(index + 1)
            .map_or(self.source.len(), |line| line.span[0]);
        let mut areas = vec![([q.span[1], upper.min(q.span[1] + width)], true)];
        areas.extend(
            q.spoken_spans
                .windows(2)
                .map(|pair| ([pair[0][1], pair[1][0]], true)),
        );
        areas.push((
            [lower.max(q.span[0].saturating_sub(width)), q.span[0]],
            false,
        ));
        areas
    }

    pub fn scene(&self, at: usize) -> usize {
        self.cuts.partition_point(|cut| *cut <= at)
    }

    pub fn tag_regions(&self, index: usize, width: usize) -> Vec<(Span, bool)> {
        let mut regions = self.regions(index, width);
        if self.directional_tags {
            let ([left, right], _) = regions[0];
            if left <= right
                && self
                    .lines
                    .get(index + 1)
                    .is_some_and(|line| line.span[0] == right)
                && self.source.part([left, right]).trim_end().ends_with(':')
            {
                regions.remove(0);
            }
        }
        regions
    }

    pub fn name_tag(&self, index: usize) -> Option<&str> {
        if self.directional_tags {
            return self.directional_name(index, false);
        }
        let mut matches = BTreeSet::new();
        for ([left, right], after) in self.regions(index, 105) {
            for mention in self.mentions_in([left, right]) {
                let [a, b] = mention.span;
                if mention.kind != MentionKind::Name || b > right || self.quoted(a) {
                    continue;
                }
                let head = trim(self.source.part([left, a]), NAME_AFFIXES).to_lowercase();
                let tail = trim(self.source.part([b, right]), " \n\r\t,:;—.").to_lowercase();
                let plausible = if after {
                    includes(REPORTING, &head) || (head.is_empty() && tag_head(&tail))
                } else {
                    includes(REPORTING, &tail)
                        || (tail.is_empty()
                            && head
                                .split_whitespace()
                                .last()
                                .is_some_and(|word| includes(REPORTING, word)))
                };
                if plausible {
                    matches.insert(mention.id.as_str());
                }
            }
        }
        (matches.len() == 1).then(|| *matches.first().unwrap())
    }

    pub fn anchor(&self, index: usize) -> Option<&str> {
        self.reporting
            .get(index)
            .and_then(Option::as_deref)
            .or_else(|| self.name_anchor(index))
    }

    pub fn name_anchor(&self, index: usize) -> Option<&str> {
        if self.directional_tags {
            return self.directional_name(index, true);
        }
        let identity = self.name_tag(index)?;
        for ([left, right], after) in self.regions(index, 105) {
            if !after {
                if self
                    .source
                    .part([left, right])
                    .trim_end()
                    .ends_with([',', ':'])
                {
                    return Some(identity);
                }
                continue;
            }
            for mention in self.mentions_in([left, right]) {
                let [a, b] = mention.span;
                if mention.kind != MentionKind::Name || mention.id != identity || b > right {
                    continue;
                }
                let before = self.source.part([left, a]);
                if PARAGRAPH.is_match(before) {
                    continue;
                }
                let lead = trim(before, NAME_AFFIXES).to_lowercase();
                if includes(REPORTING, &lead)
                    || (lead.is_empty() && tag_head(self.source.part([b, right])))
                {
                    return Some(identity);
                }
            }
        }
        None
    }

    fn directional_name(&self, index: usize, hard: bool) -> Option<&str> {
        let mut names = BTreeSet::new();
        for ([left, right], after) in self.tag_regions(index, 105) {
            let region = self.source.part([left, right]);
            let introduces_quote = region.trim_end().ends_with([',', ':']);
            for mention in self.mentions_in([left, right]) {
                let [a, b] = mention.span;
                if mention.kind != MentionKind::Name || b > right || self.quoted(a) {
                    continue;
                }
                let lead = self.source.part([left, a]);
                let trail = self.source.part([b, right]);
                let head = trim(lead, NAME_AFFIXES).to_lowercase();
                let tail = trim(trail, " \n\r\t,:;—.").to_lowercase();
                let reporting_verb = |word: &str| includes(REPORTING, word);
                let found = if after {
                    !PARAGRAPH.is_match(lead)
                        && (reporting_verb(&head) || (head.is_empty() && tag_head(&tail)))
                } else if !hard || introduces_quote {
                    let terminal = WORD.find_iter(&tail).last().is_some_and(|word| {
                        includes(
                            "exclaiming crying replying whispering murmuring shouting",
                            word.as_str(),
                        )
                    });
                    reporting_verb(&tail)
                        || (region.trim_end().ends_with(':')
                            && tag_head(&tail)
                            && !trail.contains(['.', '!', '?'])
                            && !PARAGRAPH.is_match(trail))
                        || (tail.is_empty()
                            && head.split_whitespace().last().is_some_and(reporting_verb))
                        || (introduces_quote
                            && terminal
                            && trail.contains(',')
                            && !trail.contains(['.', '!', '?'])
                            && !PARAGRAPH.is_match(trail))
                } else {
                    false
                };
                if found {
                    names.insert(mention.id.as_str());
                }
            }
        }
        (names.len() == 1).then(|| *names.first().unwrap())
    }

    pub fn expand(&mut self, screen: bool) {
        self.recover_quotations();
        super::layout::recover(self.source, &mut self.lines, &mut self.native);
        self.spoken = spoken_coverage(&self.lines);
        if screen {
            self.lines.retain(|line| {
                self.native.contains(&line.span)
                    || super::layout::plausible_supplement(self.source, line.span)
            });
        }
        self.lines.sort_by_key(|line| line.span);
    }

    /// Adds each balanced quotation holding a word that no reader line covers, as an
    /// unattributed line (the quotation recovery the training data was prepared with).
    pub fn recover_quotations(&mut self) {
        let mut ends = Vec::with_capacity(self.spoken.len());
        for &[_, end] in &self.spoken {
            ends.push(end.max(ends.last().copied().unwrap_or(0)));
        }
        let mut open = None;
        let mut char_iter = self.source.text.chars().enumerate().peekable();
        while let Some((at, mark)) = char_iter.next() {
            let opening = match mark {
                '“' => Some('”'),
                '‘' => Some('’'),
                '«' => Some('»'),
                '「' => Some('」'),
                '"' => Some('"'),
                '”' | '’' | '»' | '」' => None,
                _ => continue,
            };
            let Some((left, close)) = open else {
                open = opening.map(|c| (at, c));
                continue;
            };
            if mark != close
                || (mark == '’' && char_iter.peek().is_some_and(|(_, c)| c.is_alphanumeric()))
            {
                if at - left >= 4000 && opening.is_some() {
                    open = opening.map(|c| (at, c));
                }
                continue;
            }
            open = None;
            let span = [left, at + 1];
            let after = self.spoken.partition_point(|s| s[0] < span[1]);
            if (after > 0 && ends[after - 1] > left)
                || !WORD.is_match(self.source.part([left + 1, at]))
            {
                continue;
            }
            self.lines.push(DialogueLine {
                span,
                spoken_spans: vec![span],
                speaker: None,
                listener: None,
                tag_span: None,
            });
        }
    }

    fn candidates(&self, nominal: Option<&Regex>) -> Result<Vec<Mention>> {
        let mut mentions = BTreeSet::new();
        let mut coverage: BTreeMap<MentionKind, Vec<Span>> = BTreeMap::new();
        let mut aliases: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for mention in self.mentions() {
            mentions.insert((
                mention.span,
                kind_order(mention.kind),
                Some(mention.id.clone()),
                mention.kind,
            ));
            let spans = coverage.entry(mention.kind).or_default();
            spans.push([
                mention.span[0],
                mention.span[1].max(spans.last().map_or(0, |s| s[1])),
            ]);
        }
        for (id, profile) in &self.profiles {
            if self.reporting_profiles.contains(id) {
                continue;
            }
            for form in profile.aliases.iter().chain([id]) {
                aliases.entry(norm(form)).or_default().insert(id);
            }
        }
        let mut include = |span: Span, kind| {
            if let Some(spans) = coverage.get(&kind) {
                let at = spans.partition_point(|s| s[0] < span[1]);
                if at > 0 && spans[at - 1][1] > span[0] {
                    return;
                }
            }
            let choice = (kind != MentionKind::Pronoun)
                .then(|| aliases.get(&norm(self.source.part(span))))
                .flatten()
                .filter(|names| names.len() == 1)
                .map(|names| names.first().unwrap().to_string());
            mentions.insert((span, kind_order(kind), choice, kind));
        };
        let text = self.source.text;
        for (pattern, excluded) in [
            (&*PERSON, &*IMMEDIATE_POSSESSIVE),
            (&*DESCRIPTIONS, &*POSSESSIVE),
        ] {
            for m in pattern.find_iter(text) {
                if !excluded.is_match(&text[m.end()..]) {
                    include(
                        self.source.span([m.start(), m.end()])?,
                        MentionKind::Description,
                    );
                }
            }
        }
        if let Some(pattern) = nominal {
            for m in pattern.find_iter(text) {
                if !POSSESSIVE.is_match(&text[m.end()..]) {
                    include(
                        self.source.span([m.start(), m.end()])?,
                        MentionKind::Description,
                    );
                }
            }
        }
        for m in PRONOUN.find_iter(text) {
            include(
                self.source.span([m.start(), m.end()])?,
                MentionKind::Pronoun,
            );
        }
        let words: Vec<_> = WORD.find_iter(text).collect();
        let mut i = 0;
        while i < words.len() {
            let first = words[i];
            let word = first.as_str().to_lowercase();
            if !eligible_name(first.as_str()) || word.chars().count() < 2 {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < words.len().min(i + 4) {
                let previous = words[j - 1];
                let following = words[j];
                let gap = trim(&text[previous.end()..following.start()], " \t");
                if !(gap.is_empty()
                    || (gap == "." && includes(HONORIFICS, &previous.as_str().to_lowercase())))
                    || !eligible_name(following.as_str())
                {
                    break;
                }
                j += 1;
            }
            if j > i + 1 || !includes(HONORIFICS, &word) {
                include(
                    self.source.span([first.start(), words[j - 1].end()])?,
                    MentionKind::Name,
                );
            }
            i = j;
        }
        Ok(mentions
            .into_iter()
            .map(|(span, _, identity, kind)| Mention {
                span,
                identity,
                kind,
            })
            .collect())
    }

    pub fn expand_and_encode(
        &mut self,
        tokenizer: &Tokenizer,
        tokens: usize,
        stride: usize,
        direct: bool,
        nominal: Option<&Regex>,
        prepared: Option<&'a [Option<String>]>,
    ) -> Result<Vec<Scene>> {
        // Training read each line's anchor from roster preparation, which ran before interrupted
        // quotations were merged; the list is indexed by the merged lines all the same.
        let anchors: Vec<Option<&str>> = match prepared {
            Some(prepared) => (0..self.lines.len())
                .map(|i| prepared.get(i).and_then(|a| a.as_deref()))
                .collect(),
            None => (0..self.lines.len()).map(|i| self.anchor(i)).collect(),
        };
        let mentions = self.candidates(nominal)?;
        let mut appearances: BTreeMap<&str, usize> =
            self.profiles.keys().map(|id| (id.as_str(), 0)).collect();
        for mention in self.mentions().filter(|m| m.kind == MentionKind::Name) {
            *appearances.entry(&mention.id).or_default() += 1;
        }
        for line in &self.lines {
            for (id, points) in [(line.speaker.as_deref(), 2), (line.listener.as_deref(), 1)] {
                if let Some(id) = id {
                    *appearances.entry(id).or_default() += points;
                }
            }
        }
        let mut global: Vec<_> = appearances.into_iter().collect();
        global.sort_by_key(|&(id, count)| (std::cmp::Reverse(count), id));
        if tokens == LONG_TOKENS {
            return self.long_windows(tokenizer, &anchors, &mentions, &global, direct, stride);
        }
        let mut scenes = Vec::new();
        let mut left = 0;
        while left < self.lines.len() {
            let mut right = left + 1;
            let [first, mut last] = self.lines[left].span;
            let scene = self.cuts.partition_point(|cut| *cut <= first);
            let mut required = Vec::new();
            self.require(left, &anchors, &mut required);
            while right < self.lines.len().min(left + MAX_TURNS) {
                let [a, b] = self.lines[right].span;
                if last.max(b) - first > MAX_WINDOW - 2 * MARGIN
                    || a.saturating_sub(last) > 1300
                    || self.cuts.partition_point(|cut| *cut <= a) != scene
                {
                    break;
                }
                let old_len = required.len();
                self.require(right, &anchors, &mut required);
                if required.len() > MAX_CAST {
                    required.truncate(old_len);
                    break;
                }
                last = last.max(b);
                right += 1;
            }
            let lower = scene.checked_sub(1).map_or(0, |i| self.cuts[i]);
            let upper = self
                .cuts
                .get(self.cuts.partition_point(|cut| *cut < last))
                .copied()
                .unwrap_or(self.source.len());
            let width =
                (last - first).max((last - first + 2 * MARGIN).clamp(MIN_WINDOW, MAX_WINDOW));
            let start = lower.max(first.saturating_sub((width - (last - first)) / 2));
            let end = upper.min(start + width);
            let start = lower.max(end.saturating_sub(width));
            let local: Vec<_> = mentions[mentions.partition_point(|m| m.span[0] < start)..]
                .iter()
                .take_while(|m| m.span[0] < end)
                .filter(|m| m.span[1] <= end)
                .collect();
            let cast = self.cast(
                [left, right],
                [start, end],
                &local,
                &anchors,
                &global,
                required,
            );
            let encoded = self.encode(
                tokenizer,
                (left..right).collect(),
                &anchors,
                cast,
                local,
                EncodingMode {
                    body: [start, end],
                    long: false,
                },
            )?;
            if !encoded.quotes.is_empty() {
                scenes.push(encoded);
            }
            left = right;
        }
        Ok(scenes)
    }

    fn long_windows(
        &self,
        tokenizer: &Tokenizer,
        anchors: &[Option<&str>],
        mentions: &[Mention],
        global: &[(&str, usize)],
        direct: bool,
        stride: usize,
    ) -> Result<Vec<Scene>> {
        let mut backend = tokenizer.clone();
        backend
            .with_truncation(None)
            .map_err(|e| anyhow!("setting manuscript tokenizer: {e}"))?;
        let encoding = backend
            .encode_char_offsets(self.source.text, false)
            .map_err(|e| anyhow!("tokenizing manuscript: {e}"))?;
        let tokens = encoding.get_offsets();
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let mut by_window = BTreeMap::<usize, Vec<usize>>::new();
        for (index, line) in self.lines.iter().enumerate() {
            let center = (line.span[0] + line.span[1]) / 2;
            let token = tokens
                .partition_point(|&(left, _)| left <= center)
                .saturating_sub(1);
            by_window.entry(token / stride).or_default().push(index);
        }
        let count = tokens.len().div_ceil(stride);
        let margin = (PASSAGE_TOKENS - stride) / 2;
        let mut scenes = Vec::new();
        for index in 0..count {
            if !direct && !by_window.contains_key(&index) {
                continue;
            }
            let left = (index * stride).saturating_sub(margin);
            let right = ((index + 1) * stride + margin).min(tokens.len());
            let start = if left == 0 { 0 } else { tokens[left].0 };
            let end = if right == tokens.len() {
                self.source.len()
            } else {
                tokens[right - 1].1
            };
            let first = if index == 0 {
                0
            } else {
                tokens[index * stride].0
            };
            let stop = tokens
                .get((index + 1) * stride)
                .map_or(self.source.len(), |span| span.0);
            let turns: Vec<_> = by_window
                .get(&index)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&i| {
                    let [a, b] = self.lines[i].span;
                    a >= start && b <= end
                })
                .collect();
            let local: Vec<_> = mentions[mentions.partition_point(|m| m.span[0] < start)..]
                .iter()
                .take_while(|m| m.span[0] < end)
                .filter(|m| m.span[1] <= end)
                .collect();
            if turns.is_empty() && !local.iter().any(|m| first <= m.span[0] && m.span[0] < stop) {
                continue;
            }
            let mut previous = 0;
            let mut required = Vec::new();
            let mut owner_start = first;
            for at in 0..=turns.len() {
                let old_len = required.len();
                if let Some(&turn) = turns.get(at) {
                    self.require(turn, anchors, &mut required);
                    if required.len() <= MAX_CAST {
                        continue;
                    }
                }
                required.truncate(old_len);
                let group = &turns[previous..at];
                let range = match (group.first(), group.last()) {
                    (Some(&a), Some(&b)) => [a, b + 1],
                    _ => {
                        let i = self.lines.partition_point(|line| line.span[0] < first);
                        [i, i]
                    }
                };
                let owner_end = turns.get(at).map_or(stop, |&turn| {
                    let [a, b] = self.lines[turn].span;
                    ((a + b) / 2).clamp(owner_start, stop)
                });
                let cast = self.cast(
                    range,
                    [start, end],
                    &local,
                    anchors,
                    global,
                    std::mem::take(&mut required),
                );
                let cast = training_order(cast, group.iter().map(|&turn| anchors[turn]));
                let scene = self.encode(
                    tokenizer,
                    group.to_vec(),
                    anchors,
                    cast,
                    local.clone(),
                    EncodingMode {
                        body: [start, end],
                        long: true,
                    },
                )?;
                if !scene.quotes.is_empty() || (direct && !scene.mentions.is_empty()) {
                    scenes.push(scene);
                }
                if let Some(&turn) = turns.get(at) {
                    self.require(turn, anchors, &mut required);
                    previous = at;
                    owner_start = owner_end;
                }
            }
        }
        Ok(scenes)
    }

    fn require<'b>(
        &'b self,
        index: usize,
        anchors: &[Option<&'b str>],
        required: &mut Vec<&'b str>,
    ) {
        let line = &self.lines[index];
        for id in [
            anchors[index],
            line.speaker.as_deref(),
            line.listener.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !required.contains(&id) {
                required.push(id);
            }
        }
    }

    fn cast<'b>(
        &'b self,
        [left, right]: Span,
        [start, end]: Span,
        local: &[&'b Mention],
        anchors: &[Option<&'b str>],
        global: &[(&'b str, usize)],
        mut required: Vec<&'b str>,
    ) -> Vec<&'b str> {
        let mut scores = BTreeMap::new();
        for mention in local {
            if let Some(id) = mention.identity.as_deref() {
                let amount = if mention.kind == MentionKind::Name && !self.quoted(mention.span[0]) {
                    3.
                } else {
                    1.
                };
                *scores.entry(id).or_insert(0.) += amount;
            }
        }
        let lo = left.saturating_sub(4);
        for (line, anchor) in self.lines[lo..(right + 4).min(self.lines.len())]
            .iter()
            .zip(&anchors[lo..])
        {
            let [a, b] = line.span;
            let gap = a.saturating_sub(end).max(start.saturating_sub(b));
            let scale = 1. / (1. + gap as f64 / 200.);
            for id in [line.speaker.as_deref(), line.listener.as_deref(), *anchor]
                .into_iter()
                .flatten()
            {
                *scores.entry(id).or_insert(0.) += 2. * scale;
            }
        }
        let slots = MAX_CAST - required.len();
        let fallback: Vec<_> = global
            .iter()
            .map(|&(id, _)| id)
            .filter(|id| !scores.contains_key(id) && !required.contains(id))
            .take(4.min(slots))
            .collect();
        let mut scored: Vec<_> = scores
            .into_iter()
            .filter(|(id, _)| !required.contains(id))
            .collect();
        scored.sort_by(|(a, x), (b, y)| f64::total_cmp(y, x).then(a.cmp(b)));
        required.extend(
            scored
                .into_iter()
                .map(|(id, _)| id)
                .take(slots - fallback.len()),
        );
        required.extend(fallback);
        for &(id, _) in global {
            if required.len() == MAX_CAST {
                break;
            }
            if !required.contains(&id) {
                required.push(id);
            }
        }
        required
    }

    fn encode(
        &self,
        tokenizer: &Tokenizer,
        turn_ids: Vec<usize>,
        anchors: &[Option<&str>],
        cast: Vec<&str>,
        mentions: Vec<&Mention>,
        mode: EncodingMode,
    ) -> Result<Scene> {
        let body = mode.body;
        let mut input = String::from("Cast:\n");
        let mut offset = input.len();
        let mut roster_spans = Vec::new();
        for id in cast {
            let alias = canonical_name(self.profiles.get(id), id);
            let display: String = alias.chars().take(64).collect();
            let display = display.trim_end();
            let end = offset + display.chars().count();
            roster_spans.push((id, [offset, end]));
            input.push_str(display);
            input.push('\n');
            offset = end + 1;
        }
        input.push_str("\nPassage:\n");
        offset += "\nPassage:\n".len();
        input.push_str(self.source.part(body));
        let input = Source::new(&input);
        let encoding = tokenizer
            .encode_char_offsets(input.text, true)
            .map_err(|e| anyhow!("tokenizing scene: {e}"))?;
        let geometry = Geometry::new(&input, encoding.get_offsets());
        let passage = geometry
            .project([offset, offset + (body[1] - body[0])])
            .unwrap_or([0, 1]);
        let mut roster = Vec::new();
        let mut names = Vec::new();
        for (id, span) in roster_spans {
            if let Some(tokens) = geometry.project(span) {
                roster.push(id.to_owned());
                names.push(tokens);
            }
        }
        let mut quotes = Vec::new();
        let mut turns = Vec::new();
        let mut cue = Vec::new();
        let mut speech = Vec::new();
        for index in turn_ids {
            let line = &self.lines[index];
            let [a, b] = hull(&line.spoken_spans);
            if let Some(tokens) = geometry.project([a - body[0] + offset, b - body[0] + offset]) {
                quotes.push(tokens);
                turns.push(index);
                for id in &roster {
                    cue.extend([
                        line.speaker.as_ref() == Some(id),
                        line.listener.as_ref() == Some(id),
                        anchors[index] == Some(id),
                    ]);
                }
                speech.extend(line.spoken_spans.iter().copied());
            }
        }
        let mut candidates: Vec<_> = mentions
            .into_iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let [a, b] = m.span;
                geometry
                    .project([a - body[0] + offset, b - body[0] + offset])
                    .map(|range| (i, m, range))
            })
            .collect();
        if !mode.long && candidates.len() > MAX_MENTIONS {
            candidates.sort_by_key(|(i, mention, _)| {
                let [a, b] = mention.span;
                let distance = speech
                    .iter()
                    .map(|&[l, r]| l.saturating_sub(b).max(a.saturating_sub(r)))
                    .min()
                    .unwrap_or(LEGACY_TOKENS);
                let outside = speech.iter().all(|&[l, r]| b <= l || r <= a);
                (
                    !(outside && distance <= 120),
                    !mention
                        .identity
                        .as_ref()
                        .is_some_and(|id| roster.contains(id)),
                    distance,
                    *i,
                )
            });
            candidates.truncate(MAX_MENTIONS);
            candidates.sort_by_key(|row| row.0);
        }
        Ok(Scene {
            ids: encoding.get_ids().iter().map(|&id| i64::from(id)).collect(),
            quotes,
            names,
            mentions: candidates.iter().map(|row| row.2).collect(),
            kind: candidates
                .iter()
                .map(|row| match row.1.kind {
                    MentionKind::Name => 0,
                    MentionKind::Pronoun => 1,
                    MentionKind::Description => 2,
                })
                .collect(),
            linked: candidates
                .iter()
                .map(|row| {
                    row.1
                        .identity
                        .as_ref()
                        .and_then(|name| roster.iter().position(|id| id == name))
                        .map_or(0, |at| at as i64 + 1)
                })
                .collect(),
            roster,
            turns,
            references: candidates.into_iter().map(|row| row.1.clone()).collect(),
            cue,
            passage,
        })
    }
}

/// The name a character carries in a window's cast list, which the model reads: the first
/// non-blank alias of its profile with whitespace collapsed, or the id when the profile has none.
/// A roster entry is the profile's id, so this is the character's name in every window.
pub(crate) fn canonical_name(profile: Option<&CharacterProfile>, id: &str) -> String {
    profile
        .into_iter()
        .flat_map(|profile| &profile.aliases)
        .find(|name| !name.trim().is_empty())
        .map_or_else(
            || id.to_owned(),
            |name| name.split_whitespace().collect::<Vec<_>>().join(" "),
        )
}

/// The slot order training used: the window's resolved reporting speakers first, in turn order,
/// then the rest of the cast as selected.
fn training_order<'b>(
    cast: Vec<&'b str>,
    anchors: impl Iterator<Item = Option<&'b str>>,
) -> Vec<&'b str> {
    let mut ordered: Vec<&str> = Vec::with_capacity(cast.len());
    for id in anchors.flatten() {
        if cast.contains(&id) && !ordered.contains(&id) {
            ordered.push(id);
        }
    }
    for id in cast {
        if !ordered.contains(&id) {
            ordered.push(id);
        }
    }
    ordered.truncate(MAX_CAST);
    ordered
}

fn spoken_coverage(lines: &[DialogueLine]) -> Vec<Span> {
    let mut spans: Vec<_> = lines
        .iter()
        .flat_map(|line| line.spoken_spans.iter().copied())
        .collect();
    spans.sort_unstable();
    let mut coverage: Vec<Span> = Vec::new();
    for [a, b] in spans {
        if let Some(last) = coverage.last_mut().filter(|last| a <= last[1]) {
            last[1] = last[1].max(b);
        } else {
            coverage.push([a, b]);
        }
    }
    coverage
}

pub(super) fn eligible_name(word: &str) -> bool {
    let lower = word.to_lowercase();
    word.starts_with(char::is_uppercase)
        && ![NOT_NAMES, PRONOUNS, REPORTING]
            .iter()
            .any(|list| includes(list, &lower))
}

fn kind_order(kind: MentionKind) -> usize {
    match kind {
        MentionKind::Description => 0,
        MentionKind::Name => 1,
        MentionKind::Pronoun => 2,
    }
}

pub(crate) fn hull(spans: &[Span]) -> Span {
    [
        spans.iter().map(|s| s[0]).min().unwrap(),
        spans.iter().map(|s| s[1]).max().unwrap(),
    ]
}

struct Geometry<'a> {
    source: &'a Source<'a>,
    tokens: Vec<(usize, usize, usize)>,
}

impl<'a> Geometry<'a> {
    fn new(source: &'a Source<'a>, offsets: &[(usize, usize)]) -> Self {
        let mut ceiling = 0;
        let tokens = offsets
            .iter()
            .enumerate()
            .filter(|&(_, &(a, b))| a < b)
            .map(|(i, &(a, b))| {
                ceiling = ceiling.max(b);
                (i, a, ceiling)
            })
            .collect();
        Self { source, tokens }
    }

    fn project(&self, [a, mut b]: Span) -> Option<[i64; 2]> {
        let &(_, _, last) = self.tokens.last()?;
        if a >= b || b > self.source.len() {
            return None;
        }
        if b > last {
            if !self.source.part([a.max(last), b]).trim().is_empty() {
                return None;
            }
            b = last;
        }
        let first = self.tokens.partition_point(|&(_, _, end)| end <= a);
        let stop = self.tokens.partition_point(|&(_, start, _)| start < b);
        (first < stop).then(|| {
            [
                self.tokens[first].0 as i64,
                self.tokens[stop - 1].0 as i64 + 1,
            ]
        })
    }
}

pub(crate) fn tokenizer(path: &std::path::Path, max_length: usize) -> Result<Tokenizer> {
    truncating(
        Tokenizer::from_file(path).map_err(|e| anyhow!("opening tokenizer: {e}"))?,
        max_length,
    )
}

/// The tokenizer of an export held in memory, truncating like [`tokenizer`].
pub(crate) fn tokenizer_from_bytes(bytes: &[u8], max_length: usize) -> Result<Tokenizer> {
    truncating(
        Tokenizer::from_bytes(bytes).map_err(|e| anyhow!("reading tokenizer: {e}"))?,
        max_length,
    )
}

fn truncating(mut tokenizer: Tokenizer, max_length: usize) -> Result<Tokenizer> {
    tokenizer
        .with_truncation(Some(TruncationParams {
            max_length,
            ..Default::default()
        }))
        .map_err(|e| anyhow!("configuring tokenizer: {e}"))
        .context("invalid tokenizer truncation")?;
    Ok(tokenizer)
}
