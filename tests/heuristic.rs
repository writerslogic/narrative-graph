use narrative_graph::heuristic::extract_entities;
use narrative_graph::{
    extract_aggregates, extract_candidate_triples, find_conflicts, ConflictKind, Options, Polarity,
    Rejection, TripleCandidate,
};
use std::collections::BTreeSet;

fn extract(text: &str) -> Vec<TripleCandidate> {
    extract_candidate_triples(text, &Options::default()).expect("extraction failed")
}

fn has(candidates: &[TripleCandidate], subject: &str, relation: &str, object: &str) -> bool {
    candidates
        .iter()
        .any(|c| c.subject == subject && c.relation == relation && c.object == object)
}

#[test]
fn a_simple_statement_yields_exactly_its_triple() {
    for (text, subject, relation, object) in [
        ("Elena is Marco's sister.", "elena", "sister_of", "marco"),
        ("Marco mentors Dev.", "marco", "mentors", "dev"),
        ("Dev works at the Archive.", "dev", "works_at", "archive"),
        (
            "Elena is Marco's older sister.",
            "elena",
            "sister_of",
            "marco",
        ),
        ("Elena was mentored by Marco.", "marco", "mentors", "elena"),
        ("Marco mentors Elena.", "marco", "mentors", "elena"),
        (
            "Elena is Marco's grandmother.",
            "elena",
            "grandmother_of",
            "marco",
        ),
    ] {
        let candidates = extract(text);
        assert_eq!(candidates.len(), 1, "{text:?} yielded {candidates:?}");
        assert!(
            has(&candidates, subject, relation, object),
            "{text:?} yielded {candidates:?}"
        );
    }
}

#[test]
fn each_relation_form_yields_its_triple() {
    for (text, subject, relation, object) in [
        ("Elena was Marco's sister.", "elena", "sister_of", "marco"),
        (
            "Mrs. Manson Mingott's father was Bob Spicer.",
            "bob_spicer",
            "father_of",
            "manson_mingott",
        ),
        (
            "Bob Spicer, old Mrs. Manson Mingott's father, came to the house.",
            "bob_spicer",
            "father_of",
            "manson_mingott",
        ),
        (
            "Newland Archer, the husband of Ellen Olenska, said nothing.",
            "newland_archer",
            "husband_of",
            "ellen_olenska",
        ),
        (
            "Struthers was the guardian of Ellen Olenska.",
            "struthers",
            "guardian_of",
            "ellen_olenska",
        ),
        (
            "Lady Catherine de Bourgh, widow of Sir Lewis de Bourgh, said nothing.",
            "catherine_de_bourgh",
            "widow_of",
            "lewis_de_bourgh",
        ),
        (
            "De Souza is Marco's sister.",
            "de_souza",
            "sister_of",
            "marco",
        ),
    ] {
        let candidates = extract(text);
        assert!(
            has(&candidates, subject, relation, object),
            "{text:?} yielded {candidates:?}"
        );
    }
}

#[test]
fn text_that_states_no_relation_yields_nothing() {
    for text in [
        "",
        "The quick brown fox jumps over the lazy dog.",
        "Elena visited Marco's sister.",
        "Elena killed Marco's brother.",
        "Elena knew Marco's mother.",
        "Elena hated Marco's friend.",
        "Elena, unlike Marco's brother, stayed.",
        "Elena, who visited Marco's sister, left before dawn.",
        "Dev, and Marco's sister, waited at the gate.",
        "Elena is Marco's master key.",
        "Elena is Marco's student union.",
        "Elena is Marco's friend's sister.",
        "Dev and Elena are Marco's cousins.",
        "Elena is not Marco's sister.",
        "Elena was never Marco's wife.",
        "Elena could be Marco's sister.",
        "Elena might be Marco's daughter.",
        "Newland Archer was not the husband of Ellen Olenska.",
        "Elena did not mentor Marco.",
        "Elena never mentored Marco.",
        "Elena no longer works at the Archive.",
        "Elena does not work at the Archive.",
        "Elena refused to mentor Marco.",
        "Elena hoped to mentor Marco.",
        "Elena wanted to work at the Archive.",
        "Did Elena mentor Marco?",
        "Mrs. Bennet joined the Archive.\n\nShe works at it.",
        "Mrs. Bennet joined the Archive. Nothing happened. She works at it.",
    ] {
        let candidates = extract(text);
        assert!(candidates.is_empty(), "{text:?} yielded {candidates:?}");
    }
}

#[test]
fn a_relation_is_not_read_past_the_possessed_phrase() {
    for (text, relation, object) in [
        (
            "Elena is Marco's dog, and she has a sister.",
            "sister_of",
            None,
        ),
        (
            "Elena's mother was Marco's sister.",
            "mother_of",
            Some("elena"),
        ),
        (
            "Elena, the sister of Marco's wife, arrived late.",
            "sister_of",
            Some("marco"),
        ),
    ] {
        let candidates = extract(text);
        assert!(
            !candidates
                .iter()
                .any(|c| c.relation == relation && object.map_or(true, |o| c.object == o)),
            "{text:?} yielded {candidates:?}"
        );
    }
}

#[test]
fn statements_in_sequence_yield_every_triple() {
    let candidates =
        extract("Elena is Marco's sister. Marco mentors Dev, who works at the Archive.");
    assert!(
        has(&candidates, "elena", "sister_of", "marco"),
        "{candidates:?}"
    );
    assert!(
        has(&candidates, "marco", "mentors", "dev"),
        "{candidates:?}"
    );
    assert!(
        has(&candidates, "dev", "works_at", "archive"),
        "{candidates:?}"
    );
}

#[test]
fn a_resolved_pronoun_yields_clean_distinct_referents() {
    let candidates = extract("Elena is Marco's sister and she mentors Dev.");
    assert!(
        candidates.iter().all(|c| c.subject != c.object),
        "self-relation emitted: {candidates:?}"
    );
    assert!(
        candidates
            .iter()
            .all(|c| !c.subject.contains('\'') && !c.object.contains('\'')),
        "possessive clitic leaked into an entity name: {candidates:?}"
    );
}

#[test]
fn a_capitalized_pronoun_is_never_a_graph_node() {
    for text in [
        "She is Marco's sister.",
        "Elena said that She is Marco's sister.",
        "Elena arrived. She is Marco's student.",
        "Elena said, \"She is Marco's student.\"",
    ] {
        let candidates = extract(text);
        assert!(
            candidates
                .iter()
                .all(|c| c.subject != "she" && c.object != "she"),
            "a pronoun became a graph node in {text:?}: {candidates:?}"
        );
    }
}

