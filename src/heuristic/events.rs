pub(super) mod legacy;

use super::dialogue::quotes::{is_quote_mark, QuoteMap};
use super::entities::EntityCandidate;
use crate::heuristic::pack::{among, lists};
use crate::{
    Dialogue, Factuality, Modality, Polarity, Proposition, PropositionArgument, PropositionKind,
    PropositionLink, PropositionLinkKind, PropositionRule, SemanticRole,
};

use Factuality::{Asserted, Directive, Embedded, Hypothetical, Question, Reported};
use Modality::{Actual, Conditional, Intended};
use PropositionKind::{
    Action, Belief, Commitment, Communication, Goal, Intention, Knowledge, Resolution, State,
    StateChange,
};
use PropositionRule::{Auxiliary, Complement, Coordinated, Copular, Finite, Imperative, Inverted};
use SemanticRole::{Agent, Content, Experiencer, Patient, Recipient, Speaker, Subject, Theme};

type Span = [usize; 2];
const MAX_DEPTH: usize = 6;

mod arguments;
mod chronology;
mod classes;
mod dependency;
mod qualifiers;
mod responses;
mod state;
mod syntax;

pub(super) fn qualify_turns_and_propositions(
    text: &str,
    document: &mut crate::DocumentAnalysis,
    threads: usize,
) {
    qualifiers::qualify(text, document, threads);
    document.dialogue.responses =
        responses::extract(text, &document.dialogue, &document.propositions);
}

pub(super) fn is_communication_verb(word: &str) -> bool {
    category(Token::new(word, [0, word.len()], None)) == Communication
}

pub(super) fn narrative_subject(text: &str, mentions: &[EntityCandidate]) -> Option<usize> {
    let mut tokens = Vec::new();
    syntax::tokenize(text, 0, mentions, &mut tokens);
    let form = syntax::predicate(&tokens, false)?;
    if form.inverted || form.subject.len() != 1 {
        return None;
    }
    tokens[form.subject.start].entity
}
use chronology::{continuation, CalendarAnchor, Continuation};
pub(super) use dependency::DependencyForest;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use syntax::{
    adverb, attempt, auxiliary, bare_predicate, category, complement_marker, determiner, inflected,
    interrogative, object_control, object_pronoun, open_word, participle, polarity_marker,
    predicate, predicate_form, temporal, time_expression, time_length, tokenize, verb_morphology,
    Aux, Token,
};

pub(super) struct Reader<'a> {
    tokens: Vec<Token<'a>>,
    recovered: &'a [Span],
    previous: Range<usize>,
    passage_start: bool,
    calendar: Calendar,
}

/// The dated assertions at either end of what a reader has read. The first one waits for the last
/// one before it, which another reader may hold.
#[derive(Default)]
pub(super) struct Calendar {
    /// With the number of links read before it.
    first: Option<(CalendarAnchor, usize)>,
    last: Option<CalendarAnchor>,
}

impl Calendar {
    /// Continue with what was read next, adding the link between the two to `links`.
    pub fn append(&mut self, next: Self, links: &mut Vec<PropositionLink>) {
        if let (Some(last), Some((first, at))) = (&self.last, &next.first) {
            if let Some(link) = first.order_after(last) {
                links.insert(*at, link);
            }
        }
        if next.last.is_some() {
            self.last = next.last;
        }
    }
}

impl<'a> Reader<'a> {
    pub fn new(recovered: &'a [Span]) -> Self {
        Self {
            tokens: Vec::new(),
            recovered,
            previous: 0..0,
            passage_start: false,
            calendar: Calendar::default(),
        }
    }

    /// Forget the dates read so far, which belong to another reader.
    pub fn begin_calendar(&mut self) {
        self.calendar = Calendar::default();
    }

    pub fn into_calendar(self) -> Calendar {
        self.calendar
    }

    pub fn break_paragraph(&mut self) {
        self.passage_start = true;
    }

