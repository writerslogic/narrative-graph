use super::{interrupted, is_vocative, speech_tag_span};
use crate::heuristic::dialogue::quotes::{is_quote_mark, QuoteMap};
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::{lists, LanguagePack};
use crate::text::unique;
use crate::types::DialogueLine;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default)]
pub(super) struct Line {
    spoken: Vec<[usize; 2]>,
    // Keep the first reporting tag's source span for each attributed name.
    speakers: BTreeMap<String, [usize; 2]>,
    listeners: BTreeSet<String>,
    reported: bool,
    /// Narration follows its last words in the same turn, as in “—It is not, Haines said. Wait here.”
    cut: bool,
}

impl Line {
    pub(super) fn attributed(
        &self,
        turn_speaker: Option<&str>,
        other: Option<&str>,
        addresses: &[(String, usize, usize)],
    ) -> DialogueLine {
        let speaker = if self.speakers.is_empty() {
            turn_speaker
        } else {
            unique(self.speakers.keys().map(String::as_str))
        };
        let local = self
            .listeners
            .iter()
            .map(String::as_str)
            .filter(|&n| Some(n) != speaker);
        let listener = if local.clone().next().is_some() {
            unique(local)
        } else if speaker.is_some() && speaker == turn_speaker {
            let mut names = addresses
                .iter()
                .map(|(name, _, _)| name.as_str())
                .filter(|&name| Some(name) != speaker);
            match names.next() {
                Some(first) if names.all(|n| n == first) => Some(first),
                Some(_) => None,
                None => other.filter(|&n| Some(n) != speaker),
            }
        } else {
            None
        };
        DialogueLine {
            speaker: speaker.map(str::to_string),
            listener: listener.map(str::to_string),
            span: [
                self.spoken[0][0],
                self.spoken.last().expect("quoted span")[1],
            ],
            spoken_spans: self.spoken.clone(),
            tag_span: speaker.and_then(|name| self.speakers.get(name)).copied(),
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        }
    }

    fn append(&mut self, line: Self, continuous: bool) {
        if continuous && !self.cut {
            self.spoken.last_mut().expect("open quoted span")[1] = line.spoken[0][1];
        } else {
            self.spoken.extend(line.spoken);
        }
        for (name, tag) in line.speakers {
            self.speakers.entry(name).or_insert(tag);
        }
        self.listeners.extend(line.listeners);
        self.cut = line.cut;
    }
}

pub(super) fn observe(
    lines: &mut Vec<Line>,
    sentence: &str,
    offset: usize,
    mentions: &[EntityCandidate],
    quotes: &QuoteMap,
    open: bool,
    pack: &LanguagePack,
) {
    let ranges = quotes.ranges();
    if ranges.is_empty() {
        if let Some(line) = lines.last_mut().filter(|_| quotes.turn) {
            line.cut = true;
        }
        return;
    }
    let mut fragments = vec![Line::default(); ranges.len()];
    let mut resumes = vec![false; ranges.len()];
    for (index, mention) in mentions.iter().enumerate() {
        if mention.quoted {
            if !mention.pronoun && is_address(sentence, mention, quotes) {
                let upper = ranges.partition_point(|&(start, _)| start <= mention.start);
                if let Some(fragment) = upper.checked_sub(1).filter(|&i| mention.end <= ranges[i].1)
                {
                    fragments[fragment]
                        .listeners
                        .insert(mention.normalized.clone());
                }
            }
            continue;
        }
        // Outside English a tag's pronoun (“dit-il”, “disse ela”) names the speaker, resolved from the
        // narration; English pronoun tags go to the resolver.
        if mention.pronoun && pack.is_english() && !lists(pack.first_person_pronouns, &mention.text)
        {
            continue;
        }
        let Some(mut tag) = speech_tag_span(sentence, [mention.start, mention.end], quotes, pack)
        else {
            continue;
        };
        let recipient = mentions[index + 1..]
            .iter()
            .find(|m| m.start >= tag[1])
            .filter(|m| !m.quoted && !m.pronoun && takes_recipient(sentence, tag, m));
        if let Some(name) = recipient {
            tag[1] = name.end;
        }
        if let Some((fragment, resumed)) = attaches_to(sentence, ranges, tag) {
            fragments[fragment]
                .speakers
                .entry(mention.normalized.clone())
                .or_insert([offset + tag[0], offset + tag[1]]);
            if let Some(name) = recipient {
                fragments[fragment]
                    .listeners
                    .insert(name.normalized.clone());
            }
            if resumed {
                resumes[fragment + 1] = true;
            }
        }
    }
    for (word, start) in super::words(sentence) {
        let end = start + word.len();
        if quotes.inside(start)
            || !(word.eq_ignore_ascii_case("i") || lists(pack.subject_pronouns, word))
        {
            continue;
        }
        if let Some((fragment, _)) = speech_tag_span(sentence, [start, end], quotes, pack)
            .and_then(|tag| attaches_to(sentence, ranges, tag))
        {
            fragments[fragment].reported = true;
        }
    }
    for (i, ((start, end), mut line)) in ranges.iter().copied().zip(fragments).enumerate() {
        let continuous = i == 0 && open;
        let spoken = &sentence[start..end];
        let extends = end == sentence.len() && quotes.open_at_end;
        let previous = start > 0 && i > 0 && sentence[ranges[i - 1].1..start].trim().is_empty();
        let before = &sentence[if i == 0 { 0 } else { ranges[i - 1].1 }..start];
        let introduced = before.trim_end().ends_with([',', ':'])
            && before
                .rsplit(|c: char| !c.is_alphabetic())
                .filter(|word| !word.is_empty())
                .take(4)
                .any(|w| lists(pack.speech_verbs, w));
        if !(continuous
            || extends
            || quotes.turn
            || start == 0
            || previous
            || introduced
            || line.reported
            || resumes[i]
            || !line.speakers.is_empty())
        {
            continue;
        }
        line.spoken.push([offset + start, offset + end]);
        line.cut = quotes.turn && end < sentence.trim_end().len();
        let continues_report = resumes[i] && !line.reported && line.speakers.is_empty();
        if let Some(previous) = lines.last_mut().filter(|_| continuous || continues_report) {
            previous.append(line, continuous);
        } else if spoken
            .chars()
            .any(|c| !c.is_whitespace() && !is_quote_mark(c))
        {
            lines.push(line);
        }
    }
}