#[test]
fn test_confidence_threshold() {
    let text = "Elena is Marco's sister. Marco mentors Dev.";
    let opts = Options {
        min_confidence: Some(0.8),
        ..Default::default()
    };

    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");

    for candidate in &candidates {
        assert!(candidate.confidence >= 0.8, "candidate confidence too low");
    }
}

#[test]
fn an_invalid_threshold_is_rejected_even_for_empty_text() {
    for threshold in [-0.1, 1.1, f32::NAN] {
        let opts = Options {
            min_confidence: Some(threshold),
            ..Default::default()
        };
        for text in ["", "Elena is Marco's sister."] {
            assert!(
                extract_candidate_triples(text, &opts).is_err(),
                "{threshold} {text:?}"
            );
        }
    }
}

#[test]
fn test_deduplication() {
    let text = "Marco mentors Dev. Marco mentors Dev again.";
    let opts = Options::default();
    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");

    let marco_dev_count = candidates
        .iter()
        .filter(|c| c.subject == "marco" && c.relation == "mentors" && c.object == "dev")
        .count();

    assert_eq!(marco_dev_count, 1, "should deduplicate identical triples");
}

#[test]
fn test_subject_matched_at_its_own_mention_not_an_earlier_substring() {
    let text = "Devon greeted Dev, who works at the Archive.";
    let opts = Options::default();
    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");

    let dev_works_at = candidates
        .iter()
        .find(|c| c.subject == "dev" && c.relation == "works_at");
    assert!(
        dev_works_at.is_some(),
        "\"Dev\" must match its own mention, not the \"Dev\" inside \"Devon\": {candidates:?}"
    );
}

#[test]
fn test_entity_whose_lowercase_changes_byte_length() {
    let text = "İstanbul mentors Dev.";
    let opts = Options::default();
    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");

    let mentors = candidates
        .iter()
        .find(|c| c.relation == "mentors" && c.object == "dev");
    assert!(
        mentors.is_some(),
        "relation lost to a lowercase byte-length shift: {candidates:?}"
    );
}

#[test]
fn test_span_covers_both_mentions_and_opens_on_the_first() {
    // A multi-word entity's `text` is rebuilt with single spaces, so compare
    // against the source with its own whitespace collapsed.
    fn collapse(s: &str) -> String {
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    for text in [
        "Elena is Marco's sister.",
        "Marco mentors Dev.",
        "Dev works at the Archive.",
        "Mary\nJane mentors Dev.",
        "Mary  Jane mentors Dev.",
        "Mary Jane mentors Jane.",
    ] {
        let opts = Options::default();
        let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");
        assert!(!candidates.is_empty(), "no candidates for {text:?}");

        for candidate in &candidates {
            let [start, end] = candidate.span;
            assert!(
                text.is_char_boundary(start) && text.is_char_boundary(end),
                "non-char-boundary span {:?} for {text:?}",
                candidate.span
            );
            let covered = collapse(&text[start..end]);
            assert!(
                covered.contains(&candidate.subject.replace('_', " ")),
                "span {covered:?} does not cover the subject {:?}",
                candidate.subject
            );
            assert!(
                covered.contains(&candidate.object.replace('_', " ")),
                "span {covered:?} does not cover the object {:?}",
                candidate.object
            );
            assert!(
                covered.starts_with(&candidate.subject.replace('_', " "))
                    || covered.starts_with(&candidate.object.replace('_', " ")),
                "span {covered:?} does not open on either mention"
            );
        }
    }
}

#[test]
fn test_pipeline_never_panics_and_spans_stay_valid() {
    let alphabet = [
        "Elena",
        "Marco",
        "Dev",
        "Jane",
        "Mary Jane",
        "Devon",
        "İstanbul",
        "the Archive",
        "is",
        "mentors",
        "works",
        "at",
        "who",
        "'s",
        "sister",
        "brother",
        " ",
        ",",
        ".",
        "!",
        "she",
        "her",
        "they",
        "—",
        "é",
        "\u{1F600}",
    ];
    let mut state: u64 = 0x2545F4914F6CDD1D;
    for _ in 0..20000 {
        let mut s = String::new();
        let len = (state % 16) as usize;
        for _ in 0..len {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            s.push_str(alphabet[(state >> 33) as usize % alphabet.len()]);
            s.push(' ');
        }
        let opts = Options::default();
        let candidates = extract_candidate_triples(&s, &opts).expect("extraction failed");
        for candidate in &candidates {
            let [start, end] = candidate.span;
            assert!(
                start <= end && end <= s.len(),
                "span out of range for {s:?}"
            );
            assert!(
                s.is_char_boundary(start) && s.is_char_boundary(end),
                "non-char-boundary span for {s:?}"
            );
        }
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
    }
}

#[test]
fn test_span_covers_the_token_that_licensed_the_relation() {
    let text = "Elena is Marco's sister.";
    let opts = Options::default();
    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");

    assert_eq!(candidates.len(), 1);
    assert_eq!(
        &text[candidates[0].span[0]..candidates[0].span[1]],
        "Elena is Marco's sister"
    );
}

#[test]
fn test_a_referent_mentioned_twice_yields_both_relations() {
    let text = "Elena is Marco's sister and Marco mentors Elena.";
    let opts = Options::default();
    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");

    assert_eq!(candidates.len(), 2);
    assert!(candidates
        .iter()
        .any(|c| c.subject == "elena" && c.relation == "sister_of" && c.object == "marco"));
    assert!(candidates
        .iter()
        .any(|c| c.subject == "marco" && c.relation == "mentors" && c.object == "elena"));
}

#[test]
fn test_social_stance_scores_below_stated_kinship() {
    let opts = Options::default();
    let kin =
        extract_candidate_triples("Elena is Marco's sister.", &opts).expect("extraction failed");
    let stance =
        extract_candidate_triples("Elena is Marco's friend.", &opts).expect("extraction failed");

    assert_eq!(kin.len(), 1);
    assert_eq!(stance.len(), 1);
    assert_eq!(stance[0].relation, "friend_of");
    assert!(
        stance[0].confidence < kin[0].confidence,
        "stance {} should score below kinship {}",
        stance[0].confidence,
        kin[0].confidence
    );
}

#[test]
fn test_every_lexicon_noun_yields_a_distinctly_attributed_rule() {
    let opts = Options::default();

    for (noun, relation) in [
        ("sister", "sister_of"),
        ("employer", "employer_of"),
        ("apprentice", "apprentice_of"),
        ("husband", "husband_of"),
        ("rival", "rival_of"),
    ] {
        let text = format!("Elena is Marco's {noun}.");
        let candidates = extract_candidate_triples(&text, &opts).expect("extraction failed");

        assert_eq!(candidates.len(), 1, "no candidate for {text:?}");
        assert_eq!(candidates[0].relation, relation);
        assert_eq!(candidates[0].rule, format!("possessive-{noun}-pattern"));
    }
}

#[test]
fn test_a_noun_and_a_verb_for_one_relation_share_a_label() {
    let opts = Options::default();
    let noun =
        extract_candidate_triples("Elena is Marco's mentor.", &opts).expect("extraction failed");
    let verb = extract_candidate_triples("Elena mentors Marco.", &opts).expect("extraction failed");

    assert_eq!(noun.len(), 1);
    assert_eq!(verb.len(), 1);
    assert_eq!(noun[0].relation, verb[0].relation);
    assert_eq!(noun[0].subject, verb[0].subject);
    assert_eq!(noun[0].object, verb[0].object);
    assert_ne!(noun[0].rule, verb[0].rule);
}

#[test]
fn test_a_reported_possessive_does_not_claim_the_reporter() {
    let opts = Options::default();
    let candidates = extract_candidate_triples("Dev believed Elena was Marco's sister.", &opts)
        .expect("extraction failed");

    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].subject, "elena");
    assert_eq!(candidates[0].object, "marco");
}

