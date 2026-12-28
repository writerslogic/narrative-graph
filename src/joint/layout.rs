use std::collections::BTreeSet;

use regex::Regex;

use crate::DialogueLine;

use super::lazy::Lazy;
use super::scene::{includes, Source, Span, REPORTING, WORD};

static DASH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^[ \t]*(?:—|–)[ \t]*([^\r\n]+)").unwrap());
static SINGING: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:sang|sung|singing|sings|chanted|hummed)\b").unwrap());

pub(super) fn recover(
    source: &Source<'_>,
    lines: &mut Vec<DialogueLine>,
    persistent: &mut BTreeSet<Span>,
) {
    for (span, nested) in curly_double(source) {
        if !nested || span[1] - span[0] > 4000 {
            continue;
        }
        let Some(outer) = lines.iter().position(|line| {
            line.span[0] == span[0] && line.span[1] < span[1] && line.spoken_spans.len() == 1
        }) else {
            continue;
        };
        let old = lines[outer].span;
        if lines.iter().any(|line| {
            line.span[0] > old[0]
                && line.span[0] < span[1]
                && (line.span[1] > span[1] || line.spoken_spans.len() > 1)
        }) {
            continue;
        }
        let line = &mut lines[outer];
        line.span = span;
        line.spoken_spans[0] = span;
        lines.retain(|line| line.span[0] <= span[0] || line.span[0] >= span[1]);
        persistent.remove(&old);
        persistent.insert(span);
    }

    for span in single_quotes(source)
        .into_iter()
        .chain(dash_dialogue(source))
    {
        if !overlaps(lines, span) {
            lines.push(DialogueLine {
                speaker: None,
                listener: None,
                span,
                spoken_spans: vec![span],
                tag_span: None,
                supplied: false,
                confidence: None,
                listener_confidence: None,
                possible_speakers: Vec::new(),
            });
            persistent.insert(span);
        }
    }

    let lyrics: BTreeSet<_> = lines
        .iter()
        .filter_map(|line| {
            let [start, end] = line.span;
            let phrase = lyric(source.part(line.span))?;
            let following = source.part([end, (end + 52).min(source.len())]);
            let preceding = source.part([start.saturating_sub(52), start]);
            (SINGING.is_match(following) || SINGING.is_match(preceding)).then_some(phrase)
        })
        .collect();
    for line in lines.iter() {
        if lyric(source.part(line.span)).is_some_and(|phrase| lyrics.contains(phrase)) {
            persistent.insert(line.span);
        }
    }
}

pub(super) fn plausible_supplement(source: &Source<'_>, [a, b]: Span) -> bool {
    let value = source.part([a, b]).trim();
    let body = value.trim_matches(|c: char| c.is_whitespace() || "\"“”‘’«»「」".contains(c));
    if body.ends_with(['?', '!', '…']) {
        return true;
    }
    let head = source.part([a.saturating_sub(125), a]).trim_end();
    let tail = source.part([b, (b + 96).min(source.len())]).trim_start();
    let last = WORD
        .find_iter(head)
        .last()
        .map(|m| m.as_str().to_ascii_lowercase());
    if last
        .as_deref()
        .is_some_and(|word| includes("not called entitled named", word))
    {
        return false;
    }
    let introduction = head.ends_with(':')
        || (head.ends_with(',')
            && WORD
                .find_iter(head)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .take(5)
                .any(|word| includes(REPORTING, &word.as_str().to_ascii_lowercase())));
    if introduction {
        return true;
    }
    let same_sentence = tail.split(['\n', '.', '!', '?']).next().unwrap_or_default();
    let after = WORD.find_iter(same_sentence).take(4).collect::<Vec<_>>();
    let tags = after
        .first()
        .is_some_and(|word| includes(REPORTING, &word.as_str().to_ascii_lowercase()))
        || after
            .last()
            .is_some_and(|word| includes(REPORTING, &word.as_str().to_ascii_lowercase()));
    tags || (a == 0 && body.starts_with(char::is_uppercase) && body.ends_with(['.', ',']))
}

fn lyric(text: &str) -> Option<&str> {
    let content = text.trim_matches(|c: char| c.is_whitespace() || "\"“”".contains(c));
    (content.chars().count() <= 64 && content.ends_with(['!', '?']) && WORD.is_match(content))
        .then_some(content)
}

fn overlaps(lines: &[DialogueLine], [a, b]: Span) -> bool {
    lines
        .iter()
        .any(|line| line.spoken_spans.iter().any(|&[c, d]| c < b && a < d))
}

fn curly_double(source: &Source<'_>) -> Vec<(Span, bool)> {
    let mut pairs = Vec::new();
    let mut first = None;
    let mut depth = 0usize;
    let mut nested = false;
    for (index, mark) in source.part([0, source.len()]).chars().enumerate() {
        match mark {
            '“' | '„' => {
                if let Some(start) = first {
                    if index - start > 4000 {
                        first = Some(index);
                        depth = 1;
                        nested = false;
                    } else {
                        let before = source.part([start, index]);
                        let para = before.rsplit_once('\n').is_some_and(|(head, tail)| {
                            tail.trim().is_empty()
                                && head.trim_end_matches(['\t', ' ', '\r']).ends_with('\n')
                        });
                        nested = true;
                        if !para {
                            depth += 1;
                        }
                    }
                } else {
                    first = Some(index);
                    depth = 1;
                    nested = false;
                }
            }
            '”' if depth != 0 => {
                depth -= 1;
                if depth == 0 {
                    pairs.push(([first.take().unwrap(), index + 1], nested));
                }
            }
            _ => {}
        }
    }
    pairs
}

