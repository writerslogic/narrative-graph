use crate::heuristic::Emitted;
use crate::types::{
    AggregateTriple, Conflict, ConflictKind, Factuality, Polarity, TripleCandidate,
};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};

// Constraints survive aggregation only when every source rule supplies them.
#[derive(Clone, Copy)]
pub(crate) struct Constraints {
    single_filler: bool,
    ends_state: bool,
}

pub fn aggregate(candidates: Vec<Emitted>) -> (Vec<AggregateTriple>, Vec<Constraints>) {
    struct Evidence {
        confidence: f32,
        spans: Vec<[usize; 2]>,
        rules: Vec<String>,
        constraints: Constraints,
        reported: bool,
    }

    let mut merged: BTreeMap<(String, String, String, Polarity), Evidence> = BTreeMap::new();

    for Emitted {
        candidate,
        polarity,
        single_filler,
        ends_state,
        claim,
        ..
    } in candidates
    {
        let TripleCandidate {
            subject,
            relation,
            object,
            confidence,
            span,
            rule,
        } = candidate;
        let reported = claim.factuality != Factuality::Asserted;
        match merged.entry((subject, relation, object, polarity)) {
            Entry::Occupied(mut entry) => {
                let entry = entry.get_mut();
                entry.confidence = entry.confidence.max(confidence);
                entry.spans.push(span);
                entry.constraints.single_filler &= single_filler;
                entry.constraints.ends_state &= ends_state;
                entry.reported &= reported;
                if !entry.rules.contains(&rule) {
                    entry.rules.push(rule);
                }
            }
            Entry::Vacant(entry) => {
                entry.insert(Evidence {
                    confidence,
                    spans: vec![span],
                    rules: vec![rule],
                    constraints: Constraints {
                        single_filler,
                        ends_state,
                    },
                    reported,
                });
            }
        }
    }

    let mut aggregates: Vec<_> = merged
        .into_iter()
        .map(|((subject, relation, object, polarity), evidence)| {
            (
                AggregateTriple {
                    subject,
                    relation,
                    object,
                    polarity,
                    confidence: evidence.confidence,
                    spans: evidence.spans,
                    rules: evidence.rules,
                    reported: evidence.reported,
                },
                evidence.constraints,
            )
        })
        .collect();
    // Candidate spans arrive in document order within each aggregate.
    sort_by_first_span(&mut aggregates);
    aggregates.into_iter().unzip()
}

pub fn find_conflicts(
    aggregates: &[AggregateTriple],
    constraints: &[Constraints],
) -> Vec<Conflict> {
    debug_assert_eq!(aggregates.len(), constraints.len());
    let mut by_fact: HashMap<(&str, &str, &str), Vec<usize>> = HashMap::new();
    let mut by_slot: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (i, a) in aggregates.iter().enumerate() {
        by_fact
            .entry((&a.subject, &a.relation, &a.object))
            .or_default()
            .push(i);
        if a.polarity == Polarity::Asserted && constraints[i].single_filler {
            by_slot.entry((&a.relation, &a.object)).or_default().push(i);
        }
    }

    let mut pairs: Vec<(usize, usize, ConflictKind)> = Vec::new();
    for group in by_fact.values() {
        for (n, &i) in group.iter().enumerate() {
            for &j in &group[n + 1..] {
                if aggregates[i].polarity != aggregates[j].polarity
                    && !constraints[i].ends_state
                    && !constraints[j].ends_state
                {
                    pairs.push((i, j, ConflictKind::Denial));
                }
            }
        }
    }
    for group in by_slot.values() {
        for (n, &i) in group.iter().enumerate() {
            for &j in &group[n + 1..] {
                pairs.push((i, j, ConflictKind::Cardinality));
            }
        }
    }
    pairs.sort_unstable_by_key(|&(i, j, _)| (i, j));

    pairs
        .into_iter()
        .map(|(i, j, kind)| Conflict {
            kind,
            left: aggregates[i].clone(),
            right: aggregates[j].clone(),
        })
        .collect()
}

fn sort_by_first_span(aggregates: &mut [(AggregateTriple, Constraints)]) {
    aggregates.sort_by(|(a, _), (b, _)| {
        a.spans[0].cmp(&b.spans[0]).then_with(|| {
            (&a.subject, &a.relation, &a.object, a.polarity).cmp(&(
                &b.subject,
                &b.relation,
                &b.object,
                b.polarity,
            ))
        })
    });
}