#[test]
fn test_a_sentence_opener_is_not_folded_into_the_mention() {
    let opts = Options::default();

    for text in [
        "But Elena mentors Marco.",
        "And Elena mentors Marco.",
        "When Elena mentors Marco, things change.",
        "She left. But Elena mentors Marco.",
    ] {
        let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");
        assert_eq!(candidates.len(), 1, "{text:?} yielded {candidates:?}");
        assert_eq!(candidates[0].subject, "elena", "{text:?}");
    }
}

#[test]
fn test_a_given_name_that_reads_as_a_function_word_survives() {
    let opts = Options::default();

    for (text, subject) in [
        ("May Vance is Marco's sister.", "may_vance"),
        ("Will Vance is Marco's sister.", "will_vance"),
        ("Grace Vance is Marco's sister.", "grace_vance"),
    ] {
        let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");
        assert_eq!(candidates.len(), 1, "{text:?} yielded {candidates:?}");
        assert_eq!(candidates[0].subject, subject, "{text:?}");
    }
}

#[test]
fn test_a_trailing_particle_is_not_folded_into_the_mention() {
    let aliases = std::collections::BTreeMap::new();

    for text in [
        "Elena van derided Marco.",
        "Catherine de, Marco's sister, said nothing.",
    ] {
        let mentions = extract_entities(text, &aliases);
        let first = &mentions[0];
        assert!(
            !first.text.contains(' '),
            "a dangling particle was folded into {first:?} from {text:?}"
        );
        assert_eq!(
            &text[first.start..first.end],
            first.text,
            "the mention's offsets do not bound its own text"
        );
    }
}

#[test]
fn test_a_title_is_not_part_of_the_identity() {
    let aliases = std::collections::BTreeMap::new();

    for (text, surface, expected) in [
        (
            "the Right Honourable Lady Catherine de Bourgh spoke",
            "Right Honourable Lady Catherine de Bourgh",
            "catherine_de_bourgh",
        ),
        (
            "Lady Catherine de Bourgh spoke",
            "Lady Catherine de Bourgh",
            "catherine_de_bourgh",
        ),
        (
            "Catherine de Bourgh spoke",
            "Catherine de Bourgh",
            "catherine_de_bourgh",
        ),
        (
            "Sir Lewis de Bourgh spoke",
            "Sir Lewis de Bourgh",
            "lewis_de_bourgh",
        ),
        ("Mr. Percy Cahill spoke", "Mr Percy Cahill", "percy_cahill"),
    ] {
        let mentions = extract_entities(text, &aliases);
        assert_eq!(mentions[0].normalized, expected, "from {text:?}");
        assert_eq!(mentions[0].text, surface, "from {text:?}");
    }
}

#[test]
fn test_a_title_in_front_of_one_name_word_is_kept() {
    let aliases = std::collections::BTreeMap::new();

    for (text, expected) in [
        ("Miss Darcy spoke", "miss_darcy"),
        ("Mr. Darcy spoke", "mr_darcy"),
        ("Mrs. Charles spoke", "mrs_charles"),
        ("Lady de Bourgh spoke", "lady_de_bourgh"),
        ("the Colonel spoke", "colonel"),
    ] {
        let mentions = extract_entities(text, &aliases);
        assert_eq!(mentions[0].normalized, expected, "from {text:?}");
    }
}

#[test]
fn test_a_nickname_byname_or_suffix_stays_inside_its_name() {
    let aliases = std::collections::BTreeMap::new();

    for (text, expected) in [
        (
            "James \u{201C}Bones\u{201D} Orsick spoke",
            "james_bones_orsick",
        ),
        ("William (Bill) Brandle spoke", "william_bill_brandle"),
        ("Aldric the Bold spoke", "aldric_the_bold"),
        ("Haldor the Second spoke", "haldor_the_second"),
        ("Tariq al-Tarrow spoke", "tariq_al-tarrow"),
        ("Leila bint Dunfrey spoke", "leila_bint_dunfrey"),
        ("Ada Tarrow, Ph.D., spoke", "ada_tarrow_ph.d"),
    ] {
        let mentions = extract_entities(text, &aliases);
        assert_eq!(mentions.len(), 1, "from {text:?}");
        assert_eq!(mentions[0].normalized, expected, "from {text:?}");
        assert_eq!(
            text[mentions[0].end..].trim_start_matches(['.', ',']),
            " spoke"
        );
    }
    for text in [
        "Brett the Count laughed",
        "\u{201C}James,\u{201D} Orsick said",
        "Aldric, Haldor and Corvin left",
    ] {
        assert!(extract_entities(text, &aliases).len() > 1, "from {text:?}");
    }
}