    pub fn extract(
        &mut self,
        text: &'a str,
        offset: usize,
        mentions: &[EntityCandidate],
        quotes: &QuoteMap,
        propositions: &mut Vec<Proposition>,
        links: &mut Vec<PropositionLink>,
    ) {
        tokenize(text, offset, mentions, &mut self.tokens);
        let first_new = propositions.len();
        let mut previous_region = first_new..first_new;
        let passage_start = std::mem::take(&mut self.passage_start);
        let mut parser = Parser {
            mentions,
            propositions,
            links,
        };
        let mut start = 0;
        for end in 0..=self.tokens.len() {
            let boundary = self.tokens.get(end).map(|t| t.word);
            let recovered_mark = self.tokens.get(end).is_some_and(|t| match t.word {
                "'" => {
                    self.recovered
                        .binary_search_by_key(&t.span[0], |span| span[0])
                        .is_ok()
                        || self
                            .recovered
                            .binary_search_by_key(&t.span[1], |span| span[1])
                            .is_ok()
                }
                "‘" => self
                    .recovered
                    .binary_search_by_key(&t.span[0], |span| span[0])
                    .is_ok(),
                "’" => self
                    .recovered
                    .binary_search_by_key(&t.span[1], |span| span[1])
                    .is_ok(),
                _ => false,
            });
            if !boundary.map_or(true, |word| {
                matches!(word, "." | "!" | "?" | ";" | ":" | "(" | ")" | "—")
                    || word.starts_with(is_quote_mark)
                    || recovered_mark
            }) {
                continue;
            }
            let mut region = trim(&self.tokens[start..end]);
            if let Some(first) = region.first() {
                let at = self
                    .recovered
                    .partition_point(|span| span[1] <= first.span[0]);
                let quoted = quotes.inside(first.span[0] - offset)
                    || self
                        .recovered
                        .get(at)
                        .is_some_and(|span| span[0] <= first.span[0]);
                if quoted && first.entity.is_some() && region.get(1).is_some_and(|t| t.is(",")) {
                    region = &region[2..];
                }
                let after_semicolon = start != 0 && self.tokens[start - 1].is(";");
                let connective = if after_semicolon {
                    continuation(region).filter(|c| {
                        matches!(
                            c.kind,
                            PropositionLinkKind::Before | PropositionLinkKind::Cause
                        )
                    })
                } else if start == 0 && !quoted && boundary != Some("?") {
                    continuation(region)
                } else {
                    None
                };
                let signal = connective.as_ref().and_then(|c| bounds(&region[..c.words]));
                if let Some(c) = &connective {
                    region = trim(&region[c.words..]);
                }
                let mode = if boundary == Some("?") {
                    Question
                } else if quoted {
                    Reported
                } else {
                    Asserted
                };
                let count = parser.propositions.len();
                let current = parser.parse(region, mode, None, 0);
                let anchor = match &parser.propositions[count..] {
                    [item] if actual_assertion(item) => CalendarAnchor::read(text, offset, item),
                    _ => None,
                };
                if let Some(anchor) = anchor {
                    match &self.calendar.last {
                        Some(last) => parser.links.extend(anchor.order_after(last)),
                        None => self.calendar.first = Some((anchor.clone(), parser.links.len())),
                    }
                    self.calendar.last = Some(anchor);
                }
                if let (Some(c), Some(cue), Some(head)) = (connective, signal, current) {
                    if matches!(
                        c.kind,
                        PropositionLinkKind::Before | PropositionLinkKind::Overlap
                    ) {
                        parser.propositions[head.index]
                            .arguments
                            .push(PropositionArgument {
                                role: SemanticRole::Time,
                                span: cue,
                                entity: None,
                            });
                    }
                    let previous = if after_semicolon {
                        &previous_region
                    } else {
                        &self.previous
                    };
                    let next = parser.propositions[head.index].predicate;
                    if let Some(previous) = continuation_endpoint(
                        &c,
                        &parser.propositions[previous.clone()],
                        &parser.propositions[count..],
                        next,
                        after_semicolon,
                        passage_start,
                    ) {
                        parser.links.push(c.link(previous, next, cue));
                    }
                }
                previous_region = count..parser.propositions.len();
            } else {
                let len = parser.propositions.len();
                previous_region = len..len;
            }
            start = end + 1;
        }
        self.previous = first_new..propositions.len();
    }
}

fn actual_assertion(item: &Proposition) -> bool {
    item.is_positive_narrator_assertion()
}

pub(crate) fn calendar_relation(
    text: &str,
    from: &Proposition,
    to: &Proposition,
) -> Option<PropositionLink> {
    let (first, last) = if from.predicate < to.predicate {
        (from, to)
    } else {
        (to, from)
    };
    if !actual_assertion(first) || !actual_assertion(last) {
        return None;
    }
    CalendarAnchor::read(text, 0, last)?.order_after(&CalendarAnchor::read(text, 0, first)?)
}

fn single_assertion(propositions: &[Proposition]) -> Option<Span> {
    let mut actual = propositions.iter().filter(|p| actual_assertion(p));
    let first = actual.next()?;
    actual.next().is_none().then_some(first.predicate)
}

fn continuation_endpoint(
    cue: &Continuation,
    previous: &[Proposition],
    current: &[Proposition],
    head: Span,
    semicolon: bool,
    passage_start: bool,
) -> Option<Span> {
    if cue.kind == PropositionLinkKind::Cause {
        return (single_assertion(current) == Some(head))
            .then(|| single_assertion(previous))
            .flatten();
    }
    if semicolon || passage_start {
        let ([first], [second]) = (previous, current) else {
            return None;
        };
        (semicolon
            || cue.across_passage && actual_assertion(first) && second.factuality == Asserted)
            .then_some(first.predicate)
    } else if single_assertion(current) == Some(head) {
        single_assertion(previous)
    } else {
        None
    }
}

fn trim<'a, 'text>(mut tokens: &'a [Token<'text>]) -> &'a [Token<'text>] {
    while tokens.first().is_some_and(|t| t.is(",")) {
        tokens = &tokens[1..];
    }
    while tokens.last().is_some_and(|t| t.is(",")) {
        tokens = &tokens[..tokens.len() - 1];
    }
    tokens
}