fn single_quotes(source: &Source<'_>) -> Vec<Span> {
    let text = source.part([0, source.len()]);
    let chars: Vec<_> = text.chars().collect();
    let mut spans = Vec::new();
    let mut open = None;
    for (at, &mark) in chars.iter().enumerate() {
        if open.is_some_and(|start| at - start > 380) {
            open = None;
        }
        if mark != '\''
            || (at + 1 < chars.len()
                && chars[at + 1].is_alphanumeric()
                && at > 0
                && chars[at - 1].is_alphanumeric())
        {
            continue;
        }
        if let Some(start) = open {
            let body = source.part([start + 1, at]).trim();
            if !body.contains("\n\n")
                && body.ends_with(['!', '?', '.', ','])
                && body.chars().any(char::is_alphabetic)
                && nearby_tag(source, [start, at + 1])
            {
                spans.push([start, at + 1]);
            }
            open = None;
        } else if at > 0
            && !chars[at - 1].is_alphanumeric()
            && source
                .part([at + 1, (at + 12).min(chars.len())])
                .trim_start()
                .starts_with(char::is_uppercase)
        {
            open = Some(at);
        }
    }
    spans
}

fn nearby_tag(source: &Source<'_>, [a, b]: Span) -> bool {
    [
        source.part([a.saturating_sub(45), a]),
        source.part([b, (b + 45).min(source.len())]),
    ]
    .into_iter()
    .any(|region| {
        !region.contains("\n\n")
            && WORD
                .find_iter(region)
                .any(|word| includes(REPORTING, &word.as_str().to_ascii_lowercase()))
    })
}

fn dash_dialogue(source: &Source<'_>) -> Vec<Span> {
    let text = source.part([0, source.len()]);
    let mut spans = Vec::new();
    for m in DASH.captures_iter(text) {
        let line = m.get(0).unwrap();
        let body = m.get(1).unwrap();
        let dialogue = body.as_str().trim();
        if !dialogue.starts_with(char::is_uppercase)
            || !dialogue.ends_with(['.', '?', '!', '…'])
            || WORD.find_iter(dialogue).take(2).count() < 2
            || dialogue.contains(['“', '”', '"'])
        {
            continue;
        }
        if let Ok(span) = source.span([line.start(), body.end()]) {
            spans.push(span);
        }
    }
    if spans.len() < 2 && !spans.first().is_some_and(|&span| nearby_tag(source, span)) {
        spans.clear();
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(text: &str) -> Source<'_> {
        Source::new(text)
    }

    #[test]
    fn restores_the_outer_quote_with_an_embedded_title() {
        let text = "Nora said, “I read the “Mail,” every morning.”\n“Me too,” Dev said.";
        let source = scan(text);
        let pairs = curly_double(&source);
        assert_eq!(
            source.part(pairs[0].0),
            "“I read the “Mail,” every morning.”"
        );
        assert!(pairs[0].1);
        let a = pairs[0].0[0];
        let partial = [a, a + 11];
        let mut lines = vec![DialogueLine {
            span: partial,
            spoken_spans: vec![partial],
            tag_span: None,
            speaker: Some("nora".into()),
            listener: None,
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        }];
        let mut persistent = BTreeSet::from([partial]);
        recover(&source, &mut lines, &mut persistent);
        assert_eq!(lines[0].span, pairs[0].0);
        assert_eq!(lines[0].speaker.as_deref(), Some("nora"));
        assert_eq!(persistent, BTreeSet::from([pairs[0].0]));
    }

    #[test]
    fn distinguishes_speech_marks_and_apostrophes() {
        let source = scan("Nora said, 'We're ready.' O'Reilly didn't go.");
        assert_eq!(
            single_quotes(&source)
                .iter()
                .map(|&s| source.part(s))
                .collect::<Vec<_>>(),
            ["'We're ready.'"]
        );
    }

    #[test]
    fn admits_dash_conversation_with_repeated_structure() {
        let source = scan("They hurried.\n— Are you ready?\n— Of course I am.\n— End");
        assert_eq!(dash_dialogue(&source).len(), 2);
        assert!(dash_dialogue(&scan("— An unrelated note.")).is_empty());
    }

    #[test]
    fn supplemental_detector_requires_speech_context_for_a_short_quoted_label() {
        let text = "The committee called the desk “the board.” It voted. Ava replied, “we can.”";
        let source = scan(text);
        let label = text.find('“').unwrap();
        let label_end = text.find('”').unwrap() + '”'.len_utf8();
        let speech = text.rfind('“').unwrap();
        let first = source.span([label, label_end]).unwrap();
        let second = source.span([speech, text.len()]).unwrap();
        assert!(!plausible_supplement(&source, first));
        assert!(plausible_supplement(&source, second));
    }
}
