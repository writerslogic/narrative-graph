use super::{speech, Identity, People};
use crate::heuristic::dialogue::quotes::{has_paired_quote_marks, is_quote_mark};
use crate::heuristic::dialogue::{resumes, QuoteMerging, REPORTING_GAP_BYTES};
use crate::heuristic::entities::coreference::Document;
use crate::heuristic::pack::{among, lists, ENGLISH};
use crate::text::{ceil_char_boundary, marked_paragraphs, paragraph_break};
use crate::DialogueLine;

const MAX_GROUP_PARTS: usize = 4;

struct Proposal {
    line: DialogueLine,
    keep: bool,
    excluded: bool,
    report_after: Option<speech::Report>,
}

#[derive(Clone, Copy)]
struct Seam {
    report: Option<speech::Report>,
    strength: usize,
}

#[derive(Clone, Copy, Default)]
struct Step {
    score: usize,
    take: usize,
}

pub(super) fn recover(
    text: &str,
    document: &Document<'_>,
    people: &People<'_>,
    lines: Vec<DialogueLine>,
) -> Vec<DialogueLine> {
    let marked = &*marked_paragraphs(text);
    let raw = fragments(marked, document);
    let mut proposals = Vec::with_capacity(lines.len());
    let mut next_original = 0;
    let mut last_end = 0;
    for span in raw {
        while lines
            .get(next_original)
            .is_some_and(|line| line.span[1] <= span[0])
        {
            next_original += 1;
        }
        if span[0] < last_end
            || lines
                .get(next_original)
                .is_some_and(|line| line.span[0] < span[1])
        {
            continue;
        }
        last_end = span[1];
        proposals.push(Proposal {
            line: DialogueLine {
                speaker: None,
                listener: None,
                span,
                spoken_spans: vec![span],
                tag_span: None,
                supplied: false,
                confidence: None,
                listener_confidence: None,
                possible_speakers: Vec::new(),
            },
            keep: false,
            excluded: false,
            report_after: None,
        });
    }
    proposals.extend(lines.into_iter().map(|line| Proposal {
        line,
        keep: true,
        excluded: false,
        report_after: None,
    }));
    proposals.sort_unstable_by_key(|proposal| proposal.line.span);
    for i in 0..proposals.len() {
        let line = &proposals[i].line;
        let [a, b] = line.span;
        let previous = i
            .checked_sub(1)
            .map_or(0, |j| proposals[j].line.span[1].min(a));
        let next = proposals.get(i + 1).map(|proposal| &proposal.line);
        let after = next.map_or(text.len(), |line| line.span[0].max(b));
        let content = speech::quote_content(&text[a..b]);
        let report = content
            .ends_with([',', '.', '!', '?', '…', '—'])
            .then(|| speech::report_after(text, people, line, next, b, after))
            .flatten()
            .or_else(|| {
                speech::report_before(text, people, previous, a)
                    .filter(|cue| matches!(text[cue.span[1]..a].trim(), "," | ":"))
            });
        let proposal = &mut proposals[i];
        let near_end = after.min(boundary_before(text, b.saturating_add(REPORTING_GAP_BYTES)));
        let near_start = previous.max(ceil_char_boundary(
            text,
            a.saturating_sub(REPORTING_GAP_BYTES),
        ));
        let following = &text[b..near_end];
        let preceding = &marked[near_start..a];
        let anchored = proposal.line.tag_span.is_some() || report.is_some_and(|cue| cue.named);
        proposal.excluded = silent_tag(following)
            || !anchored
                && previous == near_start
                && !paragraph_break(preceding)
                && silent_tag(preceding)
            || non_speech(marked, [a, b], anchored);
        if proposal.excluded {
            proposal.keep = false;
            continue;
        }
        proposal.report_after = report.filter(|cue| cue.span[0] >= b);
        if let Some(cue) = report.filter(|_| !proposal.keep) {
            proposal.keep = true;
            attach(people, &mut proposal.line, cue);
        }
        proposal.keep = proposal.keep || introduced(&marked[near_start..a], content);
    }
    proposals.dedup_by(|next, previous| {
        let same = !previous.excluded
            && !next.excluded
            && paragraph_continuation(text, &previous.line, &next.line)
            && !owner(people, &previous.line)
                .zip(owner(people, &next.line))
                .is_some_and(|(a, b)| a != b);
        if same {
            append(&mut previous.line, &mut next.line);
            previous.keep |= next.keep;
            previous.report_after = next.report_after;
        }
        same
    });
    let seams: Vec<_> = proposals
        .windows(2)
        .map(|pair| {
            let [left, right] = [&pair[0], &pair[1]];
            if left.excluded
                || right.excluded
                || answered(text, &left.line, &right.line)
                || left
                    .report_after
                    .zip(right.report_after)
                    .is_some_and(|(first, second)| independently_reported(text, first, second))
            {
                return None;
            }
            seam(marked, people, &left.line, &right.line).or_else(|| {
                (left.keep
                    && right.keep
                    && resumes(
                        marked,
                        &left.line,
                        &right.line,
                        &ENGLISH,
                        QuoteMerging::Continuation,
                    ))
                .then_some(Seam {
                    report: None,
                    strength: 1,
                })
            })
        })
        .collect();
    let mut steps = Vec::with_capacity(proposals.len() + 1);
    steps.push(Step::default());
    for (i, last) in proposals.iter().enumerate() {
        let mut score = usize::from(last.keep);
        let mut best = Step {
            score: steps[i].score + score,
            take: score,
        };
        let mut identity = owner(people, &last.line);
        let mut kept = last.keep;
        for j in (i.saturating_sub(MAX_GROUP_PARTS - 1)..i).rev() {
            let Some(seam) = seams[j] else { break };
            let other = owner(people, &proposals[j].line);
            let speaker = seam
                .report
                .filter(|cue| cue.named)
                .and_then(|cue| cue.identity);
            if [speaker, other]
                .into_iter()
                .flatten()
                .any(|id| identity.is_some_and(|known| known != id))
                || speaker.zip(other).is_some_and(|(id, other)| id != other)
            {
                break;
            }
            identity = identity.or(speaker).or(other);
            kept |= proposals[j].keep;
            score += usize::from(proposals[j].keep) + seam.strength;
            let total = steps[j].score + score;
            if total > best.score && (kept || identity.is_some()) {
                best = Step {
                    score: total,
                    take: i - j + 1,
                };
            }
        }
        steps.push(best);
    }
    let mut output = Vec::new();
    let mut end = proposals.len();
    while end > 0 {
        let take = steps[end].take;
        if take == 0 {
            proposals.pop();
            end -= 1;
            continue;
        }
        let start = end - take;
        let mut parts = proposals.drain(start..end);
        let Some(Proposal { mut line, .. }) = parts.next() else {
            break;
        };
        for (j, Proposal { line: mut next, .. }) in (start..).zip(parts) {
            if line.tag_span.is_none() && next.tag_span.is_none() {
                if let Some(cue) = seams[j].and_then(|seam| seam.report) {
                    attach(people, &mut line, cue);
                }
            }
            append(&mut line, &mut next);
        }
        output.push(line);
        end = start;
    }
    output.reverse();
    output
}