fn bounds(tokens: &[Token<'_>]) -> Option<Span> {
    Some([tokens.first()?.span[0], tokens.last()?.span[1]])
}

#[derive(Clone, Copy)]
struct Cue {
    kind: Option<PropositionLinkKind>,
    reverse: bool,
    condition: bool,
    words: usize,
}

fn cue(tokens: &[Token<'_>]) -> Option<Cue> {
    use PropositionLinkKind::{Before, Cause, Condition, Overlap, Prerequisite, Purpose};
    let first = *tokens.first()?;
    let second = tokens.get(1);
    let pair = |word, next| first.is(word) && second.is_some_and(|token| token.is(next));
    let (kind, reverse, condition, words) =
        match first.word.as_bytes().first()?.to_ascii_lowercase() {
            b'b' if first.is("because") => (Some(Cause), true, false, 1),
            b'o' if pair("only", "if") => (Some(Prerequisite), true, true, 2),
            b'i' if first.is("if") => (Some(Condition), true, true, 1),
            b'u' if first.is("unless") => (None, false, true, 1),
            b'a' if pair("and", "then") => (Some(Before), false, false, 2),
            b'a' | b'o' if first.in_set(&["after", "once"]) => (Some(Before), true, false, 1),
            b'b' if first.is("before") => (Some(Before), false, false, 1),
            b'w' if first.in_set(&["when", "while"]) => (Some(Overlap), false, false, 1),
            b's' if pair("so", "that") => (Some(Purpose), false, false, 2),
            b's' | b't' if first.in_set(&["so", "therefore"]) => (Some(Cause), false, false, 1),
            b't' if first.is("then") => (Some(Before), false, false, 1),
            _ => return None,
        };
    Some(Cue {
        kind,
        reverse,
        condition,
        words,
    })
}

struct Parser<'a> {
    mentions: &'a [EntityCandidate],
    propositions: &'a mut Vec<Proposition>,
    links: &'a mut Vec<PropositionLink>,
}

#[derive(Clone, Copy)]
struct Head<'a> {
    index: usize,
    subject: &'a [Token<'a>],
    modality: Modality,
}

#[derive(Clone, Copy)]
struct Shared<'a> {
    head: Head<'a>,
    force_bare: bool,
    negated: bool,
}