#[test]
fn test_a_style_qualifier_alone_is_not_a_title() {
    let aliases = std::collections::BTreeMap::new();

    for (text, expected) in [
        ("Right Whale Bay is far south", "right_whale_bay"),
        ("Most Holy Redeemer stands there", "most_holy_redeemer"),
    ] {
        let mentions = extract_entities(text, &aliases);
        assert_eq!(mentions[0].normalized, expected, "from {text:?}");
    }
}

fn lexicon(pairs: &[(&str, &str)]) -> Options {
    Options {
        aliases: pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect(),
        ..Options::default()
    }
}

#[test]
fn test_a_lowercase_alias_key_becomes_a_mention() {
    let opts = lexicon(&[("the detective", "marcus")]);
    let candidates = extract_candidate_triples("The detective is Ms. Chen's brother.", &opts)
        .expect("extraction failed");

    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].subject, "marcus");
    assert_eq!(candidates[0].relation, "brother_of");
    assert_eq!(candidates[0].object, "ms_chen");
}

#[test]
fn test_a_lexicon_key_matches_either_case_and_an_exact_key_still_does_not() {
    let opts = lexicon(&[("the detective", "marcus"), ("Ms Chen", "chen")]);
    let candidates =
        extract_candidate_triples("Elena knew the detective was Ms. Chen's brother.", &opts)
            .expect("extraction failed");

    let found = candidates
        .iter()
        .find(|c| c.relation == "brother_of")
        .expect("the mid-sentence lexicon phrase was not matched");
    assert_eq!(found.subject, "marcus");
    assert_eq!(found.object, "chen");
}

#[test]
fn test_a_lexicon_match_never_replaces_a_detected_mention() {
    let opts = lexicon(&[("detective", "marcus")]);
    let candidates = extract_candidate_triples("Detective Marcus is Elena's brother.", &opts)
        .expect("extraction failed");

    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].subject, "detective_marcus");
}

#[test]
fn test_the_longest_lexicon_key_claims_the_phrase() {
    let opts = lexicon(&[("the detective", "marcus"), ("detective", "someone_else")]);
    let candidates = extract_candidate_triples("The detective is Elena's brother.", &opts)
        .expect("extraction failed");

    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].subject, "marcus");
}

#[test]
fn test_a_lexicon_key_does_not_match_inside_a_word() {
    let opts = lexicon(&[("the detective", "marcus")]);
    let candidates = extract_candidate_triples("The detectives are Elena's brothers.", &opts)
        .expect("extraction failed");

    assert!(
        candidates.iter().all(|c| c.subject != "marcus"),
        "a lexicon key matched inside a longer word: {candidates:?}"
    );
}

#[test]
fn test_a_lexicon_mention_offsets_address_the_source_text() {
    let aliases = std::collections::BTreeMap::from([
        ("the i\u{307}stanbul agent".to_string(), "kemal".to_string()),
        ("the detective".to_string(), "marcus".to_string()),
    ]);
    let text = "The \u{130}stanbul agent told the detective everything.";
    let mentions = extract_entities(text, &aliases);

    for mention in &mentions {
        assert_eq!(
            &text[mention.start..mention.end],
            mention.text,
            "the mention's offsets do not bound its own text: {mention:?}"
        );
    }
    assert!(
        mentions.iter().any(|m| m.normalized == "marcus"),
        "the phrase past the multi-byte character was not matched: {mentions:?}"
    );
    assert!(
        mentions.iter().all(|m| m.normalized != "kemal"),
        "a key overlapping the run it contains replaced it: {mentions:?}"
    );
}

#[test]
fn test_a_lexicon_mention_resolves_a_pronoun() {
    let aliases =
        std::collections::BTreeMap::from([("the detective".to_string(), "marcus".to_string())]);
    let text = "The detective said he was Elena's brother.";
    let mentions = extract_entities(text, &aliases);

    let pronoun = mentions
        .iter()
        .find(|m| m.text == "he")
        .expect("the pronoun was dropped");
    assert_eq!(pronoun.normalized, "marcus");
}

#[test]
fn test_the_nearest_mention_keeps_the_pronoun() {
    let aliases =
        std::collections::BTreeMap::from([("the detective".to_string(), "marcus".to_string())]);
    let text = "The detective told Elena she was wrong.";
    let mentions = extract_entities(text, &aliases);

    let pronoun = mentions
        .iter()
        .find(|m| m.text == "she")
        .expect("the pronoun was dropped");
    assert_eq!(pronoun.normalized, "elena");
}

#[test]
fn test_a_lexicon_key_covering_a_pronoun_replaces_it() {
    let aliases =
        std::collections::BTreeMap::from([("her ladyship".to_string(), "catherine".to_string())]);
    let text = "Her ladyship is Elizabeth's aunt.";
    let mentions = extract_entities(text, &aliases);

    assert!(
        mentions.iter().all(|m| m.text != "her"),
        "the pronoun and the lexicon mention both stand: {mentions:?}"
    );
    assert!(
        mentions.iter().any(|m| m.normalized == "catherine"),
        "the lexicon mention was dropped with the pronoun: {mentions:?}"
    );
}

#[test]
fn test_a_lexicon_mention_is_the_antecedent_when_nothing_else_precedes() {
    let aliases =
        std::collections::BTreeMap::from([("the detective".to_string(), "marcus".to_string())]);
    let text = "the detective knew she was late.";
    let mentions = extract_entities(text, &aliases);

    let pronoun = mentions
        .iter()
        .find(|m| m.text == "she")
        .expect("the pronoun was dropped");
    assert_eq!(pronoun.normalized, "marcus");
}

#[test]
fn a_rejection_suppresses_only_the_triple_it_names() {
    let text = "Elena is Marco's sister. Marco mentors Dev.";
    let opts = Options {
        rejections: vec![Rejection {
            subject: "elena".into(),
            relation: "sister_of".into(),
            object: "marco".into(),
        }],
        ..Default::default()
    };
    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");

    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].relation, "mentors");
}

#[test]
fn a_rejection_is_directional_and_exact() {
    let text = "Elena is Marco's sister.";
    for wrong in [
        Rejection {
            subject: "marco".into(),
            relation: "sister_of".into(),
            object: "elena".into(),
        },
        Rejection {
            subject: "elena".into(),
            relation: "brother_of".into(),
            object: "marco".into(),
        },
    ] {
        let opts = Options {
            rejections: vec![wrong],
            ..Default::default()
        };
        let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");
        assert_eq!(
            candidates.len(),
            1,
            "a near-miss rejection suppressed a claim it does not name"
        );
    }
}

