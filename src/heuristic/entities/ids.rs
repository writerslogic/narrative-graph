//! One pass that keeps every id-bearing field of a document consistent with its character list.

use crate::types::{AggregateTriple, Analysis, Conflict, Dialogue, DocumentAnalysis};
use std::collections::{BTreeMap, BTreeSet};

/// Renames each `rename` key to its head and removes every `purge` id, including the character
/// entries of both. Records that cannot stand without a purged id are dropped; optional
/// references to it are cleared.
pub(crate) fn rewrite_ids(
    document: &mut DocumentAnalysis,
    rename: &BTreeMap<String, String>,
    purge: &BTreeSet<String>,
) {
    let renamed = |id: &mut String| {
        if let Some(head) = rename.get(id.as_str()) {
            id.clone_from(head);
        }
    };
    // Applied after renaming, so a head that is itself purged is purged too.
    let gone = |id: &str| purge.contains(id);
    let clear = |id: &mut Option<String>| {
        if let Some(value) = id {
            renamed(value);
            if gone(value) {
                *id = None;
            }
        }
    };
    document
        .characters
        .retain(|p| !rename.contains_key(&p.id) && !gone(&p.id));
    for profile in &mut document.characters {
        for link in &mut profile.family {
            renamed(&mut link.relative);
        }
        let own = profile.id.clone();
        profile
            .family
            .retain(|link| link.relative != own && !gone(&link.relative));
        profile
            .family
            .sort_by(|a, b| (&a.role, &a.relative).cmp(&(&b.role, &b.relative)));
        profile.family.dedup();
    }
    for m in &mut document.mentions {
        renamed(&mut m.id);
    }
    document.mentions.retain(|m| !gone(&m.id));
    for event in &mut document.events {
        renamed(&mut event.actor);
        clear(&mut event.target);
        if let Some(location) = &mut event.location {
            renamed(location);
        }
    }
    document.events.retain(|e| !gone(&e.actor));
    for proposition in &mut document.propositions {
        for argument in &mut proposition.arguments {
            clear(&mut argument.entity);
        }
        clear(&mut proposition.speaker);
        clear(&mut proposition.listener);
    }
    for fact in &mut document.knowledge {
        renamed(&mut fact.actor);
        clear(&mut fact.recipient);
        clear(&mut fact.topic);
    }
    document.knowledge.retain(|f| !gone(&f.actor));
    for lock in &mut document.locks {
        clear(&mut lock.actor);
    }
    for transfer in &mut document.transfers {
        renamed(&mut transfer.giver);
        renamed(&mut transfer.receiver);
    }
    document
        .transfers
        .retain(|t| !gone(&t.giver) && !gone(&t.receiver));
    for attribute in &mut document.attributes {
        renamed(&mut attribute.subject);
    }
    document.attributes.retain(|a| !gone(&a.subject));
    let mut lines = std::mem::take(&mut document.dialogue.lines);
    for line in &mut lines {
        let speaker_gone = line
            .speaker
            .as_deref()
            .is_some_and(|s| rename.get(s).map_or(gone(s), |head| gone(head)));
        clear(&mut line.speaker);
        if speaker_gone {
            line.tag_span = None;
            line.supplied = false;
            line.possible_speakers.clear();
        }
        for possible in &mut line.possible_speakers {
            renamed(&mut possible.speaker);
        }
        line.possible_speakers.retain(|p| !gone(&p.speaker));
        clear(&mut line.listener);
        if line.listener.is_some() && line.listener == line.speaker {
            line.listener = None;
        }
    }
    document.dialogue = Dialogue::from_lines(lines);

    for entry in &mut document.timeline {
        renamed(&mut entry.candidate.subject);
        renamed(&mut entry.candidate.object);
        clear(&mut entry.speaker);
    }
    document
        .timeline
        .retain(|e| !gone(&e.candidate.subject) && !gone(&e.candidate.object));
    rewrite_analysis(&mut document.analysis, rename, purge);
}

fn rewrite_analysis(
    analysis: &mut Analysis,
    rename: &BTreeMap<String, String>,
    purge: &BTreeSet<String>,
) {
    let renamed = |id: &mut String| {
        if let Some(head) = rename.get(id.as_str()) {
            id.clone_from(head);
        }
    };
    for c in &mut analysis.candidates {
        renamed(&mut c.subject);
        renamed(&mut c.object);
    }
    analysis
        .candidates
        .retain(|c| !purge.contains(&c.subject) && !purge.contains(&c.object));
    crate::heuristic::dedup_candidates(&mut analysis.candidates);

    let mut merged: BTreeMap<_, AggregateTriple> = BTreeMap::new();
    for mut a in std::mem::take(&mut analysis.aggregates) {
        renamed(&mut a.subject);
        renamed(&mut a.object);
        if purge.contains(&a.subject) || purge.contains(&a.object) {
            continue;
        }
        let key = (
            a.subject.clone(),
            a.relation.clone(),
            a.object.clone(),
            a.polarity,
        );
        match merged.get_mut(&key) {
            Some(into) => {
                into.confidence = into.confidence.max(a.confidence);
                into.reported &= a.reported;
                into.spans.extend(a.spans);
                into.spans.sort();
                for rule in a.rules {
                    if !into.rules.contains(&rule) {
                        into.rules.push(rule);
                    }
                }
            }
            None => {
                merged.insert(key, a);
            }
        }
    }
    let mut aggregates: Vec<AggregateTriple> = merged.values().cloned().collect();
    aggregates.sort_by(|a, b| {
        a.spans[0].cmp(&b.spans[0]).then_with(|| {
            (&a.subject, &a.relation, &a.object, a.polarity).cmp(&(
                &b.subject,
                &b.relation,
                &b.object,
                b.polarity,
            ))
        })
    });
    let side = |mut a: AggregateTriple| {
        renamed(&mut a.subject);
        renamed(&mut a.object);
        if purge.contains(&a.subject) || purge.contains(&a.object) {
            return None;
        }
        let key = (
            a.subject.clone(),
            a.relation.clone(),
            a.object.clone(),
            a.polarity,
        );
        merged.get(&key).cloned()
    };
    let conflicts = std::mem::take(&mut analysis.conflicts);
    analysis.conflicts = conflicts
        .into_iter()
        .filter_map(|c| {
            let (left, right) = (side(c.left)?, side(c.right)?);
            let same = (&left.subject, &left.relation, &left.object, left.polarity)
                == (
                    &right.subject,
                    &right.relation,
                    &right.object,
                    right.polarity,
                );
            (!same).then_some(Conflict {
                kind: c.kind,
                left,
                right,
            })
        })
        .collect();
    analysis.aggregates = aggregates;
}