fn append(line: &mut DialogueLine, next: &mut DialogueLine) {
    if line.tag_span.is_none() && next.tag_span.is_some() {
        line.speaker = next.speaker.take();
        line.tag_span = next.tag_span;
    }
    if line.listener.is_none() {
        line.listener = next.listener.take();
    }
    line.span[1] = next.span[1];
    line.spoken_spans.append(&mut next.spoken_spans);
}

fn paragraph_continuation(text: &str, left: &DialogueLine, right: &DialogueLine) -> bool {
    let &[a, end] = left.spoken_spans.last().expect("quoted fragment");
    let &[start, b] = right.spoken_spans.first().expect("quoted fragment");
    let Some(gap) = text.get(end..start) else {
        return false;
    };
    if gap.len() > REPORTING_GAP_BYTES || !gap.contains('\n') || !gap.trim().is_empty() {
        return false;
    }
    let fragment = &text[a..end];
    fragment.starts_with(['"', '“', '„', '«', '「'])
        && fragment.chars().next() == text[start..b].chars().next()
        && !has_paired_quote_marks(fragment)
}

/// Whether the narration between two quotations reports the second one alone, the first being a
/// finished utterance that its own clause already introduced:
/// `When Pooh asked, “How?” Robin said, “In the usual way.”`
fn answered(text: &str, left: &DialogueLine, right: &DialogueLine) -> bool {
    let introduced = left.tag_span.is_some_and(|tag| tag[1] <= left.span[0]);
    let finished =
        speech::quote_content(&text[left.span[0]..left.span[1]]).ends_with(['?', '!', '.']);
    let gap = text.get(left.span[1]..right.span[0]).unwrap_or_default();
    introduced && finished && gap.trim_end().ends_with([',', ':'])
}

