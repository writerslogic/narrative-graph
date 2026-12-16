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

fn facts(text: &str) -> Vec<(String, String, String)> {
    narrative_graph::analyze_document(text, &Options::default())
        .expect("analysis failed")
        .analysis
        .candidates
        .into_iter()
        .filter(|c| c.relation != "speaks_to")
        .map(|c| (c.subject, c.relation, c.object))
        .collect()
}

#[test]
fn a_verb_with_another_object_or_sense_states_no_relation() {
    for text in [
        // Another object.
        "Nora smiled. Nora feared for Marco. Marco slept.",
        "Nora saved Marco that errand. Marco slept.",
        "Nora dreaded all women except Elena. Elena slept.",
        "Dev obeyed, and Marco left. Nora slept.",
        // Another sense.
        "Nora beat Marco by five points. Marco slept.",
        "Nora taught Marco to be vain. Marco slept.",
        "Dev wanted work badly at Hale House. Hale House stood empty.",
        // Not stated as true.
        "Do not fancy that Nora loves Marco. Marco slept.",
        "Nora packed in case Marco married Elena. Elena slept.",
        // A description, a list and a relation of someone else.
        "Nora thanked her esteemed Mr. Hale. Mr. Hale bowed.",
        "Dev, a friend of her brother, met Nora. Nora slept.",
    ] {
        let found = facts(text);
        let wrong = [
            "fears",
            "protects",
            "obeys",
            "attacks",
            "teacher_of",
            "works_at",
            "loves",
            "spouse_of",
            "admires",
            "friend_of",
        ];
        assert!(
            found.iter().all(|f| !wrong.contains(&f.1.as_str())),
            "{text} {found:?}"
        );
    }
}

#[test]
fn a_clause_states_its_relation_however_it_is_arranged() {
    for (text, subject, relation, object) in [
        (
            "Marco, who had long admired Elena, stood up. Elena smiled.",
            "marco",
            "admires",
            "elena",
        ),
        (
            "Elena was betrayed by Marco. Marco fled.",
            "marco",
            "betrayed",
            "elena",
        ),
        (
            "Nora sat down. Her sister, Miss Orrin, had just come to live with her.",
            "miss_orrin",
            "sister_of",
            "nora",
        ),
        (
            "Dorin is brother to Lord Corwin.",
            "dorin",
            "brother_of",
            "lord_corwin",
        ),
        ("Nora thanked Dev. Dev bowed.", "nora", "thanks", "dev"),
    ] {
        let found = facts(text);
        let wanted = (
            subject.to_string(),
            relation.to_string(),
            object.to_string(),
        );
        assert!(found.contains(&wanted), "{text} {found:?}");
    }
}

#[test]
fn places_days_and_openers_are_nobody_to_love_or_meet() {
    let text = concat!(
        "Nora lived in Bath for years. Nora was fond of Bath. Dev stayed in Bath too. ",
        "Moreover, Dev trusted Nora. I met Colonel Vane Monday morning. Colonel Vane bowed.",
    );
    let document = narrative_graph::analyze_document(text, &Options::default()).unwrap();
    let ids: Vec<_> = document.characters.iter().map(|c| c.id.as_str()).collect();
    assert!(ids.contains(&"colonel_vane"), "{ids:?}");
    assert!(!ids.contains(&"moreover"), "{ids:?}");
    let found = facts(text);
    assert!(found.iter().all(|f| f.1 != "cares_for"), "{found:?}");
    assert!(
        found.contains(&("dev".into(), "trusts".into(), "nora".into())),
        "{found:?}"
    );
}

#[test]
fn knowing_what_someone_does_is_knowing_about_them() {
    for text in [
        "Nora knew Marco gave it away. Marco slept.",
        "Nora knew Marco and Elena were friends. Marco slept.",
    ] {
        let found = facts(text);
        let about = found.iter().any(|f| f.1 == "knows_about" && f.2 == "marco");
        assert!(about && found.iter().all(|f| f.1 != "knows"), "{found:?}");
    }
}

#[test]
fn striking_as_and_proposing_that_are_no_blow_and_no_courtship() {
    let text = concat!(
        "Nora met Dev and Elena. Dev struck Nora as a sulky fellow. ",
        "Elena proposed to Nora that they should walk home. Nora embraced Elena.",
    );
    let found = facts(text);
    assert!(
        found
            .iter()
            .all(|f| !["attacks", "proposed_to", "comforts"].contains(&f.1.as_str())),
        "{found:?}"
    );
    for (text, relation) in [
        ("Dev struck Nora as she turned to Elena.", "attacks"),
        ("Dev proposed to Nora in the garden.", "proposed_to"),
        ("Dev embraced Nora.", "embraces"),
    ] {
        let found = facts(text);
        assert!(
            found.contains(&("dev".into(), relation.into(), "nora".into())),
            "{text} {found:?}"
        );
    }
}

#[test]
fn the_words_around_a_person_can_turn_a_blow_or_a_feeling_into_something_else() {
    let text = concat!(
        "Nora met Dev and Elena. Dev struck Nora, oddly enough, as being tired. ",
        "Dev slapped Elena on the back. Nora raised Elena in her arms. ",
        "Not that Elena cared for Dev.",
    );
    let found = facts(text);
    for relation in ["attacks", "raised", "cares_for"] {
        assert!(
            found.iter().all(|f| f.1 != relation),
            "{relation} {found:?}"
        );
    }
}

#[test]
fn speech_after_a_dash_is_not_the_narrators() {
    let text = concat!(
        "I met Nora at the gate. I followed Nora home.\n\n",
        "--I trust Nora, said Dev.\n\nI walked on with Dev.",
    );
    let found = facts(text);
    assert!(
        found.iter().all(|f| f.1 != "trusts" || f.0 == "dev"),
        "{found:?}"
    );
}

#[test]
fn a_date_is_no_person_and_a_supposition_is_no_fact() {
    let text = concat!(
        "Dev met Nora and Elena Vane. On the first day of December Nora telephoned Dev. ",
        "On the 18th of June, Mr. Vane's acquaintance, Dev, called on Nora. ",
        "Suppose that Dev had followed Elena. Dev loved June Vane.",
    );
    let found = facts(text);
    assert!(
        found.contains(&("nora".into(), "contacts".into(), "dev".into())),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .all(|f| f.0 != "june" && f.2 != "june" && f.1 != "follows"),
        "{found:?}"
    );
    assert!(
        found.contains(&("dev".into(), "loves".into(), "june_vane".into())),
        "{found:?}"
    );
}