#[test]
fn a_rejection_keys_on_the_relation_the_caller_saw() {
    let text = "Elena is Marco's sister.";
    let with_ontology = || Options {
        ontology: [("sister_of".to_string(), "sibling".to_string())]
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let rejected = |relation: &str| Options {
        rejections: vec![Rejection {
            subject: "elena".into(),
            relation: relation.into(),
            object: "marco".into(),
        }],
        ..with_ontology()
    };
    let mapped = with_ontology();
    assert_eq!(
        extract_candidate_triples(text, &mapped).unwrap()[0].relation,
        "sibling"
    );
    assert!(extract_candidate_triples(text, &rejected("sibling"))
        .unwrap()
        .is_empty());
    assert_eq!(
        extract_candidate_triples(text, &rejected("sister_of"))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn one_fact_stated_three_ways_yields_one_aggregate_with_three_spans() {
    let text = "Elena is Marco's sister. Marco mentors Dev. \
                Elena, the sister of Marco, left. Elena is Marco's sister.";
    let opts = Options::default();

    let aggregates = extract_aggregates(text, &opts).expect("extraction failed");
    let sisterhood = aggregates
        .iter()
        .find(|a| a.relation == "sister_of")
        .expect("no sister_of aggregate");

    assert_eq!(sisterhood.subject, "elena");
    assert_eq!(sisterhood.object, "marco");
    assert_eq!(sisterhood.spans.len(), 3);
    assert_eq!(
        sisterhood.rules,
        vec!["possessive-sister-pattern", "of-genitive-sister-pattern"]
    );

    for pair in sisterhood.spans.windows(2) {
        assert!(pair[0][0] <= pair[1][0]);
    }
    for span in &sisterhood.spans {
        assert!(text.get(span[0]..span[1]).is_some());
    }

    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");
    let one = candidates
        .iter()
        .filter(|c| c.relation == "sister_of")
        .count();
    assert_eq!(one, 1);
}

#[test]
fn repetition_does_not_raise_an_aggregate_confidence() {
    let once = "Elena is Marco's sister.";
    let thrice = "Elena is Marco's sister. Elena is Marco's sister. Elena is Marco's sister.";
    let opts = Options::default();

    let a = &extract_aggregates(once, &opts).unwrap()[0];
    let b = &extract_aggregates(thrice, &opts).unwrap()[0];

    assert_eq!(b.spans.len(), 3);
    assert_eq!(a.confidence, b.confidence);
}

#[test]
fn aggregates_are_ordered_by_where_the_story_states_them() {
    let text = "Elena is Marco's enemy. Dev works at the Archive. Elena is Marco's ally.";
    let opts = Options::default();

    let aggregates = extract_aggregates(text, &opts).expect("extraction failed");
    let order: Vec<&str> = aggregates.iter().map(|a| a.relation.as_str()).collect();
    assert_eq!(order, vec!["enemy_of", "works_at", "ally_of"]);

    let candidates = extract_candidate_triples(text, &opts).expect("extraction failed");
    let alphabetical: Vec<(&str, &str)> = candidates
        .iter()
        .map(|c| (c.subject.as_str(), c.relation.as_str()))
        .collect();
    assert_eq!(
        alphabetical,
        vec![
            ("dev", "works_at"),
            ("elena", "ally_of"),
            ("elena", "enemy_of")
        ]
    );
}

#[test]
fn an_empty_passage_aggregates_to_nothing() {
    let opts = Options::default();
    assert!(extract_aggregates("", &opts).unwrap().is_empty());
    assert!(extract_aggregates("Nothing relational here.", &opts)
        .unwrap()
        .is_empty());
}

#[test]
fn a_denial_is_recorded_as_the_opposite_claim_not_dropped() {
    let opts = Options::default();

    for text in [
        "Elena is not Marco's sister.",
        "Elena isn't Marco's sister.",
        "Elena is not the sister of Marco.",
    ] {
        let aggregates = extract_aggregates(text, &opts).expect("extraction failed");
        assert_eq!(aggregates.len(), 1, "no denial recorded for {text:?}");
        assert_eq!(aggregates[0].polarity, Polarity::Denied, "for {text:?}");
        assert_eq!(aggregates[0].relation, "sister_of");

        assert!(extract_candidate_triples(text, &opts).unwrap().is_empty());
    }
}

#[test]
fn a_conditional_denial_settles_nothing_and_is_not_a_denial() {
    let opts = Options::default();

    for text in [
        "If Elena is not Marco's sister, nothing follows.",
        "Elena might not be Marco's sister.",
        "Did Elena mentor Marco?",
        "Marco refused to mentor Dev.",
    ] {
        assert!(
            extract_aggregates(text, &opts).unwrap().is_empty(),
            "suspended text produced a claim: {text:?}"
        );
    }
}

#[test]
fn a_passage_asserting_and_denying_one_fact_is_flagged_with_both_spans() {
    let text = "Elena is Marco's sister. Later, Elena is not Marco's sister.";
    let opts = Options::default();

    let conflicts = find_conflicts(text, &opts).expect("extraction failed");
    assert_eq!(conflicts.len(), 1);

    let conflict = &conflicts[0];
    assert_eq!(conflict.kind, ConflictKind::Denial);
    assert_eq!(conflict.left.polarity, Polarity::Asserted);
    assert_eq!(conflict.right.polarity, Polarity::Denied);
    assert!(conflict.left.spans[0][0] < conflict.right.spans[0][0]);
    for aggregate in [&conflict.left, &conflict.right] {
        let span = aggregate.spans[0];
        assert!(text.get(span[0]..span[1]).is_some());
    }
}

#[test]
fn two_compatible_facts_about_one_pair_are_not_a_conflict() {
    let opts = Options::default();

    for text in [
        "Elena is Marco's sister. Elena is Marco's student.",
        "Elena is Marco's enemy. Later, Elena is Marco's ally.",
    ] {
        assert!(
            find_conflicts(text, &opts).unwrap().is_empty(),
            "invented a conflict in {text:?}"
        );
    }
}

#[test]
fn one_person_cannot_have_two_mothers() {
    let opts = Options::default();

    let conflicts = find_conflicts("Elena is Dev's mother. Sofia is Dev's mother.", &opts).unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, ConflictKind::Cardinality);
    assert_eq!(conflicts[0].left.subject, "elena");
    assert_eq!(conflicts[0].right.subject, "sofia");

    let siblings =
        find_conflicts("Elena is Dev's mother. Elena is Marco's mother.", &opts).unwrap();
    assert!(siblings.is_empty());

    let many = find_conflicts("Elena is Dev's sister. Sofia is Dev's sister.", &opts).unwrap();
    assert!(many.is_empty());
}

#[test]
fn a_pronoun_opening_a_sentence_can_take_the_previous_sentence_referent() {
    let text = "The Archive hired Elena. \
                Elena said she would start at the Archive. \
                She works at it.";
    let candidates =
        extract_candidate_triples(text, &Options::default()).expect("extraction failed");
    let works_at = candidates
        .iter()
        .find(|c| c.subject == "elena" && c.object == "archive")
        .unwrap_or_else(|| panic!("no cross-sentence relation: {candidates:?}"));
    assert!(text.get(works_at.span[0]..works_at.span[1]).is_some());
}

#[test]
fn two_pronouns_in_one_sentence_do_not_take_the_same_referent() {
    let aggregates = extract_aggregates(
        "Mrs. Bennet joined the Archive. She works at it.",
        &Options::default(),
    )
    .expect("extraction failed");

    assert!(aggregates.iter().all(|a| a.subject != a.object));
    assert!(
        aggregates
            .iter()
            .any(|a| a.subject == "mrs_bennet" && a.object == "archive"),
        "{aggregates:?}"
    );
}

#[test]
fn a_typographic_apostrophe_separates_a_mention_as_a_straight_one_does() {
    let opts = Options::default();
    let curly = extract_candidate_triples("Elena is Blanche\u{2019}s sister.", &opts).unwrap();
    let straight = extract_candidate_triples("Elena is Blanche's sister.", &opts).unwrap();

    assert_eq!(straight.len(), 1);
    assert_eq!(straight[0].object, "blanche");
    assert!(curly.iter().all(|c| !c.object.contains('\u{2019}')));
}

#[test]
fn a_cross_sentence_pronoun_agrees_in_gender() {
    let text = "Mr. Darcy watched Mrs. Bennet. She works at the Archive.";
    let candidates =
        extract_candidate_triples(text, &Options::default()).expect("extraction failed");

    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].subject, "mrs_bennet");
    assert_eq!(candidates[0].object, "archive");
}

