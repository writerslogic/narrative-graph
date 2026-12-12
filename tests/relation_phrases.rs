//! Invented passages only.

use narrative_graph::heuristic::Context;
use narrative_graph::{extract_aggregates_in, Options, Polarity};

fn relations(text: &str) -> Vec<(String, String, String, Polarity)> {
    extract_aggregates_in(text, &Options::default(), &Context::default())
        .expect("extraction failed")
        .into_iter()
        .map(|a| (a.subject, a.relation, a.object, a.polarity))
        .collect()
}

fn has(text: &str, subject: &str, relation: &str, object: &str, polarity: Polarity) -> bool {
    relations(text)
        .iter()
        .any(|r| r.0 == subject && r.1 == relation && r.2 == object && r.3 == polarity)
}

#[test]
fn hyphenated_qualifier_never_matches_the_bare_noun() {
    for (text, bare) in [
        ("Elena is Marco's ex-girlfriend.", "girlfriend_of"),
        ("Dev is Nora's half-brother.", "brother_of"),
        ("Iris is Cass's great-grandmother.", "grandmother_of"),
        ("Soren is Wren's ex-partner.", "partner_of"),
    ] {
        assert!(
            !relations(text).iter().any(|r| r.1 == bare),
            "{text} produced {bare}"
        );
    }
    assert!(has(
        "Ines is Dev's ex-wife.",
        "ines",
        "ex_wife_of",
        "dev",
        Polarity::Asserted
    ));
    assert!(has(
        "Elena is Marco's girlfriend.",
        "elena",
        "girlfriend_of",
        "marco",
        Polarity::Asserted
    ));
}