impl Parser<'_> {
    fn checkpoint(&self) -> (usize, usize) {
        (self.propositions.len(), self.links.len())
    }

    fn restore(&mut self, (propositions, links): (usize, usize)) {
        self.propositions.truncate(propositions);
        self.links.truncate(links);
    }

    fn parse<'a>(
        &mut self,
        tokens: &'a [Token<'a>],
        mode: Factuality,
        inherited: Option<Shared<'a>>,
        depth: usize,
    ) -> Option<Head<'a>> {
        let tokens = trim(tokens);
        if tokens.is_empty() || depth == MAX_DEPTH {
            return None;
        }
        if let Some(marker) = cue(tokens) {
            if let Some(comma) = tokens.iter().position(|t| t.is(",")) {
                if comma > marker.words {
                    if let Some(main) = self.pair(
                        &tokens[marker.words..comma],
                        &tokens[comma + 1..],
                        &tokens[..marker.words],
                        marker,
                        mode,
                        depth,
                        true,
                    ) {
                        return Some(main);
                    }
                }
            }
        }
        for (i, token) in tokens.iter().enumerate().skip(1) {
            if inherited.is_none() && depth + 1 < MAX_DEPTH {
                let kind = if token.in_set(&["enable", "enables", "enabled"]) {
                    Some((PropositionLinkKind::Enables, "to"))
                } else if token.in_set(&["prevent", "prevents", "prevented"]) {
                    Some((PropositionLinkKind::Prevents, "from"))
                } else {
                    None
                };
                if let Some((kind, preposition)) = kind {
                    if let Some(head) = self.enabling(tokens, i, kind, preposition, mode, depth) {
                        return Some(head);
                    }
                }
            }
            if complement_marker(*token, &tokens[..i]) && predicate_form(&tokens[i + 1..]) {
                break;
            }
            if let Some(marker) = cue(&tokens[i..]) {
                if token.is("if") && i > 0 && tokens[i - 1].is("only") {
                    continue;
                }
                if let Some(main) = self.pair(
                    &tokens[..i],
                    &tokens[i + marker.words..],
                    &tokens[i..i + marker.words],
                    marker,
                    mode,
                    depth,
                    false,
                ) {
                    return Some(main);
                }
            }
            if token.is(",")
                && tokens
                    .get(i + 1)
                    .is_some_and(|t| t.in_set(&["causing", "enabling", "preventing"]))
            {
                if let Some(first) = self.causative(&tokens[..i], &tokens[i + 1..], mode, depth) {
                    return Some(first);
                }
            }
            if token.in_set(&[",", "and", "but", "or"]) {
                let right = trim(&tokens[i + 1..]);
                let left = trim(&tokens[..i]);
                if let Some(form) = predicate(left, false) {
                    let shared = token.in_set(&["and", "but", "or"])
                        && right.first().is_some_and(|t| {
                            inflected(*t)
                                || auxiliary(*t).is_some()
                                || form.has_auxiliary && open_word(*t)
                        });
                    if !shared && !predicate_form(right) {
                        continue;
                    }
                    let checkpoint = self.checkpoint();
                    let coordinated_mode = if token.is("or") && !form.negated && mode != Question {
                        Hypothetical
                    } else {
                        mode
                    };
                    if let Some(first) = self.parse(left, coordinated_mode, inherited, depth + 1) {
                        let scope = Shared {
                            head: first,
                            force_bare: shared
                                && !(right.get(1).is_some_and(|t| inflected(*t))
                                    && predicate_form(right)),
                            negated: token.is("or") && form.negated,
                        };
                        if self
                            .parse(right, coordinated_mode, Some(scope), depth + 1)
                            .is_some()
                        {
                            return Some(first);
                        }
                    }
                    self.restore(checkpoint);
                }
            }
        }
        if inherited.is_none() && depth + 1 < MAX_DEPTH {
            if let Some(head) = self.relative(tokens, mode, depth) {
                return Some(head);
            }
        }
        self.atom(tokens, mode, inherited, depth)
    }

    fn causative<'a>(
        &mut self,
        left: &'a [Token<'a>],
        result: &'a [Token<'a>],
        mode: Factuality,
        depth: usize,
    ) -> Option<Head<'a>> {
        let (kind, separator) = if result.first()?.is("enabling") {
            (PropositionLinkKind::Enables, "to")
        } else if result.first()?.is("preventing") {
            (PropositionLinkKind::Prevents, "from")
        } else {
            (PropositionLinkKind::Cause, "to")
        };
        let to = result.iter().take(10).position(|t| t.is(separator))?;
        let subject = result
            .get(1..to)
            .filter(|tokens| !tokens.is_empty() && tokens.iter().all(|t| t.lexical()))?;
        bare_predicate(&result[to + 1..])?;
        let checkpoint = self.checkpoint();
        let first = self.parse(left, mode, None, depth + 1)?;
        let cause = &self.propositions[first.index];
        let positive = cause.polarity == Polarity::Asserted;
        let result_mode = if kind != PropositionLinkKind::Cause
            || cause.polarity == Polarity::Denied
            || cause.modality != Actual
        {
            Embedded
        } else {
            mode
        };
        let scope = Shared {
            head: Head { subject, ..first },
            force_bare: true,
            negated: false,
        };
        let Some(second) = self.parse(&result[to + 1..], result_mode, Some(scope), depth + 1)
        else {
            self.restore(checkpoint);
            return None;
        };
        self.propositions[second.index].rule = Complement;
        self.propositions[second.index].span[0] = subject[0].span[0];
        if kind == PropositionLinkKind::Cause || positive {
            self.link(kind, first, second, result[0].span);
        }
        Some(first)
    }

    fn enabling<'a>(
        &mut self,
        tokens: &'a [Token<'a>],
        verb: usize,
        kind: PropositionLinkKind,
        preposition: &str,
        mode: Factuality,
        depth: usize,
    ) -> Option<Head<'a>> {
        let to = tokens
            .iter()
            .enumerate()
            .skip(verb + 2)
            .take(10)
            .find(|(_, token)| token.is(preposition))?
            .0;
        let subject = tokens
            .get(verb + 1..to)
            .filter(|part| !part.is_empty() && part.iter().all(|token| token.lexical()))?;
        bare_predicate(&tokens[to + 1..])?;
        let checkpoint = self.checkpoint();
        let first = self.atom(tokens, mode, None, depth + 1)?;
        if self.propositions[first.index].predicate != tokens[verb].span {
            self.restore(checkpoint);
            return None;
        }
        let positive = self.propositions[first.index].polarity == Polarity::Asserted;
        let scope = Shared {
            head: Head { subject, ..first },
            force_bare: true,
            negated: false,
        };
        let Some(second) = self.parse(&tokens[to + 1..], Embedded, Some(scope), depth + 1) else {
            self.restore(checkpoint);
            return None;
        };
        self.propositions[second.index].rule = Complement;
        self.propositions[second.index].span[0] = subject[0].span[0];
        if positive {
            self.link(kind, first, second, tokens[verb].span);
        }
        Some(first)
    }

    fn relative<'a>(
        &mut self,
        tokens: &'a [Token<'a>],
        mode: Factuality,
        depth: usize,
    ) -> Option<Head<'a>> {
        let relative = tokens
            .iter()
            .take(10)
            .position(|token| token.in_set(&["who", "whom", "that", "which"]))?;
        if relative == 0 || predicate_form(&tokens[..relative]) {
            return None;
        }
        let next = *tokens.get(relative + 1)?;
        let object_gap = tokens[relative].is("whom")
            || !inflected(next) && auxiliary(next).is_none() && !adverb(next);
        let inner_start = relative + 1;
        let inner = if object_gap {
            predicate(&tokens[inner_start..], false)?
        } else {
            bare_predicate(&tokens[inner_start..])?
        };
        let split = tokens
            .iter()
            .enumerate()
            .skip(inner_start + inner.action + 1)
            .find_map(|(i, token)| {
                let next = tokens.get(i + 1);
                (verb_morphology(*token)
                    && !determiner(tokens[i - 1])
                    && next.map_or(true, |t| {
                        determiner(*t)
                            || object_pronoun(*t)
                            || adverb(*t)
                            || temporal(*t)
                            || t.in_set(&["to", "at", "in", "on"])
                            || auxiliary(*token).is_some()
                    }))
                .then_some(i)
            })?;
        let checkpoint = self.checkpoint();
        let relative_scope = (!object_gap).then_some(Shared {
            head: Head {
                index: checkpoint.0,
                subject: &tokens[relative..inner_start],
                modality: Actual,
            },
            force_bare: true,
            negated: false,
        });
        let inner = self.atom(&tokens[inner_start..split], mode, relative_scope, depth + 1)?;
        self.propositions[inner.index].span[0] = tokens[relative].span[0];
        if relative_scope.is_some() && self.propositions[inner.index].rule == Coordinated {
            self.propositions[inner.index].rule = Finite;
        }
        let subject = &tokens[..relative];
        let scope = Shared {
            head: Head {
                subject,
                modality: Actual,
                ..inner
            },
            force_bare: true,
            negated: false,
        };
        let Some(matrix) = self.atom(&tokens[split..], mode, Some(scope), depth + 1) else {
            self.restore(checkpoint);
            return None;
        };
        self.propositions[matrix.index].rule = Finite;
        self.propositions[matrix.index].span[0] = tokens[0].span[0];
        let last = tokens[split - 1];
        let child = &self.propositions[inner.index];
        let gap = if last.in_set(&["in", "at", "on", "near"]) {
            SemanticRole::Location
        } else if last.is("to") && child.kind == Communication {
            Recipient
        } else if last.is("about") && matches!(child.kind, Communication | Belief | Knowledge) {
            Content
        } else if last.is("from") {
            SemanticRole::Source
        } else {
            Theme
        };
        if object_gap && !child.arguments.iter().any(|a| a.role == gap) {
            let argument = self.argument(subject, gap);
            self.propositions[inner.index].arguments.extend(argument);
        } else if !object_gap {
            let grounded = self.argument(subject, Subject).and_then(|a| a.entity);
            if let Some(argument) = self.propositions[inner.index]
                .arguments
                .iter_mut()
                .find(|a| a.span == tokens[relative].span)
            {
                argument.entity = grounded;
            }
        }
        Some(matrix)
    }

    #[allow(clippy::too_many_arguments)]
    fn pair<'a>(
        &mut self,
        left: &'a [Token<'a>],
        right: &'a [Token<'a>],
        signal: &[Token<'_>],
        marker: Cue,
        mode: Factuality,
        depth: usize,
        prefix: bool,
    ) -> Option<Head<'a>> {
        let left = trim(left);
        let right = trim(right);
        predicate(left, false)?;
        let then = right.first().is_some_and(|t| t.is("then"));
        let right = &right[usize::from(then)..];
        let shared = signal.first().is_some_and(|t| t.is("and") || t.is("then"));
        if predicate(right, false).is_none()
            && !(shared
                && right
                    .first()
                    .is_some_and(|t| inflected(*t) || auxiliary(*t).is_some()))
        {
            return None;
        }
        let mode = if marker.condition && mode != Question {
            Hypothetical
        } else {
            mode
        };
        let checkpoint = self.checkpoint();
        let Some(first) = self.parse(left, mode, None, depth + 1) else {
            self.restore(checkpoint);
            return None;
        };
        let second_mode = if marker.kind == Some(PropositionLinkKind::Purpose) && mode != Question {
            Embedded
        } else {
            mode
        };
        let scope = shared.then_some(Shared {
            head: first,
            force_bare: !predicate_form(right),
            negated: false,
        });
        let Some(second) = self.parse(right, second_mode, scope, depth + 1) else {
            self.restore(checkpoint);
            return None;
        };
        if let Some(kind) = marker.kind.filter(|kind| {
            *kind != PropositionLinkKind::Cause
                || prefix
                || !marker.reverse
                || self.propositions[first.index].polarity != Polarity::Denied
        }) {
            let swap = marker.reverse != prefix;
            let (from, to) = if swap {
                (second, first)
            } else {
                (first, second)
            };
            self.link(kind, from, to, bounds(signal)?);
        }
        Some(if prefix { second } else { first })
    }

    fn link(&mut self, kind: PropositionLinkKind, from: Head<'_>, to: Head<'_>, cue: Span) {
        self.links.push(PropositionLink {
            kind,
            from: self.propositions[from.index].predicate,
            to: self.propositions[to.index].predicate,
            cue,
        });
    }

    fn atom<'a>(
        &mut self,
        tokens: &'a [Token<'a>],
        mode: Factuality,
        inherited: Option<Shared<'a>>,
        depth: usize,
    ) -> Option<Head<'a>> {
        let mut form = if inherited.is_some_and(|scope| scope.force_bare) {
            bare_predicate(tokens)?
        } else {
            predicate(tokens, depth == 0 && mode == Reported)?
        };
        let predicate = tokens[form.action];
        let mut subject = &tokens[form.subject.clone()];
        if subject.is_empty() {
            if let Some(previous) = inherited {
                subject = previous.head.subject;
                form.negated |= previous.negated;
            }
        }
        let tail_start = if form.inverted && form.action < form.subject.start {
            form.subject.end
        } else {
            form.action + 1
        };
        let mut tail = &tokens[tail_start..];
        while tail
            .first()
            .is_some_and(|t| polarity_marker(*t) || adverb(*t) && !time_expression(tail))
        {
            tail = &tail[1..];
        }
        let base_kind = category(predicate);
        let controls_object = object_control(predicate);
        let passive = form.be
            && participle(predicate)
            && (tokens[..form.action].iter().any(|t| t.is("being"))
                || controls_object && tail.first().is_some_and(|t| t.is("to"))
                || matches!(base_kind, Communication | Knowledge)
                    && tail.first().is_some_and(|t| t.is("that"))
                || tail.windows(2).any(|pair| {
                    pair[0].is("by")
                        && !temporal(pair[1])
                        && !pair[1].word.starts_with(char::is_numeric)
                }));
        let change = (!form.inverted)
            .then(|| state::transition(predicate, tail, form.copula))
            .flatten();
        let kind = if change.is_some() {
            StateChange
        } else if form.copula
            || form.be && !passive && participle(predicate)
            || auxiliary(predicate).is_some_and(|(aux, _)| aux == Aux::Have)
        {
            State
        } else {
            base_kind
        };
        let body = tail;
        let complement = if change.is_some() {
            None
        } else {
            tail.iter().enumerate().find_map(|(i, token)| {
            let clause = &tail[i + 1..];
            if (token.is("that") || token.is("whether") || token.is("if") && interrogative(predicate))
                && predicate_form(clause)
            {
                Some((i, 1, false, token.is("whether") || token.is("if")))
            } else if token.is("in") && matches!(clause, [order, to, verb, ..] if order.is("order") && to.is("to") && open_word(*verb)) {
                Some((i, 3, true, false))
            } else if token.is("to") && clause.first().is_some_and(|t| open_word(*t) || auxiliary(*t).is_some())
                && (controls_object && ((passive && i == 0) || i > 0 && nominal_controller(&tail[..i]))
                    || i == 0 && (matches!(kind, Intention | Goal | Commitment | Resolution)
                        || attempt(predicate)
                        || clause.get(1).is_some_and(|t| determiner(*t) || object_pronoun(*t))))
            {
                Some((i, 1, true, false))
            } else {
                None
            }
        }).or_else(|| {
            if !matches!(kind, Communication | Knowledge | Belief) {
                return None;
            }
            let has_recipient = kind == Communication
                && tail.first().is_some_and(|t| t.entity.is_some() || object_pronoun(*t))
                && predicate_form(&tail[1..])
                && (!predicate_form(tail) || tail[1].entity.is_some() || determiner(tail[1]));
            let start = usize::from(has_recipient);
            let form = syntax::predicate(&tail[start..], false)?;
            let subject = &tail[start..][form.subject];
            let verb = tail[start + form.action];
            (!form.inverted && nominal_controller(subject) && (verb_morphology(verb) || category(verb) != Action))
                .then_some((start, 0, false, false))
        })
        };
        if let Some((i, _, _, _)) = complement {
            tail = &tail[..i];
        }
        let mode = if form.inverted {
            Question
        } else if form.bare && inherited.is_none() {
            Directive
        } else {
            mode
        };
        let modality = if mode == Hypothetical && form.modality == Actual {
            Conditional
        } else if form.bare && form.modality == Actual {
            inherited.map_or(form.modality, |scope| scope.head.modality)
        } else {
            form.modality
        };
        let rule = if form.inverted {
            Inverted
        } else if form.bare {
            if modality == Intended {
                Complement
            } else if inherited.is_some() {
                Coordinated
            } else {
                Imperative
            }
        } else if form.copula {
            Copular
        } else if form.has_auxiliary {
            Auxiliary
        } else {
            Finite
        };
        let subject_role = if passive {
            Patient
        } else if change
            .as_ref()
            .is_some_and(|change| change.affected.is_empty())
        {
            Subject
        } else {
            match kind {
                Action | StateChange | Commitment | Resolution => Agent,
                Communication => Speaker,
                Knowledge | Belief | Intention | Goal => Experiencer,
                State => Subject,
            }
        };
        let mut arguments = Vec::new();
        self.nominals(subject, subject_role, &mut arguments);
        let prefix = &tokens[..form.subject.start];
        let length = arguments::fronted_adjunct(prefix)
            .unwrap_or_else(|| time_length(prefix).max(chronology::calendar_prefix(prefix)));
        self.adjunct(&prefix[..length], &mut arguments);
        if form.subject.end <= form.action {
            let between = &tokens[form.subject.end..form.action];
            let mut index = 0;
            while index < between.len() {
                if between[index].is(",") {
                    if let Some(comma) = arguments::fronted_adjunct(&between[index + 1..]) {
                        let end = index + 1 + comma;
                        self.adjunct(&between[index + 1..end], &mut arguments);
                        index = end + 1;
                        continue;
                    }
                }
                let length = time_length(&between[index..]);
                if length != 0 {
                    self.adjunct(&between[index..index + length], &mut arguments);
                }
                index += length.max(1);
            }
        }
        let controller = complement
            .filter(|(i, words, infinitive, _)| {
                *i > 0 && *words == 1 && *infinitive && controls_object
            })
            .map(|(i, _, _, _)| &body[..i]);
        if let Some(change) = change {
            self.nominals(change.affected, Patient, &mut arguments);
            arguments.extend(self.argument(change.prior, SemanticRole::Source));
            arguments.extend(self.argument(change.result, SemanticRole::State));
            self.objects(change.adjuncts, kind, passive, &mut arguments);
        } else if let Some(controller) = controller {
            self.nominals(
                controller,
                if kind == Communication {
                    Recipient
                } else {
                    Patient
                },
                &mut arguments,
            );
        } else {
            self.objects(tail, kind, passive, &mut arguments);
        }
        if form.inverted && form.subject.start > 1 {
            let first = tokens[0];
            let wh_role = if first.is("where") {
                Some(SemanticRole::Location)
            } else if first.is("when") {
                Some(SemanticRole::Time)
            } else if !arguments
                .iter()
                .any(|a| matches!(a.role, Theme | Recipient | Content | SemanticRole::State))
            {
                if first.in_set(&["who", "whom"]) && kind == Communication {
                    Some(Recipient)
                } else if first.in_set(&["who", "whom", "what"]) {
                    Some(Theme)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(role) = wh_role {
                arguments.extend(self.argument(&tokens[..1], role));
            }
        }
        if let [subject] = subject {
            if let Some(identity) = subject.entity {
                for argument in arguments
                    .iter_mut()
                    .filter(|a| matches!(a.role, Theme | Patient))
                {
                    if tail.iter().any(|t| {
                        t.span == argument.span
                            && t.in_set(&["herself", "himself", "itself", "myself", "yourself"])
                    }) {
                        argument.entity = Some(self.mentions[identity].normalized.clone());
                    }
                }
            }
        }
        if let Some((i, words, _, _)) = complement {
            if let Some(span) = bounds(trim(&body[i + words..])) {
                arguments.push(PropositionArgument {
                    role: Content,
                    span,
                    entity: None,
                });
            }
        }
        let head = Head {
            index: self.propositions.len(),
            subject,
            modality,
        };
        self.propositions.push(Proposition {
            kind,
            rule,
            span: bounds(tokens)?,
            predicate: predicate.span,
            arguments,
            qualifiers: Vec::new(),
            polarity: if form.negated {
                Polarity::Denied
            } else {
                Polarity::Asserted
            },
            factuality: mode,
            modality,
            speaker: None,
            listener: None,
            utterance: None,
        });
        if let Some((i, words, infinitive, interrogative)) = complement {
            let inherited = infinitive.then_some(Shared {
                head: Head {
                    modality: Intended,
                    subject: controller.unwrap_or(head.subject),
                    ..head
                },
                force_bare: true,
                negated: false,
            });
            let child_mode = if mode == Question || interrogative {
                Question
            } else {
                Embedded
            };
            if let Some(child) = self.parse(&body[i + words..], child_mode, inherited, depth + 1) {
                let link = if words == 3 {
                    PropositionLinkKind::Purpose
                } else {
                    PropositionLinkKind::Content
                };
                let cue = bounds(&body[i..i + words]).unwrap_or(predicate.span);
                self.link(link, head, child, cue);
            }
        }
        Some(head)
    }
}

