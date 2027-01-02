use super::classes::{self, Classes};
use super::{cue, Span};
use crate::heuristic::pack::among;
use crate::{Modality, PropositionKind};
use Modality::{Actual, Conditional, Future, Necessary, Possible};
use PropositionKind::{
    Action, Belief, Commitment, Communication, Goal, Intention, Knowledge, Resolution, StateChange,
};

use super::super::dialogue::quotes::is_quote_mark;
use super::super::entities::EntityCandidate;

const MAX_TOKENS: usize = 256;
const MAX_NOMINAL: usize = 12;

#[derive(Clone, Copy)]
pub(super) struct Token<'a> {
    pub(super) word: &'a str,
    pub(super) span: Span,
    pub(super) entity: Option<usize>,
    classes: Classes,
}

impl<'a> Token<'a> {
    pub(super) fn new(word: &'a str, span: Span, entity: Option<usize>) -> Self {
        Self {
            word,
            span,
            entity,
            classes: classes::of(word),
        }
    }

    /// Whether this is a plain word of one of these classes.
    fn has(self, classes: Classes) -> bool {
        self.entity.is_none() && self.classes & classes != 0
    }

    pub(super) fn is(self, word: &str) -> bool {
        self.entity.is_none() && self.word.eq_ignore_ascii_case(word)
    }

    #[inline(always)]
    pub(super) fn in_set<const N: usize>(self, words: &[&str; N]) -> bool {
        self.entity.is_none() && among(words, self.word)
    }

    pub(super) fn lexical(self) -> bool {
        self.word.starts_with(char::is_alphabetic)
    }

    pub(super) fn suffix(self, tail: &str) -> bool {
        self.word.len() > tail.len() + 1
            && self
                .word
                .get(self.word.len() - tail.len()..)
                .is_some_and(|part| part.eq_ignore_ascii_case(tail))
    }
}