#[test]
fn a_personal_pronoun_does_not_take_a_thing_and_it_does_not_take_a_person() {
    let text = "Mr. Darcy entered the Archive. He works at it.";
    let candidates =
        extract_candidate_triples(text, &Options::default()).expect("extraction failed");

    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].subject, "mr_darcy");
    assert_eq!(candidates[0].object, "archive");

    let mismatched = "Mr. Darcy entered the Archive. She works at it.";
    let none = extract_candidate_triples(mismatched, &Options::default()).unwrap();
    assert!(
        none.iter()
            .all(|c| c.subject != "mr_darcy" && c.subject != "archive"),
        "{none:?}"
    );
}

#[test]
fn an_unestablished_capital_is_not_a_referent() {
    let text = "Penned in haste, the letter reached Mr. Darcy. He works at the Archive.";
    let candidates =
        extract_candidate_triples(text, &Options::default()).expect("extraction failed");

    assert!(
        candidates.iter().all(|c| c.subject != "behind"),
        "linked a pronoun to a sentence-opening word: {candidates:?}"
    );
    assert!(
        candidates.iter().any(|c| c.subject == "mr_darcy"),
        "{candidates:?}"
    );
}

#[test]
fn a_plural_pronoun_never_links_across_a_sentence() {
    let text = "Mr. Darcy entered the Archive. They work at it.";
    let candidates =
        extract_candidate_triples(text, &Options::default()).expect("extraction failed");

    assert!(
        candidates.iter().all(|c| c.subject != "mr_darcy"),
        "a plural pronoun claimed a single referent: {candidates:?}"
    );
}

#[test]
fn a_comma_ends_a_name_so_a_list_is_not_one_person() {
    let text = "Dev, Marco's younger brother, left early.";
    let found = extract_candidate_triples(text, &Options::default()).expect("extraction failed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (&*found[0].subject, &*found[0].relation, &*found[0].object),
        ("dev", "brother_of", "marco")
    );
    let names: Vec<_> = extract_entities("Nora, Dev and Marco came.", &Default::default())
        .into_iter()
        .map(|e| e.normalized)
        .collect();
    assert_eq!(names, ["nora", "dev", "marco"]);
}

#[test]
fn a_relation_is_not_read_across_a_quotation_mark() {
    for text in [
        "\"Papa's stuck at work,\" Nora says.",
        "\"Marco,\" Elena said, \"married Nora.\"",
        "Cass said, \"He married Dev.\"",
    ] {
        let found = extract_aggregates(text, &Options::default()).expect("extraction failed");
        assert!(found.is_empty(), "{text}: {found:?}");
    }
    let spoken = extract_aggregates(
        "\"Elena is Marco's sister,\" Dev said.",
        &Options::default(),
    )
    .expect("extraction failed");
    assert_eq!(spoken.len(), 1);
}

#[test]
fn a_vocative_inside_speech_is_not_the_speaker_a_pronoun_names() {
    let text = "\"Thanks, Cass,\" she says. Then she kisses Hollis.";
    let found = extract_aggregates(text, &Options::default()).expect("extraction failed");
    assert!(
        found.iter().all(|a| a.subject != "cass"),
        "the listener was taken for the speaker: {found:?}"
    );
}

#[test]
fn a_sentence_opener_is_not_a_pronoun_antecedent() {
    let text = "Then she married Dev.";
    let found = extract_aggregates(text, &Options::default()).expect("extraction failed");
    assert!(found.iter().all(|a| a.subject != "then"), "{found:?}");
}

#[test]
fn a_phrase_rule_reads_only_the_exact_window_between_the_mentions() {
    let opts = Options::default();
    let claims = |text: &str| {
        extract_aggregates(text, &opts)
            .expect("extraction failed")
            .into_iter()
            .map(|a| (a.subject, a.relation, a.object, a.polarity))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        claims("Nora married Dev."),
        [(
            "nora".into(),
            "spouse_of".into(),
            "dev".into(),
            Polarity::Asserted
        )]
    );
    assert_eq!(
        claims("Nora never married Dev."),
        [(
            "nora".into(),
            "spouse_of".into(),
            "dev".into(),
            Polarity::Denied
        )]
    );
    for text in [
        "Nora met her friend Dev.",
        "Nora wanted to marry Dev.",
        "If Nora married Dev, she left.",
        "Did Nora marry Dev?",
        "Nora met Dev's sister.",
        "Nora loves Paris.",
        "Nora owns Dev.",
    ] {
        assert!(claims(text).is_empty(), "{text}: {:?}", claims(text));
    }
}