fn nominal_controller(tokens: &[Token<'_>]) -> bool {
    !tokens.is_empty()
        && tokens.len() <= 12
        && tokens.iter().all(|t| {
            t.lexical()
                && !t.in_set(&[
                    "to", "at", "by", "for", "from", "with", "into", "onto", "before", "after",
                    "then", "because", "if", "whether", "or", "but",
                ])
                || t.is(",")
        })
}

pub(super) fn attribute(
    text: &str,
    speech_verbs: &[&str],
    propositions: &mut Vec<Proposition>,
    links: &mut Vec<PropositionLink>,
    dialogue: &Dialogue,
) {
    let mut additions = Vec::new();
    for line in &dialogue.lines {
        let (Some(tag), Some(speaker)) = (line.tag_span, &line.speaker) else {
            continue;
        };
        let index = propositions.partition_point(|p| p.predicate[0] < tag[0]);
        if let Some(existing) = propositions
            .get_mut(index)
            .filter(|p| p.predicate[1] <= tag[1] && p.kind == Communication)
        {
            existing.rule = PropositionRule::SpeechTag;
            existing
                .arguments
                .extend(line.spoken_spans.iter().map(|&span| PropositionArgument {
                    role: Content,
                    span,
                    entity: None,
                }));
            continue;
        }
        let source = &text[tag[0]..tag[1]];
        let end = source
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(source.len());
        if !lists(speech_verbs, &source[..end]) {
            continue;
        }
        let name = source[end..].trim();
        let name = name.split_once(" to ").map_or(name, |(name, _)| name);
        let name_start = tag[0] + source.len() - source[end..].trim_start().len();
        additions.push(Proposition {
            kind: Communication,
            rule: PropositionRule::SpeechTag,
            span: tag,
            predicate: [tag[0], tag[0] + end],
            arguments: std::iter::once(PropositionArgument {
                role: Speaker,
                span: [name_start, name_start + name.len()],
                entity: Some(speaker.clone()),
            })
            .chain(line.spoken_spans.iter().map(|&span| PropositionArgument {
                role: Content,
                span,
                entity: None,
            }))
            .collect(),
            qualifiers: Vec::new(),
            polarity: Polarity::Asserted,
            factuality: Asserted,
            modality: Actual,
            speaker: None,
            listener: None,
            utterance: None,
        });
    }
    if !additions.is_empty() {
        propositions.extend(additions);
        propositions.sort_by_key(|p| p.predicate);
        propositions.dedup_by_key(|p| p.predicate);
    }
    let mut quotations = super::dialogue::OpenQuotations::new(&dialogue.lines);
    for index in 0..propositions.len() {
        let proposition = &mut propositions[index];
        let [start, end] = proposition.predicate;
        let Some(&(span, line)) = quotations
            .at(start)
            .iter()
            .filter(|(span, _)| end <= span[1])
            .min_by_key(|(span, _)| span[1] - span[0])
        else {
            continue;
        };
        proposition.utterance = Some(span);
        if proposition.factuality == Asserted {
            proposition.factuality = Reported;
        }
        proposition.speaker.clone_from(&line.speaker);
        proposition.listener.clone_from(&line.listener);
        ground_quoted_arguments(text, proposition, span);
        if let Some(tag) = line.tag_span {
            let index = propositions.partition_point(|p| p.predicate[0] < tag[0]);
            if let Some(attribution) = propositions
                .get(index)
                .filter(|p| p.predicate[1] <= tag[1] && p.rule == PropositionRule::SpeechTag)
            {
                let link = PropositionLink {
                    kind: PropositionLinkKind::Content,
                    from: attribution.predicate,
                    to: [start, end],
                    cue: attribution.predicate,
                };
                links.push(link);
            }
        }
    }
}

fn ground_quoted_arguments(text: &str, proposition: &mut Proposition, span: Span) {
    for argument in &mut proposition.arguments {
        if argument.span[0] < span[0] || argument.span[1] > span[1] {
            continue;
        }
        let surface = &text[argument.span[0]..argument.span[1]];
        if among(&["i", "me", "myself"], surface) {
            argument.entity.clone_from(&proposition.speaker);
        } else if among(&["you", "yourself"], surface) {
            argument.entity.clone_from(&proposition.listener);
        }
    }
}

pub(super) fn ground_syntax_attribution(
    text: &str,
    propositions: &mut [Proposition],
    links: &[PropositionLink],
) {
    let mut speakers: BTreeMap<Span, Option<String>> = BTreeMap::new();
    let mut direct = BTreeSet::new();
    let lookup = |anchor| {
        propositions
            .binary_search_by_key(&anchor, |p| p.predicate)
            .ok()
            .map(|i| &propositions[i])
    };
    for link in links
        .iter()
        .filter(|l| l.kind == PropositionLinkKind::Content)
    {
        let (Some(source), Some(statement)) = (lookup(link.from), lookup(link.to)) else {
            continue;
        };
        let Some(utterance) = statement.utterance else {
            continue;
        };
        if source.kind != Communication
            || !actual_assertion(source)
            || !source.arguments.iter().any(|a| {
                a.role == Content
                    && a.span[0] <= statement.predicate[0]
                    && statement.predicate[1] <= a.span[1]
            })
        {
            continue;
        }
        direct.insert(link.to);
        if statement.speaker.is_some() {
            continue;
        }
        let mut identities = source.arguments.iter().filter(|a| a.role == Speaker);
        let Some(first) = identities.next().and_then(|a| a.entity.as_ref()) else {
            continue;
        };
        if identities.any(|a| a.entity.as_ref() != Some(first)) {
            continue;
        }
        speakers
            .entry(utterance)
            .and_modify(|speaker| {
                if speaker.as_ref() != Some(first) {
                    *speaker = None;
                }
            })
            .or_insert_with(|| Some(first.clone()));
    }
    for proposition in propositions {
        if let Some(utterance) = proposition.utterance {
            if proposition.factuality == Embedded && direct.contains(&proposition.predicate) {
                proposition.factuality = Reported;
            }
            if proposition.speaker.is_none() {
                if let Some(Some(speaker)) = speakers.get(&utterance) {
                    proposition.speaker = Some(speaker.clone());
                    ground_quoted_arguments(text, proposition, utterance);
                }
            }
        }
    }
}

/// Source expression and inclusive YYYYMMDD bounds for one explicit year or calendar day.
impl Proposition {
    /// Look up this predicate's dated phrase without inferring story chronology.
    pub fn calendar_bounds(&self, text: &str) -> Option<([usize; 2], [u32; 2])> {
        let date = chronology::CalendarAnchor::read(text, 0, self)?;
        Some((date.cue, [date.first_day, date.last_day]))
    }
}
