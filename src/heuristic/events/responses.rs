use super::arguments::{location_marker, time_preposition};
use super::syntax::{
    auxiliary, determiner, object_pronoun, open_word, time_length, tokenize, verb_morphology, Token,
};
use super::{bounds, is_quote_mark, Span};
use crate::{
    Dialogue, DialogueLine, DialogueResponse, DialogueResponseKind, Factuality, Proposition,
    PropositionArgument, SemanticRole,
};

pub(super) fn extract(
    text: &str,
    dialogue: &Dialogue,
    propositions: &[Proposition],
) -> Vec<DialogueResponse> {
    let mut tokens = Vec::new();
    let mut responses = Vec::new();
    for turns in dialogue.lines.windows(2) {
        let (previous, current) = (&turns[0], &turns[1]);
        let same_speaker = previous.speaker.is_some() && previous.speaker == current.speaker;
        if !adjacent(text, previous, current, same_speaker) {
            continue;
        }
        let (Some(&prior_piece), Some(&piece)) =
            (previous.spoken_spans.last(), current.spoken_spans.first())
        else {
            continue;
        };
        let mut antecedents = quoted(propositions, prior_piece);
        let Some(prior) = antecedents.next() else {
            continue;
        };
        if antecedents.next().is_some()
            || prior.span[1] < prior_piece[1]
                && text[prior.span[1]..prior_piece[1]]
                    .chars()
                    .any(char::is_alphanumeric)
            || !matches!(
                prior.factuality,
                Factuality::Question | Factuality::Reported
            )
        {
            continue;
        }
        let (content, start) = spoken(text, piece);
        if content.contains('?') {
            continue;
        }
        tokenize(content, start, &[], &mut tokens);
        if let Some(response) = response(
            text,
            current.span,
            prior_piece,
            prior,
            &tokens,
            quoted(propositions, piece),
        ) {
            if !same_speaker || response.kind == DialogueResponseKind::Correction {
                responses.push(response);
            }
        }
    }
    responses
}

fn source(text: &str, [start, end]: Span) -> &str {
    &text[start..end]
}

fn spoken(text: &str, piece: Span) -> (&str, usize) {
    let mark = |c: char| c.is_whitespace() || is_quote_mark(c) || matches!(c, '\'' | '‘' | '’');
    let left = source(text, piece).trim_start_matches(mark);
    (left.trim_end_matches(mark), piece[1] - left.len())
}

fn quoted(propositions: &[Proposition], piece: Span) -> impl Iterator<Item = &Proposition> {
    let start = propositions.partition_point(|p| p.predicate[0] < piece[0]);
    propositions[start..]
        .iter()
        .take_while(move |p| p.predicate[0] < piece[1])
        .filter(move |p| p.utterance == Some(piece))
}

fn adjacent(
    text: &str,
    previous: &DialogueLine,
    current: &DialogueLine,
    same_speaker: bool,
) -> bool {
    let mut cursor = previous.span[1];
    let end = current.span[0];
    if cursor > end
        || !same_speaker
            && (previous
                .listener
                .as_ref()
                .zip(current.speaker.as_ref())
                .is_some_and(|(a, b)| a != b)
                || current
                    .listener
                    .as_ref()
                    .zip(previous.speaker.as_ref())
                    .is_some_and(|(a, b)| a != b))
    {
        return false;
    }
    let punctuation = |gap: &str| {
        gap.chars()
            .all(|c| c.is_whitespace() || matches!(c, ',' | '.' | ':' | '!'))
    };
    let mut tags = [previous.tag_span, current.tag_span];
    tags.sort_unstable();
    for [a, b] in tags.into_iter().flatten() {
        if a >= cursor && b <= end {
            if !punctuation(&text[cursor..a]) {
                return false;
            }
            cursor = b;
        }
    }
    punctuation(&text[cursor..end])
}

