use super::{bounds, chronology::calendar_day, Parser, Token};
use crate::{PropositionArgument, PropositionKind, SemanticRole};
use PropositionKind::{Action, Belief, Communication, Knowledge, State, StateChange};
use SemanticRole::{
    Agent, Content, Destination, Instrument, Location, Recipient, Source, Theme, Time,
};

use super::syntax::{adverb, determiner, object_pronoun, time_expression, verb_morphology};

pub(super) fn location_marker(token: Token<'_>) -> bool {
    token.in_set(&[
        "in", "at", "on", "near", "inside", "outside", "under", "over", "beside", "behind",
        "across", "along", "against", "above", "between", "beyond", "around", "through",
    ])
}

fn time_marker(token: Token<'_>) -> bool {
    token.in_set(&["before", "after", "during", "until", "since", "by"])
}

fn time_anchor(marker: Token<'_>, tokens: &[Token<'_>]) -> bool {
    time_expression(tokens)
        || matches!(tokens, [t] if t.word.bytes().all(|b| b.is_ascii_digit())
            || marker.is("on") && calendar_day(t.word).is_some())
}

pub(super) fn time_preposition(marker: Token<'_>, tokens: &[Token<'_>]) -> bool {
    (location_marker(marker) || time_marker(marker)) && time_anchor(marker, tokens)
}

fn preposition(token: Token<'_>, kind: PropositionKind) -> bool {
    location_marker(token)
        || time_marker(token)
        || token.in_set(&[
            "with", "from", "to", "toward", "towards", "into", "onto", "for",
        ])
        || matches!(kind, Communication | Belief | Knowledge) && token.in_set(&["of", "about"])
}

pub(super) fn fronted_adjunct(tokens: &[Token<'_>]) -> Option<usize> {
    let comma = tokens.iter().take(10).position(|t| t.is(","))?;
    let (first, rest) = tokens[..comma].split_first()?;
    (time_expression(&tokens[..comma])
        || time_preposition(*first, rest)
        || time_marker(*first)
            && !first.is("by")
            && !rest.is_empty()
            && rest.iter().all(|t| t.lexical() && !verb_morphology(*t))
        || location_marker(*first)
            && rest
                .first()
                .is_some_and(|t| determiner(*t) || t.entity.is_some())
            && rest.iter().all(|t| t.lexical()))
    .then_some(comma)
}

fn phrases<'a, 'text>(tokens: &'a [Token<'text>]) -> impl Iterator<Item = &'a [Token<'text>]> {
    tokens.split(|t| t.in_set(&["and", ","])).map(|mut part| {
        while part.first().is_some_and(|t| adverb(*t)) {
            part = &part[1..];
        }
        while part.last().is_some_and(|t| adverb(*t)) {
            part = &part[..part.len() - 1];
        }
        part
    })
}

impl Parser<'_> {
    pub(super) fn argument(
        &self,
        tokens: &[Token<'_>],
        role: SemanticRole,
    ) -> Option<PropositionArgument> {
        let span = bounds(tokens)?;
        let (last, modifiers) = tokens.split_last()?;
        let entity = last
            .entity
            .filter(|_| {
                modifiers.is_empty()
                    || (!matches!(role, Content | Location | Time | SemanticRole::State)
                        && modifiers.iter().all(|t| {
                            t.lexical()
                                && (!matches!(t.word, "of" | "or"))
                                && !t.word.ends_with("'s")
                                && !t.word.ends_with("’s")
                                && !t.in_set(&["my", "your", "her", "his", "its", "their", "our"])
                        }))
            })
            .map(|index| self.mentions[index].normalized.clone());
        Some(PropositionArgument { role, span, entity })
    }

    pub(super) fn nominals(
        &self,
        tokens: &[Token<'_>],
        role: SemanticRole,
        out: &mut Vec<PropositionArgument>,
    ) {
        for phrase in phrases(tokens) {
            if let Some(argument) = self.argument(phrase, role) {
                out.push(argument);
            }
        }
    }

    pub(super) fn adjunct(&self, tokens: &[Token<'_>], out: &mut Vec<PropositionArgument>) -> bool {
        let Some(&first) = tokens.first() else {
            return false;
        };
        let phrase = &tokens[1..];
        let role = if time_expression(tokens)
            || time_preposition(first, phrase)
            || time_marker(first) && !first.is("by") && !phrase.is_empty()
        {
            Time
        } else if location_marker(first) && tokens.len() > 1 {
            Location
        } else {
            return false;
        };
        if let Some(argument) = self.argument(tokens, role) {
            out.push(argument);
        }
        true
    }

    pub(super) fn objects(
        &self,
        mut tokens: &[Token<'_>],
        kind: PropositionKind,
        passive: bool,
        out: &mut Vec<PropositionArgument>,
    ) {
        let mut first_object = true;
        while let Some(&first) = tokens.first() {
            if first.is(",") || first.is("and") || adverb(first) && !time_expression(tokens) {
                tokens = &tokens[1..];
                continue;
            }
            let marked = preposition(first, kind);
            let start = usize::from(marked);
            let standalone_time = !marked && time_expression(tokens);
            let end = (start + 1..tokens.len())
                .find(|&i| {
                    preposition(tokens[i], kind) && !tokens[i].is("of")
                        || !standalone_time
                            && !determiner(tokens[i - 1])
                            && time_expression(&tokens[i..])
                })
                .unwrap_or(tokens.len());
            let phrase = &tokens[start..end];
            let full = &tokens[..end];
            tokens = &tokens[end..];
            if phrase.is_empty() {
                continue;
            }
            let role = if marked {
                if location_marker(first)
                    || time_marker(first) && !first.is("by")
                    || first.is("by") && time_anchor(first, phrase)
                {
                    if !self.adjunct(full, out) && time_marker(first) {
                        out.extend(self.argument(full, Time));
                    }
                    continue;
                }
                if first.is("by") && passive {
                    Agent
                } else if first.is("with")
                    && phrase
                        .iter()
                        .all(|t| t.entity.is_none() && !object_pronoun(*t))
                {
                    Instrument
                } else if first.is("from") {
                    Source
                } else if first.in_set(&["to", "toward", "towards", "into", "onto"]) {
                    if kind == Communication && first.is("to") {
                        Recipient
                    } else {
                        Destination
                    }
                } else if first.is("for")
                    && phrase
                        .iter()
                        .any(|t| t.entity.is_some() || object_pronoun(*t))
                {
                    Recipient
                } else if first.in_set(&["of", "about"])
                    && matches!(kind, Communication | Belief | Knowledge)
                {
                    Content
                } else {
                    continue;
                }
            } else if standalone_time {
                self.adjunct(full, out);
                continue;
            } else {
                let mut object = phrase;
                if let [first, second, ..] = phrase {
                    if matches!(kind, Communication | Action)
                        && first_object
                        && (first.entity.is_some() || object_pronoun(*first))
                        && determiner(*second)
                    {
                        self.nominals(&phrase[..1], Recipient, out);
                        object = &phrase[1..];
                    }
                }
                let role = match kind {
                    State | StateChange => SemanticRole::State,
                    Belief
                    | Knowledge
                    | PropositionKind::Intention
                    | PropositionKind::Goal
                    | PropositionKind::Commitment
                    | PropositionKind::Resolution => Content,
                    Communication
                        if object.len() == 1
                            && (object[0].entity.is_some() || object_pronoun(object[0])) =>
                    {
                        Recipient
                    }
                    _ => Theme,
                };
                self.nominals(object, role, out);
                first_object = false;
                continue;
            };
            self.nominals(phrase, role, out);
        }
    }
}
