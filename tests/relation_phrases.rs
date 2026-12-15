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

#[test]
fn copula_and_negation_forms_reach_the_same_phrase_rule() {
    for (text, subject, relation, object, polarity) in [
        (
            "Alice married Bob.",
            "alice",
            "spouse_of",
            "bob",
            Polarity::Asserted,
        ),
        (
            "Alice was married to Bob.",
            "alice",
            "spouse_of",
            "bob",
            Polarity::Asserted,
        ),
        (
            "Alice had been married to Bob.",
            "alice",
            "spouse_of",
            "bob",
            Polarity::Asserted,
        ),
        (
            "Alice was not married to Bob.",
            "alice",
            "spouse_of",
            "bob",
            Polarity::Denied,
        ),
        (
            "Alice never married Bob.",
            "alice",
            "spouse_of",
            "bob",
            Polarity::Denied,
        ),
        (
            "Alice was never a member of the Riverside Book Club.",
            "alice",
            "member_of",
            "riverside_book_club",
            Polarity::Denied,
        ),
        (
            "Alice was a member of the Riverside Book Club.",
            "alice",
            "member_of",
            "riverside_book_club",
            Polarity::Asserted,
        ),
    ] {
        assert!(
            has(text, subject, relation, object, polarity),
            "{text}: {:?}",
            relations(text)
        );
    }
}

#[test]
fn accented_and_plain_fiance_spellings_agree() {
    for noun in ["fiance", "fiancee", "fiancé", "fiancée", "Fiancé"] {
        let text = format!("Elena was Marco's {noun}.");
        assert!(
            has(&text, "elena", "fiance_of", "marco", Polarity::Asserted),
            "{text}: {:?}",
            relations(&text)
        );
    }
}