fn response<'a>(
    text: &str,
    utterance: Span,
    prior_piece: Span,
    prior: &Proposition,
    tokens: &[Token<'_>],
    mut predicates: impl Iterator<Item = &'a Proposition>,
) -> Option<DialogueResponse> {
    let first = *tokens.first()?;
    let mut evidence = DialogueResponse {
        kind: DialogueResponseKind::Answer,
        utterance,
        antecedent: prior.predicate,
        cue: first.span,
        argument: None,
        replacement: None,
    };
    let marker = tokens
        .get(1)
        .map_or(true, |t| t.in_set(&[",", ".", "!", "—"]));
    if prior.factuality == Factuality::Question {
        if first.in_set(&["yes", "no"]) && marker {
            let (words, start) = spoken(text, prior_piece);
            let mut question = words.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’');
            let head = question.next()?;
            if question.any(|w| w.eq_ignore_ascii_case("or")) {
                return None;
            }
            auxiliary(Token {
                word: head,
                span: [start, start + head.len()],
                entity: None,
            })?;
        } else {
            if predicates.next().is_some() {
                return None;
            }
            let mut phrase = tokens;
            if phrase.last()?.in_set(&[",", ".", "!"]) {
                phrase = &phrase[..phrase.len() - 1];
            }
            let role = fragment_question(text, prior, phrase)?;
            evidence.argument = Some(PropositionArgument {
                role,
                span: bounds(phrase)?,
                entity: None,
            });
        }
        return Some(evidence);
    }
    if !marker || !first.in_set(&["no", "actually"]) {
        return None;
    }
    evidence.kind = DialogueResponseKind::Rejection;
    if let Some(p) = predicates.next() {
        if predicates.next().is_none()
            && p.factuality == Factuality::Reported
            && p.predicate[0] > first.span[1]
            && tokens.get(1).is_some_and(|t| t.in_set(&[",", "—"]))
            && !tokens
                .iter()
                .any(|t| t.in_set(&["also", "too", "later", "afterwards"]))
            && shared_object(text, prior, p)
        {
            evidence.kind = DialogueResponseKind::Correction;
            evidence.replacement = Some(p.predicate);
            return Some(evidence);
        }
    }
    first.is("no").then_some(evidence)
}

fn fragment_question(
    text: &str,
    prior: &Proposition,
    phrase: &[Token<'_>],
) -> Option<SemanticRole> {
    use SemanticRole::{Location, Time};
    let (&first, rest) = phrase.split_first()?;
    let temporal = time_preposition(first, rest);
    let role = if time_length(phrase) == phrase.len()
        || temporal && (rest.len() == 1 || time_length(rest) == rest.len())
    {
        Time
    } else if location_marker(first)
        && !temporal
        && !rest.is_empty()
        && rest.len() <= 6
        && (rest[0].in_set(&["home", "work", "school"]) && rest.len() == 1
            || determiner(rest[0]) && rest.len() > 1
            || rest[0].word.starts_with(char::is_uppercase))
        && rest
            .iter()
            .all(|&t| (determiner(t) || open_word(t)) && !verb_morphology(t))
    {
        Location
    } else {
        return None;
    };
    let wh = if role == Location { "where" } else { "when" };
    prior
        .arguments
        .iter()
        .any(|a| a.role == role && source(text, a.span).eq_ignore_ascii_case(wh))
        .then_some(role)
}

fn shared_object(text: &str, prior: &Proposition, current: &Proposition) -> bool {
    use SemanticRole::{Location, Patient, Theme};
    prior
        .arguments
        .iter()
        .filter(|arg| matches!(arg.role, Patient | Theme | Location))
        .any(|a| {
            let word = source(text, a.span);
            !object_pronoun(Token {
                word,
                span: a.span,
                entity: None,
            }) && current.arguments.iter().any(|b| {
                (a.role == b.role
                    || matches!((a.role, b.role), (Patient, Theme) | (Theme, Patient)))
                    && word.eq_ignore_ascii_case(source(text, b.span))
            })
        })
}
