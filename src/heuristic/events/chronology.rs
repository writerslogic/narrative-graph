use super::syntax::{time_length, Token};
use super::Span;
use crate::heuristic::pack::among;
use crate::{Proposition, PropositionLink, PropositionLinkKind, SemanticRole};

use PropositionLinkKind::{Before, Cause, Overlap};

pub(super) struct Continuation {
    pub(super) kind: PropositionLinkKind,
    pub(super) words: usize,
    reverse: bool,
    pub(super) across_passage: bool,
}

impl Continuation {
    pub(super) fn link(&self, previous: Span, next: Span, cue: Span) -> PropositionLink {
        let (from, to) = if self.reverse {
            (next, previous)
        } else {
            (previous, next)
        };
        PropositionLink {
            kind: self.kind,
            from,
            to,
            cue,
        }
    }
}

pub(super) fn continuation(tokens: &[Token<'_>]) -> Option<Continuation> {
    let mut first = *tokens.first()?;
    let comma_after = |i: usize| tokens.get(i).is_some_and(|t| t.is(","));
    if comma_after(1) {
        first.entity = None;
    }
    let starts_with = |a, b| first.is(a) && tokens.get(1).is_some_and(|t| t.is(b));
    let (kind, words, reverse, across_passage) = if among(
        &["therefore", "consequently", "thus", "hence", "accordingly"],
        first.word,
    ) || first.is("so") && comma_after(1)
    {
        (Cause, 1, false, true)
    } else if matches!(tokens, [a, b, c, ..] if a.in_set(&["this", "that"]) && b.is("is") && c.is("why")
        || a.is("as") && b.is("a") && c.in_set(&["result", "consequence"])
        || a.is("for") && b.in_set(&["this", "that"]) && c.is("reason")
        || (a.is("because") && b.is("of") || a.is("due") && b.is("to")) && c.in_set(&["this", "that"]))
    {
        (Cause, 3, false, true)
    } else if first.is("meanwhile") {
        (Overlap, 1, false, false)
    } else if starts_with("and", "then") || first.is("then") {
        (Before, if first.is("then") { 1 } else { 2 }, false, false)
    } else if first.in_set(&["after", "before"])
        && tokens.get(1).is_some_and(|t| t.is("that"))
        && comma_after(2)
    {
        (Before, 2, first.is("before"), true)
    } else {
        let length = time_length(tokens).max(usize::from(first.in_set(&[
            "later",
            "earlier",
            "previously",
            "afterward",
            "afterwards",
        ])));
        match tokens.get(..length)? {
            [day, that, _] if day.in_set(&["later", "earlier"]) && that.is("that") => {
                (Before, length, day.is("earlier"), true)
            }
            [the, relation, _]
                if the.is("the") && relation.in_set(&["next", "following", "previous"]) =>
            {
                (Before, length, relation.is("previous"), true)
            }
            [amount, _, direction]
                if !amount.word.bytes().all(|b| b == b'0')
                    && direction.in_set(&["later", "earlier", "afterwards", "before", "ago"]) =>
            {
                (
                    Before,
                    length,
                    direction.in_set(&["earlier", "before", "ago"]),
                    !direction.is("ago"),
                )
            }
            [_] if first.in_set(&["later", "afterward", "afterwards"]) => (Before, 1, false, false),
            [_] if first.in_set(&["earlier", "previously"]) => (Before, 1, true, false),
            _ => return None,
        }
    };
    Some(Continuation {
        kind,
        words,
        reverse,
        across_passage,
    })
}

#[derive(Clone)]
pub(in crate::heuristic) struct CalendarAnchor {
    predicate: Span,
    pub(super) cue: Span,
    pub(super) first_day: u32,
    pub(super) last_day: u32,
}

pub(super) fn calendar_prefix(tokens: &[Token<'_>]) -> usize {
    let [preposition, value, ..] = tokens else {
        return 0;
    };
    if preposition.is("in") && year(value.word).is_some()
        || preposition.is("on") && calendar_day(value.word).is_some()
    {
        2
    } else {
        0
    }
}

impl CalendarAnchor {
    pub(super) fn read(sentence: &str, offset: usize, p: &Proposition) -> Option<Self> {
        let mut times = p.arguments.iter().filter(|a| a.role == SemanticRole::Time);
        let cue @ [a, b] = times.next()?.span;
        if times.next().is_some() {
            return None;
        }
        let mut words = sentence
            .get(a.checked_sub(offset)?..b.checked_sub(offset)?)?
            .split_whitespace();
        let (preposition, value, None) = (words.next()?, words.next()?, words.next()) else {
            return None;
        };
        let (first_day, last_day) = if preposition.eq_ignore_ascii_case("in") {
            let year = year(value)?;
            (year * 10_000 + 101, year * 10_000 + 1231)
        } else if preposition.eq_ignore_ascii_case("on") {
            let day = calendar_day(value)?;
            (day, day)
        } else {
            return None;
        };
        Some(Self {
            predicate: p.predicate,
            cue,
            first_day,
            last_day,
        })
    }

    pub(super) fn order_after(&self, previous: &Self) -> Option<PropositionLink> {
        let (from, to) = if previous.last_day < self.first_day {
            (previous.predicate, self.predicate)
        } else if self.last_day < previous.first_day {
            (self.predicate, previous.predicate)
        } else {
            return None;
        };
        Some(PropositionLink {
            kind: Before,
            from,
            to,
            cue: self.cue,
        })
    }
}

fn digits(value: &str, width: usize) -> Option<u32> {
    if value.len() != width || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn year(value: &str) -> Option<u32> {
    digits(value, 4).filter(|&year| year != 0)
}

pub(super) fn calendar_day(value: &str) -> Option<u32> {
    let (y, rest) = value.split_once('-')?;
    let (m, d) = rest.split_once('-')?;
    let y = year(y)?;
    let m = digits(m, 2)?;
    let d = digits(d, 2)?;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    };
    (1..=days).contains(&d).then_some(y * 10_000 + m * 100 + d)
}
