use super::arguments::time_preposition;
use super::syntax::{
    attempt, auxiliary, category, epistemic, object_control, temporal, Aux, Token,
};
use super::{actual_assertion, Span};
use crate::{
    CharacterMention, Dependency, DocumentAnalysis, Factuality, Modality, NarrativeGraphError,
    Polarity, Proposition, PropositionArgument, PropositionKind, PropositionLink,
    PropositionLinkKind, PropositionRule, Result, SemanticRole, SyntaxInference, SyntaxKind,
    SyntaxToken,
};

use Dependency as Dep;
use PropositionKind as Kind;
use PropositionLinkKind as Link;
use SemanticRole as Role;

const NONE: usize = usize::MAX;
const MAX_SHARED_DEPTH: usize = 12;

pub(in crate::heuristic) struct DependencyForest<'a> {
    text: &'a str,
    tokens: &'a [SyntaxToken],
    child: Vec<usize>,
    sibling: Vec<usize>,
    order: Vec<usize>,
    span: Vec<Span>,
}

#[derive(Clone, Copy)]
struct Clause {
    index: usize,
    subject: Option<usize>,
    modality: Modality,
    factuality: Factuality,
    denied: bool,
    governor: Option<usize>,
}

impl<'a> DependencyForest<'a> {
    pub(in crate::heuristic) fn new(text: &'a str, tokens: &'a [SyntaxToken]) -> Result<Self> {
        let mut end = 0;
        for (i, token) in tokens.iter().enumerate() {
            let [a, b] = token.span;
            if a < end
                || a >= b
                || text.get(a..b).is_none()
                || token.head >= tokens.len()
                || (token.head == i) != (token.dependency == Dep::Root)
            {
                return Err(NarrativeGraphError::InvalidSyntax(i));
            }
            end = b;
        }
        let count = tokens.len();
        let mut child = vec![NONE; count];
        let mut sibling = vec![NONE; count];
        let mut order = Vec::with_capacity(count);
        for (i, token) in tokens.iter().enumerate().rev() {
            if token.head == i {
                order.push(i);
            } else {
                sibling[i] = child[token.head];
                child[token.head] = i;
            }
        }
        order.reverse();
        let mut position = 0;
        while let Some(&i) = order.get(position) {
            let mut next = child[i];
            while next != NONE {
                order.push(next);
                next = sibling[next];
            }
            position += 1;
        }
        if order.len() != count {
            let mut visited = vec![false; count];
            for i in order {
                visited[i] = true;
            }
            let first = visited.iter().position(|assigned| !assigned).unwrap_or(0);
            return Err(NarrativeGraphError::InvalidSyntax(first));
        }
        let mut span: Vec<_> = tokens.iter().map(|t| t.span).collect();
        for &i in order.iter().rev() {
            let token = tokens[i];
            if token.head != i && token.kind != SyntaxKind::Punctuation {
                let [a, b] = span[i];
                span[token.head][0] = span[token.head][0].min(a);
                span[token.head][1] = span[token.head][1].max(b);
            }
        }
        Ok(Self {
            text,
            tokens,
            child,
            sibling,
            order,
            span,
        })
    }

    fn children(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors((self.child[i] != NONE).then_some(self.child[i]), |&j| {
            (self.sibling[j] != NONE).then_some(self.sibling[j])
        })
    }

    fn dependent(&self, i: usize, labels: &[Dep]) -> Option<usize> {
        self.children(i)
            .find(|&j| labels.contains(&self.tokens[j].dependency))
    }