pub(super) fn tokenize<'a>(
    text: &'a str,
    offset: usize,
    mentions: &[EntityCandidate],
    out: &mut Vec<Token<'a>>,
) {
    out.clear();
    let mut tokens = text.char_indices().peekable();
    let mut mention = 0;
    while let Some((start, c)) = tokens.next() {
        if out.len() == MAX_TOKENS {
            out.clear();
            return;
        }
        if c.is_whitespace() {
            continue;
        }
        while mentions.get(mention).is_some_and(|m| m.start < start) {
            mention += 1;
        }
        let candidate = mentions.get(mention).filter(|m| m.start == start);
        if candidate.is_none()
            && out.is_empty()
            && matches!(c,
                '\u{1f1e6}'..='\u{1f1ff}' | '\u{1f300}'..='\u{1faff}' | '\u{200d}' | '\u{fe0f}'
            )
        {
            continue;
        }
        let word_char = |ch: char| ch.is_alphanumeric() || matches!(ch, '\'' | '’' | '-');
        let mut end = start + c.len_utf8();
        if c.is_alphanumeric() {
            while let Some((at, ch)) = tokens.next_if(|(_, ch)| word_char(*ch)) {
                end = at + ch.len_utf8();
            }
        }
        let entity =
            candidate.filter(|m| m.end >= end && !text[start..m.end].chars().any(is_quote_mark));
        if let Some(m) = entity {
            let remainder = text[end..m.end].trim_start();
            if epistemic(&text[start..end]) && !remainder.is_empty() && out.len() + 1 < MAX_TOKENS {
                out.push(Token::new(
                    &text[start..end],
                    [offset + start, offset + end],
                    None,
                ));
                out.push(Token::new(
                    remainder,
                    [offset + m.end - remainder.len(), offset + m.end],
                    Some(mention),
                ));
                while tokens.next_if(|(at, _)| *at < m.end).is_some() {}
                continue;
            }
            while tokens.next_if(|(at, _)| *at < m.end).is_some() {}
            end = m.end;
        }
        out.push(Token::new(
            &text[start..end],
            [offset + start, offset + end],
            entity.map(|_| mention),
        ));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Aux {
    Be,
    Have,
    Do,
    Modal(Modality),
}

pub(super) fn auxiliary(token: Token<'_>) -> Option<(Aux, bool)> {
    if token.entity.is_some() {
        return None;
    }
    let base = token
        .word
        .strip_suffix("n't")
        .or_else(|| token.word.strip_suffix("n’t"));
    let stem = base.map_or(token.classes, classes::of);
    let aux = [
        (classes::BE, Aux::Be),
        (classes::HAVE, Aux::Have),
        (classes::DO, Aux::Do),
        (classes::POSSIBLE, Aux::Modal(Possible)),
        (classes::NECESSARY, Aux::Modal(Necessary)),
        (classes::FUTURE, Aux::Modal(Future)),
        (classes::CONDITIONAL, Aux::Modal(Conditional)),
    ]
    .into_iter()
    .find_map(|(class, aux)| (stem & class != 0).then_some(aux))?;
    let negated = base.is_some() || token.word.eq_ignore_ascii_case("cannot");
    Some((aux, negated))
}

pub(super) fn polarity_marker(token: Token<'_>) -> bool {
    token.in_set(&["not", "never"])
}

pub(super) fn epistemic(word: &str) -> bool {
    among(
        &[
            "maybe",
            "perhaps",
            "possibly",
            "probably",
            "apparently",
            "allegedly",
            "supposedly",
        ],
        word,
    )
}

pub(super) fn determiner(token: Token<'_>) -> bool {
    token.has(classes::DETERMINER)
}

pub(super) fn adverb(token: Token<'_>) -> bool {
    token.entity.is_none() && (token.classes & classes::ADVERB != 0 || token.suffix("ly"))
}

pub(super) fn temporal(token: Token<'_>) -> bool {
    token.has(classes::TEMPORAL)
}

fn time_unit(token: Token<'_>) -> bool {
    token.has(classes::TIME_UNIT)
}

pub(super) fn time_length(tokens: &[Token<'_>]) -> usize {
    let Some(&first) = tokens.first() else {
        return 0;
    };
    let counted = || {
        first.word.bytes().all(|b| b.is_ascii_digit()) || first.classes & classes::TIME_COUNT != 0
    };
    match tokens {
        [direction, that, unit, ..]
            if direction.in_set(&["later", "earlier"]) && that.is("that") && time_unit(*unit) =>
        {
            3
        }
        [a, b, c, ..]
            if a.is("the")
                && b.in_set(&["next", "previous", "following", "same"])
                && (time_unit(*c) || temporal(*c)) =>
        {
            3
        }
        [_, unit, direction, ..]
            if counted()
                && time_unit(*unit)
                && direction.in_set(&["later", "earlier", "ago", "before", "afterwards"]) =>
        {
            3
        }
        [a, b, ..]
            if a.in_set(&["this", "last", "next", "every", "each"])
                && (time_unit(*b) || temporal(*b)) =>
        {
            2
        }
        [_, unit] if counted() && time_unit(*unit) => 2,
        _ if temporal(first) => 1,
        _ => 0,
    }
}

pub(super) fn time_expression(tokens: &[Token<'_>]) -> bool {
    time_length(tokens) != 0
}

pub(super) fn object_pronoun(token: Token<'_>) -> bool {
    token.classes & classes::OBJECT_PRONOUN != 0
}

fn subject_pronoun(token: Token<'_>) -> bool {
    token.classes & classes::SUBJECT_PRONOUN != 0
}

pub(super) fn open_word(token: Token<'_>) -> bool {
    const CLOSED: Classes = classes::DETERMINER
        | classes::ADVERB
        | classes::OBJECT_PRONOUN
        | classes::SUBJECT_PRONOUN
        | classes::FUNCTION;
    token.entity.is_none() && token.classes & CLOSED == 0 && token.lexical() && !token.suffix("ly")
}

pub(super) fn participle(token: Token<'_>) -> bool {
    token.entity.is_none()
        && (token.suffix("ed") && token.classes & classes::NOT_PARTICIPLE == 0
            || token.classes & classes::IRREGULAR_PARTICIPLE != 0)
}

pub(super) fn inflected(token: Token<'_>) -> bool {
    open_word(token)
        && (verb_morphology(token)
            || token.suffix("s")
                && !token.suffix("ss")
                && !token.suffix("'s")
                && !token.suffix("’s"))
}

pub(super) fn verb_morphology(token: Token<'_>) -> bool {
    participle(token) || token.has(classes::IRREGULAR_PAST) || auxiliary(token).is_some()
}

pub(super) fn interrogative(token: Token<'_>) -> bool {
    token.has(classes::INTERROGATIVE)
}

pub(super) fn attempt(token: Token<'_>) -> bool {
    token.has(classes::ATTEMPT)
}

pub(super) fn object_control(token: Token<'_>) -> bool {
    token.has(classes::OBJECT_CONTROL)
}

pub(super) fn category(token: Token<'_>) -> PropositionKind {
    const KINDS: [(Classes, PropositionKind); 8] = [
        (classes::COMMUNICATION, Communication),
        (classes::KNOWLEDGE, Knowledge),
        (classes::BELIEF, Belief),
        (classes::INTENTION, Intention),
        (classes::GOAL, Goal),
        (classes::COMMITMENT, Commitment),
        (classes::RESOLUTION, Resolution),
        (classes::CHANGE, StateChange),
    ];
    KINDS
        .iter()
        .find(|(class, _)| token.has(*class))
        .map_or(Action, |(_, kind)| *kind)
}

pub(super) struct Form {
    pub(super) subject: std::ops::Range<usize>,
    pub(super) action: usize,
    pub(super) modality: Modality,
    pub(super) negated: bool,
    pub(super) be: bool,
    pub(super) copula: bool,
    pub(super) has_auxiliary: bool,
    pub(super) inverted: bool,
    pub(super) bare: bool,
}

pub(super) fn complement_marker(marker: Token<'_>, left: &[Token<'_>]) -> bool {
    if marker.in_set(&["that", "whether"]) {
        return predicate_form(left);
    }
    marker.is("if") && predicate(left, false).is_some_and(|head| interrogative(left[head.action]))
}

pub(super) fn predicate_form(tokens: &[Token<'_>]) -> bool {
    predicate(tokens, false).is_some()
}

fn adjust_head(tokens: &[Token<'_>], form: &mut Form) {
    let mut index = form.action;
    while let Some(&token) = tokens.get(index) {
        if let Some((aux, negated)) = auxiliary(token) {
            form.has_auxiliary = true;
            form.negated |= negated;
            form.be |= aux == Aux::Be;
            form.copula = aux == Aux::Be;
            if let Aux::Modal(modality) = aux {
                form.modality = modality;
            }
            form.action = index;
        } else if polarity_marker(token) {
            form.negated = true;
        } else if !adverb(token) {
            if open_word(token) && (!form.copula || participle(token) || token.suffix("ing")) {
                form.action = index;
                form.copula = false;
            }
            break;
        }
        index += 1;
    }
}

fn nominal_head(tokens: &[Token<'_>], start: usize) -> Option<usize> {
    let first = *tokens.get(start)?;
    if !first.lexical()
        || adverb(first)
        || temporal(first)
        || polarity_marker(first)
        || auxiliary(first).is_some()
        || cue(&tokens[start..]).is_some()
        || object_pronoun(first) && !subject_pronoun(first)
        || !open_word(first)
            && first.entity.is_none()
            && !determiner(first)
            && !subject_pronoun(first)
    {
        return None;
    }
    let min =
        start + 1 + usize::from(determiner(first) || first.suffix("'s") || first.suffix("’s"));
    let mut index = min;
    while index < tokens.len().min(start + MAX_NOMINAL) {
        let token = tokens[index];
        if token.is(",") {
            if let Some(comma) = super::arguments::fronted_adjunct(&tokens[index + 1..]) {
                index += comma + 2;
                continue;
            }
        }
        if token.in_set(&["and", ","]) {
            let next = index
                + 1
                + usize::from(token.is(",") && tokens.get(index + 1).is_some_and(|t| t.is("and")));
            if let Some(word) = tokens.get(next) {
                if word.entity.is_some() || subject_pronoun(*word) {
                    index = next + 1;
                    continue;
                }
                if token.is("and")
                    && determiner(*word)
                    && tokens.get(next + 1).is_some_and(|t| t.lexical())
                {
                    index = next + 2;
                    continue;
                }
            }
        }
        if !token.lexical()
            || cue(&tokens[index..]).is_some()
            || token.in_set(&["and", "but", "or", "that"])
        {
            break;
        }
        let next = tokens.get(index + 1);
        if determiner(tokens[index - 1]) {
            index += 1;
            continue;
        }
        let time = time_length(&tokens[index..]);
        if time > 0 {
            index += time;
            continue;
        }
        if index == min
            && determiner(first)
            && token.suffix("ed")
            && next.is_some_and(|t| t.suffix("ed") && inflected(*t))
        {
            index += 1;
            continue;
        }
        if auxiliary(token).is_some()
            || polarity_marker(token)
            || inflected(token)
            || index == min
                && (first.entity.is_some() || subject_pronoun(first))
                && category(token) != Action
            || open_word(token)
                && (index == min || first.entity.is_some())
                && (next.is_some_and(|t| determiner(*t) || object_pronoun(*t) || t.is("that"))
                    || next.is_none() && index == min && subject_pronoun(first))
        {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub(super) fn predicate(tokens: &[Token<'_>], allow_bare: bool) -> Option<Form> {
    let first = *tokens.first()?;
    let mut start = 0;
    if first.in_set(&["what", "where", "when", "why", "how", "whom"])
        || first.is("who")
            && tokens
                .get(1)
                .is_some_and(|t| matches!(auxiliary(*t), Some((Aux::Do | Aux::Modal(_), _))))
    {
        start = 1;
    }
    if let Some((aux, negated)) = tokens.get(start).and_then(|t| auxiliary(*t)) {
        let subject = start + 1;
        let action = nominal_head(tokens, subject).or_else(|| {
            let word = tokens.get(subject)?;
            if word.entity.is_some() || subject_pronoun(*word) {
                tokens
                    .get(subject + 1)
                    .is_some_and(|t| t.lexical())
                    .then_some(subject + 1)
            } else if aux == Aux::Be && determiner(*word) && tokens.len() > subject + 2 {
                Some(tokens.len() - 1)
            } else {
                None
            }
        });
        if let Some(action) = action {
            let subject_end = trim_adverbs(tokens, subject, action);
            let mut form = Form {
                subject: subject..subject_end,
                action,
                modality: if let Aux::Modal(mode) = aux {
                    mode
                } else {
                    Actual
                },
                negated,
                be: aux == Aux::Be,
                copula: aux == Aux::Be,
                has_auxiliary: true,
                inverted: true,
                bare: false,
            };
            adjust_head(tokens, &mut form);
            if form.copula && form.action == action && auxiliary(tokens[action]).is_none() {
                form.action = start;
            }
            return Some(form);
        }
    }
    if start == 0 {
        start = super::arguments::fronted_adjunct(tokens).map_or_else(
            || super::chronology::calendar_prefix(tokens),
            |comma| comma + 1,
        );
    }
    while let Some(token) = tokens.get(start) {
        let length = time_length(&tokens[start..]);
        if length > 0 {
            start += length;
        } else if adverb(*token) || token.in_set(&["then", ","]) {
            start += 1;
        } else {
            break;
        }
    }
    let token = *tokens.get(start)?;
    let action = nominal_head(tokens, start);
    let bare = allow_bare
        && (polarity_marker(token) || auxiliary(token).is_some() || open_word(token))
        && (action.is_none() || inflected(token) || polarity_marker(token));
    let action = if bare { start } else { action? };
    let end = if bare {
        start
    } else {
        trim_adverbs(tokens, start, action)
    };
    let mut form = Form {
        subject: start..end,
        action,
        modality: Actual,
        negated: false,
        be: false,
        copula: false,
        has_auxiliary: false,
        inverted: false,
        bare,
    };
    adjust_head(tokens, &mut form);
    if form.modality == Actual
        && tokens[..form.action]
            .iter()
            .any(|t| t.entity.is_none() && epistemic(t.word))
    {
        form.modality = Possible;
    }
    (tokens[form.action].lexical() && !polarity_marker(tokens[form.action])).then_some(form)
}

pub(super) fn bare_predicate(tokens: &[Token<'_>]) -> Option<Form> {
    let index = tokens.iter().position(|t| !adverb(*t))?;
    if !(auxiliary(tokens[index]).is_some()
        || polarity_marker(tokens[index])
        || open_word(tokens[index]))
    {
        return None;
    }
    let mut form = Form {
        subject: index..index,
        action: index,
        modality: Actual,
        negated: false,
        be: false,
        copula: false,
        has_auxiliary: false,
        inverted: false,
        bare: true,
    };
    adjust_head(tokens, &mut form);
    (!polarity_marker(tokens[form.action])).then_some(form)
}

fn trim_adverbs(tokens: &[Token<'_>], start: usize, mut end: usize) -> usize {
    while end > start + 1 {
        if tokens[end - 1].is(",") {
            if let Some(comma) = (start + 1..end - 1).rev().find(|&i| tokens[i].is(",")) {
                if super::arguments::fronted_adjunct(&tokens[comma + 1..end])
                    == Some(end - comma - 2)
                {
                    end = comma;
                    continue;
                }
            }
        }
        let time = (end.saturating_sub(3).max(start + 1)..end)
            .find(|&i| time_length(&tokens[i..end]) == end - i);
        if let Some(i) = time {
            end = i;
        } else if adverb(tokens[end - 1]) {
            end -= 1;
        } else {
            break;
        }
    }
    end
}