#[cfg(test)]
mod tests {
    use super::rewrite_ids;
    use crate::types::{
        AggregateTriple, Conflict, ConflictKind, DialogueLine, EventCandidate, EventKind,
        FactOccurrence, Factuality, KnowledgeFact, KnowledgeKind, Modality, Polarity,
        RelationshipState, TripleCandidate,
    };
    use crate::{analyze_document, DocumentAnalysis, Options};
    use std::collections::{BTreeMap, BTreeSet};

    fn triple(subject: &str, object: &str, span: [usize; 2]) -> TripleCandidate {
        TripleCandidate {
            subject: subject.into(),
            relation: "friend_of".into(),
            object: object.into(),
            confidence: 0.5,
            span,
            rule: "r".into(),
        }
    }

    fn aggregate(subject: &str, object: &str, span: [usize; 2]) -> AggregateTriple {
        AggregateTriple {
            subject: subject.into(),
            relation: "friend_of".into(),
            object: object.into(),
            polarity: Polarity::Asserted,
            confidence: 0.5,
            spans: vec![span],
            rules: vec!["r".into()],
            reported: false,
        }
    }

    fn document() -> DocumentAnalysis {
        let mut doc = analyze_document("", &Options::default()).expect("empty text");
        doc.analysis.candidates = vec![
            triple("mr_voss", "nora", [0, 4]),
            triple("hush", "nora", [5, 9]),
        ];
        doc.analysis.aggregates = vec![
            aggregate("voss", "nora", [10, 14]),
            aggregate("mr_voss", "nora", [0, 4]),
            aggregate("hush", "nora", [5, 9]),
        ];
        doc.analysis.conflicts = vec![Conflict {
            kind: ConflictKind::Denial,
            left: aggregate("mr_voss", "nora", [0, 4]),
            right: aggregate("nora", "hush", [5, 9]),
        }];
        doc.timeline = vec![FactOccurrence {
            candidate: triple("mr_voss", "nora", [0, 4]),
            polarity: Polarity::Asserted,
            state: Some(RelationshipState::Friends),
            ends_state: false,
            calibrated_confidence: None,
            factuality: Factuality::Reported,
            modality: Modality::Actual,
            speaker: Some("mr_voss".into()),
            evidence: None,
        }];
        doc.events = vec![
            EventCandidate {
                actor: "hush".into(),
                kind: EventKind::Journey,
                target: Some("mr_voss".into()),
                location: None,
                span: [0, 4],
                trigger: [0, 4],
            },
            EventCandidate {
                actor: "nora".into(),
                kind: EventKind::Journey,
                target: None,
                location: Some("mr_voss".into()),
                span: [5, 9],
                trigger: [5, 9],
            },
        ];
        doc.knowledge = vec![KnowledgeFact {
            kind: KnowledgeKind::Told,
            actor: "nora".into(),
            recipient: Some("mr_voss".into()),
            topic: Some("hush".into()),
            span: [0, 4],
            content: [0, 4],
        }];
        doc.dialogue = crate::types::Dialogue::from_lines(vec![DialogueLine {
            speaker: Some("hush".into()),
            listener: Some("mr_voss".into()),
            span: [0, 5],
            spoken_spans: vec![[0, 5]],
            tag_span: Some([5, 9]),
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        }]);
        doc
    }

    #[test]
    fn renamed_and_purged_ids_leave_no_trace() {
        let mut doc = document();
        let rename = BTreeMap::from([("mr_voss".to_string(), "voss".to_string())]);
        let purge = BTreeSet::from(["hush".to_string()]);
        rewrite_ids(&mut doc, &rename, &purge);
        let dump = format!("{doc:?}");
        assert!(!dump.contains("\"mr_voss\""), "{dump}");
        assert!(!dump.contains("\"hush\""), "{dump}");
        assert_eq!(doc.relationship_history("voss", "nora").count(), 1);
        let merged: Vec<_> = doc.analysis.aggregates.iter().collect();
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].spans, [[0, 4], [10, 14]]);
        assert!(doc.analysis.conflicts.is_empty());
        assert_eq!(doc.dialogue.lines[0].speaker, None);
        assert_eq!(doc.dialogue.lines[0].tag_span, None);
        assert_eq!(doc.dialogue.lines[0].listener.as_deref(), Some("voss"));
        assert_eq!(doc.events.len(), 1);
        assert_eq!(doc.events[0].location.as_deref(), Some("voss"));
        assert_eq!(doc.knowledge[0].recipient.as_deref(), Some("voss"));
        assert_eq!(doc.knowledge[0].topic, None);
    }
}