#[test]
fn a_narrator_context_resolves_the_first_person_outside_speech_only() {
    use narrative_graph::extract_aggregates_in;
    use narrative_graph::heuristic::Context;

    let context = Context::default().with_narrator("wren");
    let opts = Options::default();
    let found = extract_aggregates_in("I live with Cass.", &opts, &context).expect("failed");
    assert_eq!(found.len(), 1);
    assert_eq!(
        (&*found[0].subject, &*found[0].relation, &*found[0].object),
        ("wren", "lives_with", "cass")
    );
    assert!(extract_aggregates("I live with Cass.", &opts)
        .expect("failed")
        .is_empty());
    let spoken = extract_aggregates_in("\"I live with Cass,\" Marco says.", &opts, &context)
        .expect("failed");
    assert!(spoken.is_empty(), "{spoken:?}");
}

#[test]
fn a_conditional_suspends_its_own_clause_in_either_polarity() {
    let opts = Options::default();
    for text in [
        "If Elena is Marco's sister, the will is void.",
        "If Elena is not Marco's sister, the will stands.",
        "\"If Elena is Marco's sister, say so.\"",
    ] {
        let aggregates = extract_aggregates(text, &opts).unwrap();
        assert!(aggregates.is_empty(), "{text:?} yielded {aggregates:?}");
    }
    let candidates =
        extract_candidate_triples("Dev might stay; Elena is Marco's sister.", &opts).unwrap();
    assert_eq!(candidates.len(), 1, "{candidates:?}");
}

#[test]
fn the_one_subject_constraint_follows_the_rule_not_the_ontology_label() {
    let ontology = |pairs: &[(&str, &str)]| Options {
        ontology: pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        ..Default::default()
    };
    let cardinality = |text: &str, opts: &Options| {
        find_conflicts(text, opts)
            .unwrap()
            .iter()
            .filter(|c| c.kind == ConflictKind::Cardinality)
            .count()
    };
    let mothers = "Ann is Zoe's mother. Bea is Zoe's mother.";
    assert_eq!(
        cardinality(mothers, &ontology(&[("mother_of", "parent")])),
        1
    );
    let sisters = "Ann is Zoe's sister. Bea is Zoe's sister.";
    assert_eq!(
        cardinality(sisters, &ontology(&[("sister_of", "mother_of")])),
        0
    );
    let merged = "Ann is Zoe's mother. Bea is Zoe's sister. Ann is Zoe's sister.";
    let opts = ontology(&[("mother_of", "kin"), ("sister_of", "kin")]);
    assert_eq!(cardinality(merged, &opts), 0);
}

#[test]
fn analyze_returns_what_the_separate_calls_return() {
    let text = "Ann is Zoe's mother. Bea is Zoe's mother. Ann is not Zoe's mother. \
                Marco mentors Dev, who works at the Archive.";
    let opts = Options::default();
    let analysis = narrative_graph::analyze(text, &opts).unwrap();
    assert_eq!(
        format!("{:?}", analysis.candidates),
        format!("{:?}", extract_candidate_triples(text, &opts).unwrap())
    );
    assert_eq!(
        format!("{:?}", analysis.aggregates),
        format!("{:?}", extract_aggregates(text, &opts).unwrap())
    );
    assert_eq!(
        format!("{:?}", analysis.conflicts),
        format!("{:?}", find_conflicts(text, &opts).unwrap())
    );
    assert!(!analysis.conflicts.is_empty());
}

#[test]
fn an_apostrophe_before_a_capital_stays_inside_the_name() {
    for (text, subject) in [
        (
            "Goodwin O\u{2019}Leary is Eibhlín\u{2019}s grandson.",
            "goodwin_o\u{2019}leary",
        ),
        ("Liam O'Brien is Nora's brother.", "liam_o'brien"),
        (
            "Anne D\u{2019}Arcy is Blanche\u{2019}s sister.",
            "anne_d\u{2019}arcy",
        ),
    ] {
        let candidates = extract(text);
        assert_eq!(candidates.len(), 1, "{text}: {candidates:?}");
        assert_eq!(candidates[0].subject, subject, "{text}");
        assert!(!candidates[0].object.contains(['\'', '\u{2019}']), "{text}");
    }
}

#[test]
fn a_tagged_speaker_speaks_to_the_name_they_address() {
    let speaks = |text: &str| -> Vec<(String, String)> {
        extract(text)
            .into_iter()
            .filter(|c| c.relation == "speaks_to")
            .map(|c| (c.subject, c.object))
            .collect()
    };
    let pair = |s: &str, o: &str| vec![(s.to_string(), o.to_string())];

    assert_eq!(
        speaks("\u{201C}Cathy, are you busy this afternoon?\u{201D} asked Heathcliff.\n\u{201C}No,\u{201D} said Cathy.\n\u{201C}Why?\u{201D} asked Heathcliff."),
        pair("heathcliff", "cathy")
    );
    assert_eq!(
        speaks("\"Well, Emma,\" Knightley said. \"I am going.\"\n\"Go,\" said Emma.\n\"I will,\" Knightley said."),
        pair("knightley", "emma")
    );
    assert_eq!(
        speaks("\"I am tired,\" said Nora. \"Are you coming, Marco?\"\n\"Yes,\" said Marco.\n\"Good,\" said Nora."),
        pair("nora", "marco")
    );
    assert!(speaks("\"I saw Marco at the dock,\" said Nora.").is_empty());
    assert!(speaks("\"Marco!\" said Nora, and Elena said, \"Hush, Dev.\"").is_empty());
    assert!(speaks("\"Come, Lizzy,\" said Nora.\n\"Go,\" said Nora.").is_empty());
    assert!(speaks("\"Go,\" said Nora.\n\"Marco, wait.\"").is_empty());
}