fn independently_reported(text: &str, first: speech::Report, second: speech::Report) -> bool {
    if first.named
        && second.named
        && first
            .identity
            .zip(second.identity)
            .is_some_and(|(a, b)| a != b)
    {
        return true;
    }
    if let (Some([a, b]), Some([c, d])) = (first.pronoun, second.pronoun) {
        if !text[a..b].eq_ignore_ascii_case(&text[c..d]) {
            return true;
        }
    }
    text[second.span[0]..second.span[1]]
        .split_whitespace()
        .any(|word| {
            among(
                &["replied", "replies", "answered", "answers", "retorted"],
                word,
            )
        })
}

fn owner(people: &People<'_>, line: &DialogueLine) -> Option<Identity> {
    line.tag_span?;
    people.speaker(line.speaker.as_deref()?)
}

fn attach(people: &People<'_>, line: &mut DialogueLine, cue: speech::Report) {
    if let Some(id) = cue.identity.filter(|_| cue.named) {
        line.speaker = Some(people.id(id).to_string());
        line.tag_span = Some(cue.span);
    }
}

fn seam(
    text: &str,
    people: &People<'_>,
    left: &DialogueLine,
    right: &DialogueLine,
) -> Option<Seam> {
    let &[a, end] = left.spoken_spans.last()?;
    let &[start, b] = right.spoken_spans.first()?;
    let gap = text.get(end..start)?;
    if gap.len() > REPORTING_GAP_BYTES || gap.chars().any(|c| is_quote_mark(c) || c == '‘') {
        return None;
    }
    let left_spoken = &text[a..end];
    let right_spoken = &text[start..b];
    if left_spoken.chars().next() != right_spoken.chars().next() {
        return None;
    }
    if paragraph_break(gap) {
        return None;
    }
    let initial_dash =
        gap.trim_start().starts_with(['—', '–']) || gap.trim_start().starts_with("--");
    let gap_end = gap.trim_end();
    let final_dash = gap_end.ends_with(['—', '–']) || gap_end.ends_with("--");
    if initial_dash && final_dash {
        return Some(Seam {
            report: None,
            strength: 3,
        });
    }
    let left_content = speech::quote_content(left_spoken);
    let right_content = speech::quote_content(right_spoken);
    let finished = left_content.ends_with(['?', '!', '.']) && !left_content.ends_with("...");
    let pause = left_content.ends_with([',', '—', '…'])
        || left_content.ends_with("...")
        || initial_dash
        || !finished && gap.trim_start().starts_with(',');
    let lower = right_content.starts_with(char::is_lowercase);
    let framed = final_dash || gap_end.ends_with([',', ';']);
    if gap_end.ends_with('.') && gap[gap_end.len()..].contains('\n') && !lower {
        return None;
    }
    if gap.trim().is_empty() && (pause || lower) {
        return Some(Seam {
            report: None,
            strength: 1,
        });
    }
    let cue = speech::report(text, people, end, start, true, false)
        .filter(|cue| cue.named || cue.pronoun.is_some());
    let answer = |lead: &str| {
        right_content
            .get(..lead.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(lead))
            && (right_content.len() == lead.len()
                || right_content[lead.len()..].starts_with(|c: char| !c.is_alphabetic()))
    };
    if left_content.ends_with('?')
        && gap_end.ends_with('.')
        && ["yes", "no", "please do", "of course"]
            .into_iter()
            .any(answer)
        && !cue.is_some_and(|cue| cue.resume)
    {
        return None;
    }
    let compact = !gap
        .trim_end_matches(['.', ' ', '\t', '\n'])
        .contains(['.', '!', '?'])
        && gap.split_whitespace().take(20).count() < 20;
    let incomplete = left_content.ends_with(char::is_alphabetic) || left_content.ends_with('_');
    if compact
        && (framed && (pause || left_content.ends_with(['!', '?']))
            || lower && !gap_end.ends_with('.') && (incomplete || pause && cue.is_some()))
    {
        return Some(Seam {
            report: cue,
            strength: 3,
        });
    }
    if !(pause || (framed || gap_end.ends_with('.')) && finished) {
        return None;
    }
    let cue = cue?;
    let tag_end = [left.tag_span, right.tag_span]
        .into_iter()
        .flatten()
        .find(|span| {
            end <= span[0] && span[0] <= cue.span[0] && cue.span[1] <= span[1] && span[1] <= start
        })
        .map_or(cue.span[1], |span| span[1]);
    let following = text[tag_end..start].trim_start();
    if finished && gap_end.ends_with('.') && !lower && !cue.resume && !following.starts_with(',') {
        return None;
    }
    let tail = following
        .trim()
        .trim_end_matches([',', ';', ':', '.'])
        .trim();
    if !(tail.is_empty()
        || tail.ends_with("ly") && tail.chars().all(char::is_alphabetic)
        || compact
            && gap_end.ends_with('.')
            && (tail.split_whitespace().count() < 9
                || following.starts_with(',')
                    && speech::report(text, people, tag_end, start, false, false).is_none()))
    {
        return None;
    }
    let separate_right = right.tag_span.is_some_and(|span| span[0] >= right.span[1]);
    let separate_left = left.tag_span.is_some_and(|span| span[1] <= left.span[0]);
    if (separate_right || separate_left) && !(framed && (lower || pause)) {
        return None;
    }
    let strength = if framed || lower {
        3
    } else if gap_end.ends_with('.') && (pause || finished) {
        1
    } else {
        return None;
    };
    Some(Seam {
        report: Some(cue),
        strength,
    })
}