    fn token(&self, i: usize) -> Token<'a> {
        let span @ [a, b] = self.tokens[i].span;
        Token::new(&self.text[a..b], span, None)
    }

    fn is_predicate(&self, i: usize) -> bool {
        let token = self.tokens[i];
        if matches!(
            token.dependency,
            Dep::Auxiliary
                | Dep::PassiveAuxiliary
                | Dep::Marker
                | Dep::Negation
                | Dep::Possessor
                | Dep::Particle
        ) {
            return false;
        }
        match token.kind {
            SyntaxKind::Verb | SyntaxKind::Infinitive => true,
            SyntaxKind::Participle => !matches!(token.dependency, Dep::Other | Dep::Predicate),
            SyntaxKind::Auxiliary => auxiliary(self.token(i))
                .is_some_and(|(aux, _)| matches!(aux, Aux::Be | Aux::Have | Aux::Do)),
            _ => false,
        }
    }

    fn kind(&self, i: usize) -> Kind {
        if auxiliary(self.token(i)).is_some_and(|(aux, _)| matches!(aux, Aux::Be | Aux::Have)) {
            Kind::State
        } else {
            category(self.token(i))
        }
    }

    fn marker(&self, i: usize) -> Option<usize> {
        self.dependent(i, &[Dep::Marker]).or_else(|| {
            self.children(i)
                .find(|&j| self.tokens[j].dependency == Dep::Auxiliary && self.token(j).is("to"))
        })
    }

    fn relation(&self, i: usize) -> Option<(Link, bool, Span)> {
        let marker = self.marker(i)?;
        let token = self.token(marker);
        if token.is("if") {
            if let Some(only) = marker
                .checked_sub(1)
                .map(|j| self.token(j))
                .filter(|t| t.is("only"))
            {
                return Some((Link::Prerequisite, false, [only.span[0], token.span[1]]));
            }
        }
        let (link, reverse) = if token.is("because") {
            (Link::Cause, false)
        } else if token.in_set(&["if", "unless"]) {
            (Link::Condition, false)
        } else if token.in_set(&["after", "once"]) {
            (Link::Before, false)
        } else if token.is("before") {
            (Link::Before, true)
        } else if token.in_set(&["when", "while"]) {
            (Link::Overlap, true)
        } else {
            return None;
        };
        Some((link, reverse, token.span))
    }

    fn clause(&self, i: usize, parents: &[Option<Clause>], inference: SyntaxInference) -> Clause {
        let token = self.tokens[i];
        let scope = inference != SyntaxInference::Independent;
        let joint = inference == SyntaxInference::Joint;
        let mut subject = self.dependent(i, &[Dep::Subject, Dep::PassiveSubject]);
        let mut modality = Modality::Actual;
        let mut denied = false;
        let mut own_auxiliary = false;
        for j in self.children(i) {
            match self.tokens[j].dependency {
                Dep::Auxiliary | Dep::PassiveAuxiliary => {
                    if let Some((aux, negated)) = auxiliary(self.token(j)) {
                        own_auxiliary = true;
                        denied |= negated;
                        if let Aux::Modal(force) = aux {
                            modality = force;
                        }
                    }
                }
                Dep::Negation => denied = true,
                Dep::Adverb if self.token(j).is("never") => denied = true,
                Dep::Adverb if modality == Modality::Actual && epistemic(self.token(j).word) => {
                    modality = Modality::Possible;
                }
                _ => {}
            }
        }
        let mut factuality = if token.dependency == Dep::Root
            && token.kind == SyntaxKind::Infinitive
            && subject.is_none()
        {
            Factuality::Directive
        } else {
            Factuality::Asserted
        };
        let direct = (token.head != i).then(|| parents[token.head]).flatten();
        let governor = scope.then(|| self.governor(i, parents)).flatten();
        if scope {
            if let Some(parent) = governor {
                if parent.factuality != Factuality::Asserted {
                    factuality = parent.factuality;
                }
            }
            match token.dependency {
                Dep::Complement | Dep::OpenComplement => {
                    factuality = if self
                        .marker(i)
                        .is_some_and(|j| self.token(j).in_set(&["whether", "if"]))
                    {
                        Factuality::Question
                    } else {
                        Factuality::Embedded
                    };
                    if token.dependency == Dep::OpenComplement
                        && modality == Modality::Actual
                        && direct.is_some_and(|p| {
                            matches!(
                                self.kind(p.index),
                                Kind::Goal | Kind::Intention | Kind::Commitment | Kind::Resolution
                            ) || attempt(self.token(p.index))
                                || self.kind(p.index) == Kind::Communication
                        })
                    {
                        modality = Modality::Intended;
                    }
                }
                Dep::Clause
                    if self.relation(i).is_none()
                        && token.kind != SyntaxKind::Verb
                        && !own_auxiliary =>
                {
                    factuality = Factuality::Embedded;
                }
                _ => {}
            }
            let conditional = token.dependency == Dep::Clause
                && self.relation(i).is_some_and(|(link, _, _)| {
                    matches!(link, Link::Condition | Link::Prerequisite)
                })
                || self.children(i).any(|j| {
                    self.tokens[j].dependency == Dep::Clause
                        && self.relation(j).is_some_and(|(link, _, _)| {
                            matches!(link, Link::Condition | Link::Prerequisite)
                        })
                });
            if conditional {
                factuality = Factuality::Hypothetical;
                if modality == Modality::Actual {
                    modality = Modality::Conditional;
                }
            }
        }
        if joint {
            if let Some(parent) = direct {
                match token.dependency {
                    Dep::Conjunct if subject.is_none() => {
                        subject = parent.subject;
                        let coordinator = self.coordinator(i, parent.index);
                        if !own_auxiliary && token.kind == SyntaxKind::Infinitive {
                            if modality == Modality::Actual {
                                modality = parent.modality;
                            }
                            if coordinator.is_some_and(|j| self.token(j).is("or")) {
                                denied |= parent.denied;
                            }
                        }
                        if !parent.denied && coordinator.is_some_and(|j| self.token(j).is("or")) {
                            factuality = Factuality::Hypothetical;
                            if modality == Modality::Actual {
                                modality = Modality::Conditional;
                            }
                        }
                    }
                    Dep::OpenComplement if subject.is_none() => {
                        let object =
                            self.dependent(parent.index, &[Dep::Object, Dep::IndirectObject]);
                        subject = match object {
                            Some(_) if object_control(self.token(parent.index)) => object,
                            None => parent.subject,
                            Some(_) => None,
                        };
                    }
                    _ => {}
                }
            }
        }
        Clause {
            index: i,
            subject,
            modality,
            factuality,
            denied,
            governor: governor.map(|p| p.index),
        }
    }

    fn governor(&self, mut i: usize, clauses: &[Option<Clause>]) -> Option<Clause> {
        for _ in 0..MAX_SHARED_DEPTH {
            let head = self.tokens[i].head;
            if head == i {
                return None;
            }
            if let Some(clause) = clauses[head] {
                return Some(clause);
            }
            i = head;
        }
        None
    }

    fn coordinator(&self, i: usize, parent: usize) -> Option<usize> {
        self.dependent(i, &[Dep::Coordinator]).or_else(|| {
            self.children(parent)
                .filter(|&j| {
                    self.tokens[j].dependency == Dep::Coordinator && (parent..i).contains(&j)
                })
                .last()
        })
    }

    fn entity(&self, i: usize, mentions: &[CharacterMention]) -> Option<String> {
        let [a, b] = self.tokens[i].span;
        let start = mentions.partition_point(|m| m.span[0] < self.span[i][0]);
        let end = mentions.partition_point(|m| m.span[0] <= a);
        let mut ids = mentions[start..end]
            .iter()
            .filter(|m| m.span[1] >= b)
            .map(|m| &m.id);
        let first = ids.next()?;
        ids.all(|id| id == first).then(|| first.clone())
    }

    fn argument(&self, i: usize, role: Role, mentions: &[CharacterMention]) -> PropositionArgument {
        PropositionArgument {
            role,
            span: self.span[i],
            entity: if matches!(role, Role::Content | Role::State | Role::Time)
                || self.dependent(i, &[Dep::Conjunct]).is_some()
            {
                None
            } else {
                self.entity(i, mentions)
            },
        }
    }

    fn preposition(
        &self,
        i: usize,
        kind: Kind,
        mentions: &[CharacterMention],
    ) -> Option<PropositionArgument> {
        let object = self.dependent(i, &[Dep::PrepositionalObject, Dep::Object])?;
        let prep = self.token(i);
        let mut words = [self.token(object); 5];
        let a = self
            .tokens
            .partition_point(|t| t.span[0] < self.span[object][0]);
        let b = (a + words.len()).min(
            self.tokens
                .partition_point(|t| t.span[0] < self.span[object][1]),
        );
        for (word, j) in words.iter_mut().zip(a..b) {
            *word = self.token(j);
        }
        let (role, whole_phrase) = if time_preposition(prep, &words[..b - a]) {
            (Role::Time, true)
        } else if self.tokens[i].dependency == Dep::AgentPhrase {
            (Role::Agent, false)
        } else if self.tokens[i].dependency == Dep::IndirectObject
            || kind == Kind::Communication && prep.is("to")
        {
            (Role::Recipient, false)
        } else if prep.in_set(&[
            "in", "at", "on", "near", "inside", "outside", "under", "over", "beside", "behind",
            "between",
        ]) {
            (Role::Location, true)
        } else if prep.in_set(&["to", "into", "onto", "toward", "towards"]) {
            (Role::Destination, false)
        } else if prep.is("from") {
            (Role::Source, false)
        } else if matches!(kind, Kind::Communication | Kind::Belief | Kind::Knowledge)
            && prep.in_set(&["about", "of"])
        {
            (Role::Content, false)
        } else {
            return None;
        };
        let mut argument = self.argument(object, role, mentions);
        if whole_phrase {
            argument.span = self.span[i];
        }
        Some(argument)
    }

    fn proposition(
        &self,
        clause: Clause,
        mentions: &[CharacterMention],
        scope: bool,
    ) -> Proposition {
        let i = clause.index;
        let kind = self.kind(i);
        let predicate = self.tokens[i].span;
        let mut arguments = Vec::new();
        if let Some(subject) = clause.subject {
            let role = if self.tokens[subject].dependency == Dep::PassiveSubject {
                Role::Patient
            } else {
                match kind {
                    Kind::State => Role::Subject,
                    Kind::Communication => Role::Speaker,
                    Kind::Knowledge | Kind::Belief | Kind::Goal | Kind::Intention => {
                        Role::Experiencer
                    }
                    Kind::Action | Kind::StateChange | Kind::Commitment | Kind::Resolution => {
                        Role::Agent
                    }
                }
            };
            let mut argument = self.argument(subject, role, mentions);
            if scope
                && self.tokens[i].dependency == Dep::RelativeClause
                && self.token(subject).in_set(&["who", "which", "that"])
            {
                argument.entity = self.entity(self.tokens[i].head, mentions);
            }
            arguments.push(argument);
        }
        for j in self.children(i) {
            let role = match self.tokens[j].dependency {
                Dep::Object => match kind {
                    Kind::State => Role::State,
                    Kind::Communication
                        if object_control(self.token(i))
                            && self.dependent(i, &[Dep::OpenComplement]).is_some() =>
                    {
                        Role::Recipient
                    }
                    Kind::Belief
                    | Kind::Knowledge
                    | Kind::Intention
                    | Kind::Goal
                    | Kind::Commitment
                    | Kind::Resolution => Role::Content,
                    _ => Role::Theme,
                },
                Dep::Predicate if kind == Kind::State => Role::State,
                Dep::IndirectObject if self.tokens[j].kind == SyntaxKind::Nominal => {
                    Role::Recipient
                }
                Dep::Complement | Dep::OpenComplement => Role::Content,
                Dep::Temporal => Role::Time,
                Dep::Adverb if temporal(self.token(j)) => Role::Time,
                Dep::Preposition | Dep::AgentPhrase | Dep::IndirectObject => {
                    arguments.extend(self.preposition(j, kind, mentions));
                    continue;
                }
                _ => continue,
            };
            let mut argument = self.argument(j, role, mentions);
            if scope
                && self.tokens[i].dependency == Dep::RelativeClause
                && self.token(j).in_set(&["whom", "who", "which", "that"])
            {
                argument.entity = self.entity(self.tokens[i].head, mentions);
            } else if scope
                && self.token(j).in_set(&[
                    "himself",
                    "herself",
                    "itself",
                    "myself",
                    "yourself",
                    "themselves",
                ])
            {
                argument.entity = clause
                    .subject
                    .and_then(|subject| self.entity(subject, mentions));
            }
            arguments.push(argument);
        }
        arguments.sort_unstable_by_key(|arg| (arg.span, arg.role));
        let rule = match (self.tokens[i].dependency, kind) {
            (Dep::OpenComplement | Dep::Complement, _) => PropositionRule::Complement,
            (Dep::Conjunct, _) => PropositionRule::Coordinated,
            (_, Kind::State) => PropositionRule::Copular,
            (_, _) if clause.modality != Modality::Actual => PropositionRule::Auxiliary,
            (_, _) if clause.factuality == Factuality::Directive => PropositionRule::Imperative,
            _ => PropositionRule::Finite,
        };
        Proposition {
            kind,
            rule,
            span: self.span[i],
            predicate,
            arguments,
            qualifiers: Vec::new(),
            polarity: if clause.denied {
                Polarity::Denied
            } else {
                Polarity::Asserted
            },
            factuality: clause.factuality,
            modality: clause.modality,
            speaker: None,
            listener: None,
            utterance: None,
        }
    }

    pub(in crate::heuristic) fn decode(
        &self,
        document: &mut DocumentAnalysis,
        inference: SyntaxInference,
    ) {
        let joint = inference == SyntaxInference::Joint;
        let scope = inference != SyntaxInference::Independent;
        let mut clauses = vec![None; self.tokens.len()];
        let mut propositions = Vec::new();
        let mut links = Vec::new();
        for &i in &self.order {
            if !self.is_predicate(i) {
                continue;
            }
            let clause = self.clause(i, &clauses, inference);
            let mut prop = self.proposition(clause, &document.mentions, scope);
            if scope && self.question(i) {
                prop.factuality = Factuality::Question;
            }
            let clause = Clause {
                factuality: prop.factuality,
                ..clause
            };
            if let Some(parent) = clause.governor {
                self.add_link(i, parent, &clauses, &mut links);
            }
            clauses[i] = Some(clause);
            propositions.push(prop);
        }
        propositions.sort_unstable_by_key(|p| p.predicate);
        if joint {
            self.reconcile(&mut propositions, document);
            links.append(&mut document.proposition_links);
        }
        document.propositions = propositions;
        document.proposition_links = links;
    }

    fn question(&self, i: usize) -> bool {
        self.children(i).any(|j| self.token(j).is("?"))
    }

    fn add_link(
        &self,
        i: usize,
        parent: usize,
        clauses: &[Option<Clause>],
        links: &mut Vec<PropositionLink>,
    ) {
        let from = self.tokens[i].span;
        let to = self.tokens[parent].span;
        let dep = self.tokens[i].dependency;
        if matches!(dep, Dep::Complement | Dep::OpenComplement) && self.tokens[i].head == parent {
            links.push(PropositionLink {
                kind: Link::Content,
                from: to,
                to: from,
                cue: self.marker(i).map_or(to, |j| self.tokens[j].span),
            });
        } else if dep == Dep::Clause && self.tokens[i].head == parent {
            let Some((kind, reverse, cue)) = self.relation(i) else {
                return;
            };
            if self.token(self.marker(i).unwrap_or(i)).is("unless")
                || kind == Link::Cause
                    && from[0] > to[0]
                    && clauses[parent].is_some_and(|clause| clause.denied)
            {
                return;
            }
            links.push(PropositionLink {
                kind,
                from: if reverse { to } else { from },
                to: if reverse { from } else { to },
                cue,
            });
        }
    }

    fn reconcile(&self, selected: &mut Vec<Proposition>, document: &mut DocumentAnalysis) {
        let mut fallback = Vec::new();
        for mut native in document.propositions.drain(..) {
            if let Ok(i) = selected.binary_search_by_key(&native.predicate, |p| p.predicate) {
                let parsed = &mut selected[i];
                if native.kind == Kind::StateChange {
                    native.factuality = parsed.factuality;
                    native.modality = parsed.modality;
                    native.polarity = parsed.polarity;
                    *parsed = native;
                } else {
                    for grounded in native.arguments.iter().filter(|argument| {
                        argument.entity.is_some()
                            && matches!(
                                argument.role,
                                Role::Agent
                                    | Role::Patient
                                    | Role::Speaker
                                    | Role::Experiencer
                                    | Role::Subject
                            )
                    }) {
                        if parsed.arguments.iter().any(|a| a.role == grounded.role) {
                            continue;
                        }
                        if let Some(temporal) = parsed
                            .arguments
                            .iter_mut()
                            .find(|a| a.role == Role::Time && a.span == grounded.span)
                        {
                            *temporal = grounded.clone();
                        }
                    }
                    if parsed.factuality == Factuality::Asserted && !actual_assertion(&native) {
                        if native.factuality != Factuality::Asserted
                            && native.factuality != Factuality::Directive
                        {
                            parsed.factuality = native.factuality;
                        }
                        if parsed.modality == Modality::Actual {
                            parsed.modality = native.modality;
                        }
                    }
                }
            } else {
                let i = selected.partition_point(|p| p.predicate[1] <= native.predicate[0]);
                let overlaps = selected
                    .get(i)
                    .is_some_and(|p| p.predicate[0] < native.predicate[1]);
                if !overlaps
                    && (self
                        .tokens
                        .binary_search_by_key(&native.predicate, |t| t.span)
                        .is_err()
                        || native.rule == PropositionRule::SpeechTag)
                {
                    fallback.push(native);
                }
            }
        }
        selected.extend(fallback);
        selected.sort_unstable_by_key(|p| p.predicate);
    }
}