#[test]
fn a_two_person_conversation_carries_its_speakers_across_untagged_turns() {
    let speaks = |text: &str| -> Vec<(String, String, [usize; 2])> {
        extract_aggregates(text, &Options::default())
            .expect("extraction failed")
            .into_iter()
            .filter(|a| a.relation == "speaks_to")
            .flat_map(|a| {
                let (s, o) = (a.subject, a.object);
                a.spans
                    .into_iter()
                    .map(move |span| (s.clone(), o.clone(), span))
            })
            .collect()
    };
    let said_in = |found: &[(String, String, [usize; 2])], text: &str, line: &str| {
        let start = text.find(line).expect("line in text");
        found
            .iter()
            .filter(|(_, _, span)| (start..start + line.len()).contains(&span[0]))
            .map(|(s, o, _)| (s.as_str().to_owned(), o.as_str().to_owned()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    };
    let pair = |s: &str, o: &str| vec![(s.to_string(), o.to_string())];
    let voices = "\nThe sun set.\nIt was late.\n\"Go,\" said Nora.\n\"No,\" said Marco.\n\"Go,\" said Nora.\n\"No,\" said Marco.";

    let text =
        format!("\"Are you coming?\" asked Nora.\n\"No,\" said Marco.\n\"Why not?\"{voices}");
    let found = speaks(&text);
    assert_eq!(
        said_in(&found, &text, "\"Why not?\""),
        pair("nora", "marco")
    );
    assert_eq!(
        said_in(&found, &text, "\"No,\" said Marco."),
        pair("marco", "nora")
    );

    let text = format!("\"Marco, are you coming?\" asked Nora.\n\"I am tired.\"{voices}");
    let found = speaks(&text);
    assert!(
        said_in(&found, &text, "\"I am tired.\"").is_empty(),
        "{found:?}"
    );
    let text = format!(
        "\"Marco, are you coming?\" asked Nora.\n\"I am tired.\"\n\"Then rest.\"\n\"I will,\" said Marco.{voices}"
    );
    let found = speaks(&text);
    assert_eq!(
        said_in(&found, &text, "\"I am tired.\""),
        pair("marco", "nora")
    );
    assert_eq!(
        said_in(&found, &text, "\"Then rest.\""),
        pair("nora", "marco")
    );

    let text = format!(
        "\"I went to the dock,\" said Nora, \"and then I waited.\n\"Marco, I came home.\"{voices}"
    );
    let found = speaks(&text);
    assert_eq!(
        said_in(&found, &text, "\"Marco, I came home.\""),
        pair("nora", "marco")
    );

    let text = format!("\"Are you coming?\" asked Nora.\n\"No,\" said Marco.\n\"Nor I,\" said Elena.\n\"Why not?\"\n\"Go,\" said Elena.{voices}");
    let found = speaks(&text);
    assert!(
        said_in(&found, &text, "\"Why not?\"").is_empty(),
        "{found:?}"
    );
}

#[test]
fn a_name_running_past_its_closing_quote_does_not_panic() {
    let bytes: &[u8] = b"E.E\x95\x02\nAA0\xff!,A!\x05\"A}E\xc2\xbb\xb3AA,AF\xfe\xff(,IFX(BFF(BS'\x00\x00\x00\x00\xf6\xc0\xbb.";
    let text = String::from_utf8_lossy(bytes);
    let opts = Options::default();
    extract_candidate_triples(&text, &opts).expect("extraction failed");
    extract_aggregates(&text, &opts).expect("aggregation failed");
    find_conflicts(&text, &opts).expect("conflict search failed");
}

#[test]
fn text_over_the_limit_is_rejected_before_analysis() {
    use narrative_graph::narrative_model::TEXT_LIMIT;
    use narrative_graph::{analyze, analyze_document, NarrativeGraphError};
    let text = " ".repeat(TEXT_LIMIT + 1);
    let opts = Options::default();
    for error in [
        extract_aggregates(&text, &opts).unwrap_err(),
        analyze(&text, &opts).unwrap_err(),
        analyze_document(&text, &opts).unwrap_err(),
    ] {
        assert!(matches!(
            error,
            NarrativeGraphError::TextTooLong { length, limit }
                if length == TEXT_LIMIT + 1 && limit == TEXT_LIMIT
        ));
    }
}

#[test]
fn only_a_blank_line_ends_a_capitalized_run() {
    let names = |text: &str| -> Vec<String> {
        extract_entities(text, &Default::default())
            .into_iter()
            .map(|m| m.normalized)
            .collect()
    };
    for newline in ["\n", "\r\n"] {
        let split = format!("CHAPTER ONE{newline}{newline}Mara walked home.");
        let found = names(&split);
        assert!(found.iter().any(|n| n == "mara"), "{found:?}");
        assert!(
            !found.iter().any(|n| n.contains("chapter_one_mara")),
            "{found:?}"
        );

        let wrapped = format!("Lady{newline}Corwin spoke.");
        let found = names(&wrapped);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("corwin"), "{found:?}");
    }
}

#[test]
fn person_evidence_overrides_the_name_list_class() {
    let opts = Options::default();
    let claims = |text: &str| {
        extract_aggregates(text, &opts)
            .expect("extraction failed")
            .into_iter()
            .map(|a| (a.subject, a.relation, a.object))
            .collect::<Vec<_>>()
    };
    let married = |a: &str, b: &str| (a.to_string(), "spouse_of".to_string(), b.to_string());
    let listed =
        claims("Orlando sang, and he smiled. Orlando ran, and he laughed. Orlando married Dev.");
    assert!(listed.contains(&married("orlando", "dev")), "{listed:?}");
    assert!(claims("Nora married Orlando.").is_empty());
}

#[test]
fn person_evidence_overrides_head_and_lead_classes() {
    let opts = Options::default();
    let claims = |text: &str| {
        extract_aggregates(text, &opts)
            .expect("extraction failed")
            .into_iter()
            .map(|a| (a.subject, a.relation, a.object))
            .collect::<Vec<_>>()
    };
    let found = claims(
        "Anne Hall sang, and she smiled. Anne Hall ran, and she laughed. \
         Tom Park sang, and he smiled. Tom Park ran, and he laughed. Anne Hall married Tom Park.",
    );
    assert!(
        found.contains(&("anne_hall".into(), "spouse_of".into(), "tom_park".into())),
        "{found:?}"
    );
    assert!(claims("Nora married Hyde Park.").is_empty());
    assert!(claims("Tom Park sang, and he smiled. Nora married Tom Park.").is_empty());
}