/// Verbs whose object is the person addressed: `Anna asked Tom`, `Tom told Anna`.
const OBJECT_VERBS: [&str; 12] = [
    "asked", "asks", "told", "tells", "warned", "warns", "assured", "begged", "reminded", "urged",
    "ordered", "thanked",
];

fn takes_recipient(sentence: &str, tag: [usize; 2], m: &EntityCandidate) -> bool {
    let gap = sentence[tag[1]..m.start].trim();
    if gap.eq_ignore_ascii_case("to") {
        return true;
    }
    let verb = sentence[tag[0]..tag[1]]
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    gap.is_empty()
        && lists(&OBJECT_VERBS, verb)
        && !sentence[m.end..].starts_with(['\u{2019}', '\''])
}

fn is_address(sentence: &str, mention: &EntityCandidate, quotes: &QuoteMap) -> bool {
    let final_address = sentence[..mention.start].trim_end().ends_with(',')
        && sentence[mention.end..].trim_start().starts_with('.');
    (is_vocative(sentence, mention) || final_address) && !interrupted(sentence, mention, quotes)
}

pub(super) fn attaches_to(
    sentence: &str,
    ranges: &[(usize, usize)],
    [start, end]: [usize; 2],
) -> Option<(usize, bool)> {
    let split = ranges.partition_point(|&(_, close)| close <= start);
    let previous = split.checked_sub(1).filter(|&i| {
        sentence[ranges[i].1..start]
            .trim()
            .trim_matches(',')
            .trim()
            .is_empty()
    });
    let next = ranges.get(split).filter(|&&(open, _)| {
        open >= end
            && sentence[end..open]
                .chars()
                .all(|c| c.is_whitespace() || matches!(c, ',' | ':'))
    });
    let previous_comma = previous.is_some_and(|i| {
        sentence[ranges[i].0..ranges[i].1]
            .trim_end_matches(is_quote_mark)
            .trim_end()
            .ends_with(',')
    });
    if previous_comma {
        let resumed = next.is_some_and(|&(open, close)| {
            sentence[end..open].trim() == ","
                && sentence[open..close]
                    .trim_start_matches(is_quote_mark)
                    .trim_start()
                    .starts_with(char::is_lowercase)
        });
        return previous.map(|i| (i, resumed));
    }
    if next.is_some_and(|&(open, _)| matches!(sentence[end..open].trim(), "," | ":")) {
        Some((split, false))
    } else {
        previous
            .map(|i| (i, false))
            .or_else(|| next.map(|_| (split, false)))
    }
}
