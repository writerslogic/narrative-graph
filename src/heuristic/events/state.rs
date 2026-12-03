use super::arguments::time_preposition;
use super::syntax::{adverb, time_expression};
use super::Token;

pub(super) struct Transition<'a> {
    pub(super) affected: &'a [Token<'a>],
    pub(super) prior: &'a [Token<'a>],
    pub(super) result: &'a [Token<'a>],
    pub(super) adjuncts: &'a [Token<'a>],
}

pub(super) fn transition<'a>(
    verb: Token<'a>,
    tail: &'a [Token<'a>],
    copula: bool,
) -> Option<Transition<'a>> {
    let end = (1..tail.len())
        .find(|&i| time_expression(&tail[i..]) || time_preposition(tail[i], &tail[i + 1..]))
        .unwrap_or(tail.len());
    let (state, adjuncts) = tail.split_at(end);
    let end = state.iter().rposition(|&t| !adverb(t)).map_or(0, |i| i + 1);
    let state = &state[..end];
    let mut change = Transition {
        affected: &[],
        prior: &[],
        result: &[],
        adjuncts,
    };
    if let [no, longer, held @ ..] = state {
        if copula && no.is("no") && longer.is("longer") && !held.is_empty() {
            change.prior = held;
            return Some(change);
        }
    }
    if verb.in_set(&[
        "change", "changes", "changed", "shift", "shifts", "shifted", "go", "goes", "went", "turn",
        "turns", "turned",
    ]) {
        let from = state.iter().position(|t| t.is("from"))?;
        let to = state.iter().position(|t| t.is("to"))?;
        if from + 1 < to && to + 1 < state.len() {
            change.affected = &state[..from];
            change.prior = &state[from + 1..to];
            change.result = &state[to + 1..];
            return Some(change);
        }
    }
    let start = verb.in_set(&[
        "begin", "begins", "began", "begun", "start", "starts", "started",
    ]);
    let stop = verb.in_set(&["stop", "stops", "stopped", "cease", "ceases", "ceased"]);
    if start || stop {
        let phase = match state {
            [to, be, state @ ..] if to.is("to") && be.is("be") => state,
            [to, verb, ..] if to.is("to") && super::syntax::open_word(*verb) => &state[1..],
            [word, ..] if word.lexical() && word.suffix("ing") => state,
            _ => return None,
        };
        if phase.is_empty() {
            return None;
        }
        if start {
            change.result = phase;
        } else {
            change.prior = phase;
        }
        return Some(change);
    }
    if verb.in_set(&["become", "becomes", "became", "becoming"]) && !state.is_empty() {
        change.result = state;
        return Some(change);
    }
    None
}