fn fragments(text: &str, document: &Document<'_>) -> Vec<[usize; 2]> {
    let mut ranges = Vec::new();
    let mut open = None;
    for sentence in &document.sentences {
        if !sentence.opened {
            open = None;
        }
        for (i, &(start, end)) in sentence.quotes.ranges().iter().enumerate() {
            let start = if i == 0 {
                open.take().unwrap_or(sentence.start + start)
            } else {
                sentence.start + start
            };
            if end == sentence.text.len() && sentence.quotes.open_at_end {
                open = Some(start);
            } else {
                ranges.push([start, sentence.start + end]);
            }
        }
    }
    ranges.extend(speech::paired_single_quotes(text, true));
    ranges.retain(|&[a, b]| {
        let raw = &text[a..b];
        has_paired_quote_marks(raw)
            && raw.len() <= 12_000
            && !paragraph_break(raw)
            && speech::quote_content(raw).chars().any(char::is_alphabetic)
    });
    ranges.sort_unstable_by_key(|&[a, b]| (a, std::cmp::Reverse(b)));
    ranges
}

fn boundary_before(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Nouns and verbs whose quotation is read, sung or thought rather than spoken.
const UNSPOKEN_LEADS: [&str; 32] = [
    "illustration",
    "sign",
    "signed",
    "register",
    "reads",
    "read",
    "inscription",
    "inscribed",
    "telegram",
    "letter",
    "note",
    "headline",
    "placard",
    "printed",
    "wrote",
    "written",
    "memoranda",
    "song",
    "title",
    "thought",
    "think",
    "thinking",
    "meant",
    "entitled",
    "expression",
    "sang",
    "singing",
    "ditty",
    "verse",
    "lines",
    "epitaph",
    "writing",
];

/// Words that announce speech without a reporting clause: `a chorus of “Ong, ong,” followed`.
const VOICED_LEADS: [&str; 26] = [
    "said",
    "say",
    "saying",
    "told",
    "uttered",
    "announced",
    "declared",
    "spoke",
    "murmured",
    "whispered",
    "muttered",
    "repeated",
    "repeating",
    "replied",
    "answered",
    "answer",
    "heard",
    "cry",
    "cries",
    "cried",
    "shout",
    "shouts",
    "shouted",
    "voice",
    "chorus",
    "exclamation",
];

/// Whether narration leads into a quotation that no reporting clause was read for: a whole
/// utterance that opens a paragraph, follows a pause (`a voice chanted out of the dusk: “Why?”`) or
/// comes after a word that announces speech, or words that directly follow a verb of speaking
/// (`Laura had to say “yes”`).
fn introduced(before: &str, content: &str) -> bool {
    let lead = before.trim_end();
    let mut words = lead
        .rsplit(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty());
    if words
        .clone()
        .take(4)
        .any(|word| lists(&UNSPOKEN_LEADS, word))
    {
        return false;
    }
    let capital = content
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .starts_with(|c: char| c.is_uppercase() || c.is_numeric());
    let content = content.trim_end_matches('_');
    let finished = content.ends_with(['.', '!', '?', '…', '—', '-']);
    let paused = finished || content.ends_with(',');
    let whole = capital || content.split_whitespace().nth(2).is_some();
    if lead.ends_with([',', ':', ';', '—', '–', ')']) || lead.ends_with("--") {
        return paused && whole;
    }
    if paragraph_break(&before[lead.len()..]) || heading(lead) {
        return paused && capital;
    }
    if !lead.ends_with(char::is_alphabetic) {
        return false;
    }
    let voiced = paused
        && content.split_whitespace().nth(2).is_some()
        && words.clone().take(5).any(|word| lists(&VOICED_LEADS, word))
        && !words
            .clone()
            .next()
            .is_some_and(|word| among(&["the", "a", "an", "of", "as", "called", "or"], word));
    let verb = words.find(|word| !word.ends_with("ly") && *word != "out");
    voiced
        || verb.is_some_and(|word| {
            lists(ENGLISH.speech_verbs, word)
                && if among(&["called", "call", "calls"], word) {
                    content.ends_with(['!', '?'])
                } else {
                    capital && finished || content.split_whitespace().nth(3).is_none()
                }
        })
}

/// Whether the line before a quotation is a heading that runs into it: `CHAPTER I “TOM!”`.
fn heading(lead: &str) -> bool {
    let line = lead.rsplit('\n').next().unwrap_or(lead);
    line.chars().filter(|c| c.is_uppercase()).nth(2).is_some() && !line.contains(char::is_lowercase)
}

fn silent_tag(tail: &str) -> bool {
    let clause = tail.trim_start_matches([',', ';', ' ', '\t']);
    if clause.starts_with('\n') {
        return false;
    }
    let mut words = clause
        .split(['.', '!', '?', '\n'])
        .next()
        .unwrap_or_default()
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .take(12);
    let mut captured = [""; 12];
    for (slot, word) in captured.iter_mut().zip(&mut words) {
        *slot = word;
    }
    let one_of = |word: &str, options: &[&str]| lists(options, word);
    if captured.iter().any(|word| one_of(word, &["aloud", "loud"])) {
        return false;
    }
    let mental = |word| one_of(word, &["thought", "reflected", "pondered", "planned"]);
    if captured[0].starts_with(char::is_lowercase) && mental(captured[0]) || mental(captured[1]) {
        return true;
    }
    captured.windows(3).take(3).any(|words| {
        one_of(words[0], &["said", "says"])
            && words[1].eq_ignore_ascii_case("to")
            && one_of(words[2], &["himself", "herself", "myself", "themselves"])
    })
}

fn non_speech(text: &str, [start, end]: [usize; 2], anchored: bool) -> bool {
    let content = speech::quote_content(&text[start..end]);
    let raw = &text[start..end];
    let body = raw
        .chars()
        .next()
        .map_or(raw, |mark| &raw[mark.len_utf8()..]);
    let leading = &body[..body.len() - body.trim_start().len()];
    if !anchored && paragraph_break(leading) {
        return true;
    }
    let before = ceil_char_boundary(text, start.saturating_sub(REPORTING_GAP_BYTES));
    let prefix = &text[before..start];
    if content.starts_with(char::is_lowercase)
        && prefix.ends_with([' ', '\t'])
        && prefix
            .split_whitespace()
            .next_back()
            .is_some_and(|word| among(&["had", "has", "have"], word))
    {
        return true;
    }
    if anchored {
        return false;
    }
    if !content.ends_with([',', '!', '?', '.', '…', '—']) {
        let after = boundary_before(text, end.saturating_add(REPORTING_GAP_BYTES));
        let mut following = text[end..after].split_whitespace();
        let copula = following.next().unwrap_or("");
        let article = following.next().unwrap_or("");
        let noun = following
            .next()
            .unwrap_or("")
            .trim_end_matches(|c: char| !c.is_alphabetic());
        if ["is", "was"].contains(&copula)
            && ["a", "an", "the", "her", "his", "my", "our", "their", "its"].contains(&article)
            && [
                "word",
                "term",
                "expression",
                "phrase",
                "title",
                "caption",
                "label",
                "motto",
                "password",
                "book",
                "novel",
                "story",
                "poem",
                "song",
                "film",
                "painting",
            ]
            .contains(&noun)
        {
            return true;
        }
    }
    if content.split_whitespace().take(15).count() > 14 {
        return false;
    }
    if prefix.trim_end().ends_with(['.', '!', '?']) {
        return false;
    }
    let mut left = prefix
        .rsplit(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty());
    let Some(term) = left.next() else {
        return false;
    };
    let Some(article) = left.next() else {
        return false;
    };
    article.eq_ignore_ascii_case("the")
        && among(
            &[
                "word",
                "term",
                "expression",
                "phrase",
                "title",
                "caption",
                "label",
                "motto",
                "password",
            ],
            term,
        )
}

#[cfg(test)]
mod tests {
    use crate::heuristic::{
        analyze_document_with_hypotheses, analyze_document_with_resolution, QuoteMerging,
        Resolution,
    };
    use crate::{CastMember, DialogueLine, Options};

    fn lines(text: &str, merging: QuoteMerging) -> Vec<DialogueLine> {
        analyze_document_with_resolution(text, &Options::default(), Resolution::Tracker, merging)
            .expect("synthetic document")
            .dialogue
            .lines
    }

    #[test]
    fn an_independently_reported_fragment_retains_its_own_source() {
        for reporter in ["Nora", "she"] {
            let text = format!("“I need help,” Nora said, “so do I,” {reporter} replied.");
            let lines = lines(&text, QuoteMerging::Reconstructed);
            let actual: Vec<_> = lines
                .iter()
                .map(|line| &text[line.span[0]..line.span[1]])
                .collect();
            assert_eq!(actual, ["“I need help,”", "“so do I,”"]);
        }
    }

    #[test]
    fn reporting_supports_a_single_quoted_utterance_without_a_known_speaker() {
        for (open, close) in [('‘', '’'), ('\'', '\'')] {
            let spoken = format!("{open}I can't carry James{close} bags,{close}");
            let text = format!("{open}Red River{close} was her novel. The label read {open}fragile{close}.\n\n{spoken} she said.");
            let output = lines(&text, QuoteMerging::Reconstructed);
            let [line] = output.as_slice() else {
                panic!("{output:?}")
            };
            assert_eq!(&text[line.span[0]..line.span[1]], spoken);
            assert!(line.tag_span.is_none());
        }
        let text = "“Red River” was her novel.\n\n“Safe” was a word she hated.\n\n“Are we safe?”";
        let output = lines(text, QuoteMerging::Reconstructed);
        let [line] = output.as_slice() else {
            panic!("{output:?}")
        };
        assert_eq!(&text[line.span[0]..line.span[1]], "“Are we safe?”");
    }

    #[test]
    fn restores_an_omitted_utf8_fragment_and_preserves_the_report_span() {
        let text = "“Résumé,” Nora said softly. “à demain.”";
        let original = lines(text, QuoteMerging::Continuation);
        assert!(!original.iter().any(|line| line.span[1] == text.len()));

        let lines = lines(text, QuoteMerging::Reconstructed);
        let [line] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        let pieces: Vec<_> = line
            .spoken_spans
            .iter()
            .map(|&[a, b]| &text[a..b])
            .collect();
        assert_eq!(pieces, ["“Résumé,”", "“à demain.”"]);
        assert_eq!(line.speaker.as_deref(), Some("nora"));
        let [a, b] = line.tag_span.expect("source attribution");
        assert_eq!(&text[a..b], "Nora said");
    }

    #[test]
    fn a_framed_narrative_action_can_interrupt_the_same_sentence() {
        let text = "“Éva,” the traveller straightened her coat, “would know.”";
        let lines = lines(text, QuoteMerging::Reconstructed);
        let [line] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        assert_eq!(
            line.spoken_spans
                .iter()
                .map(|&[a, b]| &text[a..b])
                .collect::<Vec<_>>(),
            ["“Éva,”", "“would know.”"]
        );
        assert!(line.tag_span.is_none());
    }

    #[test]
    fn a_unique_described_reporter_supplies_a_speaker_candidate() {
        let text = "“The latch broke,” the old sailor replied.";
        let lines = lines(text, QuoteMerging::Reconstructed);
        let [line] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        assert_eq!(line.speaker.as_deref(), Some("the old sailor"));
        let [a, b] = line.tag_span.expect("source attribution");
        assert_eq!(&text[a..b], "the old sailor replied");

        let repeated = "The old sailor left.\n\n“The latch broke,” the old sailor replied.";
        assert!(self::lines(repeated, QuoteMerging::Reconstructed)
            .iter()
            .all(|line| line.speaker.as_deref() == Some("the old sailor")));
    }

    #[test]
    fn distinguishes_self_directed_thought_from_audible_speech() {
        let text =
            "“I must go,” she said to herself. “No one will miss me.”\n\n“Stay,” Nora said aloud.";
        let lines = lines(text, QuoteMerging::Reconstructed);
        let [line] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        let [a, b] = line.span;
        assert_eq!(&text[a..b], "“Stay,”");
        assert_eq!(line.speaker.as_deref(), Some("nora"));
        for text in [
            "“Wait here,” Dev said to himself aloud.",
            "“Wait here,” Dev murmured to himself.",
        ] {
            assert_eq!(self::lines(text, QuoteMerging::Reconstructed).len(), 1);
        }
    }

    #[test]
    fn reads_double_dashes_as_interruption_punctuation() {
        let text =
            "“I was waiting,” Éva said--“just outside”--she tapped the wall--“by the window.”";
        let lines = lines(text, QuoteMerging::Reconstructed);
        let [line] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        assert_eq!(
            line.spoken_spans
                .iter()
                .map(|&[a, b]| &text[a..b])
                .collect::<Vec<_>>(),
            ["“I was waiting,”", "“just outside”", "“by the window.”"]
        );
        assert_eq!(line.speaker.as_deref(), Some("éva"));
    }

    #[test]
    fn repeated_openers_continue_unclosed_paragraph_speech() {
        let text = "Nora said: “We waited a long time.\n\n“Then the río flooded.”";
        let lines = lines(text, QuoteMerging::Reconstructed);
        let [line] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        let pieces: Vec<_> = line
            .spoken_spans
            .iter()
            .map(|&[a, b]| &text[a..b])
            .collect();
        assert_eq!(
            pieces,
            ["“We waited a long time.", "“Then the río flooded.”"]
        );
        assert_eq!(line.speaker.as_deref(), Some("nora"));
    }

    #[test]
    fn plain_single_quotes_give_the_same_turns_as_double_ones() {
        let double = "“I have the key,” said Nora.\n\n“Then open the door, Tom's waiting.”\n\n“Not yet!” Nora whispered. “Listen.”\n\n“To what?” asked Tom.\n";
        let single = double.replace(['“', '”'], "'");
        let turns = |text: &str| -> Vec<_> {
            lines(text, QuoteMerging::Reconstructed)
                .into_iter()
                .map(|line| (line.spoken_spans.len(), line.speaker))
                .collect()
        };
        assert_eq!(turns(double).len(), 5);
        assert_eq!(turns(&single), turns(double));
    }

    #[test]
    fn a_straight_single_quote_keeps_its_attribution_on_the_predicate() {
        let text = "Nora said: 'I carried the box.' She waited.";
        let doc = crate::analyze_document(text, &Options::default()).unwrap();
        let [line] = doc.dialogue.lines.as_slice() else {
            panic!("{:?}", doc.dialogue.lines)
        };
        assert_eq!(line.speaker.as_deref(), Some("nora"));
        let predicate = doc
            .propositions
            .iter()
            .find(|p| &text[p.predicate[0]..p.predicate[1]] == "carried")
            .unwrap();
        assert_eq!(predicate.speaker.as_deref(), Some("nora"));
        assert_eq!(predicate.utterance, Some(line.span));
    }

    #[test]
    fn a_repeated_paragraph_opener_is_supported_beyond_the_interruption_window() {
        for count in [
            super::MAX_GROUP_PARTS - 1,
            super::MAX_GROUP_PARTS,
            super::MAX_GROUP_PARTS + 1,
        ] {
            for gap in ["\n", "\r\n\r\n"] {
                let mut paragraphs = vec!["“We waited."; count - 1];
                paragraphs.push("“Then we left.”");
                let text = format!("Nora said: {}", paragraphs.join(gap));
                let result = lines(&text, QuoteMerging::Reconstructed);
                let [line] = result.as_slice() else {
                    panic!("{result:?}")
                };
                let spoken: Vec<_> = line
                    .spoken_spans
                    .iter()
                    .map(|&[a, b]| &text[a..b])
                    .collect();
                assert_eq!(spoken, paragraphs);
                assert_eq!(line.speaker.as_deref(), Some("nora"));
            }
        }
    }

    #[test]
    fn a_separate_report_keeps_a_new_speaker_distinct() {
        let text = "“Wait,” Nora said, “Go!” Dev demanded.";
        let lines = lines(text, QuoteMerging::Reconstructed);
        let [first, second] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        assert_eq!(first.speaker.as_deref(), Some("nora"));
        assert_eq!(second.speaker.as_deref(), Some("dev"));
        assert_eq!(first.spoken_spans.len(), 1);
        assert_eq!(second.spoken_spans.len(), 1);
    }

    #[test]
    fn the_guard_allows_a_new_named_reporting_clause() {
        let text = "Nora waited. “Go,” Dev said.";
        let lines = lines(text, QuoteMerging::Guarded);
        let [line] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        assert_eq!(line.speaker.as_deref(), Some("dev"));
        let [a, b] = line.tag_span.expect("new source attribution");
        assert_eq!(&text[a..b], "Dev said");
    }

    #[test]
    fn additional_grounded_people_reach_the_decoder() {
        let names = [
            "Ada", "Bram", "Cleo", "Dev", "Elena", "Faye", "Gita", "Hugo", "Ida", "Joan", "Kira",
            "Lina", "Marco", "Nora", "Omar", "Pia", "Quinn", "Rina",
        ];
        let mut text = String::new();
        let mut options = Options::default();
        for name in names {
            text.push_str(name);
            text.push_str(" waited by the wall. ");
            options.cast.push(CastMember {
                id: name.to_ascii_lowercase(),
                aliases: vec![name.to_string()],
            });
        }
        text.push_str("“It is too late.”");
        let count = |mode| {
            let (_, trace) =
                analyze_document_with_hypotheses(&text, &options, Resolution::Tracker, mode)
                    .expect("synthetic document");
            let [quote] = trace.quotes.as_slice() else {
                panic!("expected one quote, got {}", trace.quotes.len())
            };
            quote
                .candidates
                .iter()
                .filter(|(id, _)| id.is_some())
                .count()
        };
        assert_eq!(count(QuoteMerging::Continuation), 10);
        assert_eq!(count(QuoteMerging::Reconstructed), 16);
    }

    fn speakers(text: &str) -> Vec<(String, Option<String>)> {
        let document =
            crate::heuristic::analyze_document(text, &crate::types::Options::default()).unwrap();
        let lines = document.dialogue.lines;
        lines
            .into_iter()
            .map(|l| {
                let [start, end] = l.spoken_spans[0];
                (text[start..end].to_string(), l.speaker)
            })
            .collect()
    }

    fn speaker_of(text: &str, words: &str) -> Option<String> {
        let all = speakers(text);
        let line = all.iter().find(|(said, _)| said.contains(words));
        line.unwrap_or_else(|| panic!("{words} is not a line in {all:?}"))
            .1
            .clone()
    }

    #[test]
    fn speakers_do_not_depend_on_how_paragraphs_are_set_apart() {
        let paragraphs = [
            "Nora opened the door. Marco was waiting on the step.",
            "“Can you stay?” asked Nora.",
            "“Yes,” said Marco.",
            "“Good.”",
            "“Thank you.”",
            "“There is soup.”",
            "“I ate already.”",
        ];
        let named = |text: &str| -> Vec<_> { speakers(text).into_iter().map(|(_, s)| s).collect() };
        let apart = named(&paragraphs.join("\n\n"));
        let expected = ["nora", "marco", "nora", "marco", "nora", "marco"];
        assert_eq!(apart, expected.map(|s| Some(s.to_string())));
        assert_eq!(named(&paragraphs.join("\n")), apart);
        assert_eq!(named(&paragraphs.join("\r\n")), apart);
        let chapter = format!("CHAPTER ONE\n\n{}\n\n", paragraphs.join("\n"));
        assert_eq!(named(&chapter), apart);
    }

    #[test]
    fn a_given_name_beside_its_full_name_is_still_one_person() {
        let full = "Miss Harriet Smith walked to the gate and she waited. ".repeat(5);
        let text = format!(
            "{full}Harriet Smith’s visit was short, and Harriet knew it. She smiled.\n\n\
             “I must go,” said Harriet.\n\nHarriet loved Robert Martin."
        );
        assert_eq!(
            speaker_of(&text, "I must go").as_deref(),
            Some("harriet_smith")
        );
        let analysis = crate::analyze(&text, &crate::types::Options::default()).unwrap();
        let subjects: Vec<_> = analysis.aggregates.iter().map(|a| &a.subject).collect();
        assert!(
            subjects.iter().any(|s| *s == "harriet_smith"),
            "{subjects:?}"
        );
        assert!(subjects.iter().all(|s| *s != "harriet"), "{subjects:?}");
    }

    #[test]
    fn a_title_alone_or_a_described_name_reports_a_line() {
        let text = "Professor de Worms sat down. “It is late,” said the Professor.\n\n\
                    “Then go home,” said the burly Moze.";
        assert_eq!(
            speaker_of(text, "It is late").as_deref(),
            Some("professor_de_worms")
        );
        assert_eq!(speaker_of(text, "Then go home").as_deref(), Some("moze"));
    }

    #[test]
    fn a_person_seen_acting_beside_speech_can_say_it() {
        let text = "I knocked at the lodge. An old woman came and opened the door.\n\n\
                    “What do you want?” she said.";
        let speaker = speaker_of(text, "What do you want");
        assert!(
            speaker.as_deref().is_some_and(|s| s.contains("woman")),
            "{speaker:?}"
        );
    }

    #[test]
    fn a_question_and_its_answer_in_one_paragraph_have_two_speakers() {
        let text = "Anna asked, “Is it far?” Peter said, “Not very.”";
        assert_eq!(speaker_of(text, "Is it far").as_deref(), Some("anna"));
        assert_eq!(speaker_of(text, "Not very").as_deref(), Some("peter"));
    }
}
