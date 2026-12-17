//! French pack. All names and sentences are invented.
use narrative_graph::{
    analyze_document, extract_candidate_triples, DocumentAnalysis, Gender, Language, MentionKind,
    Options, TripleCandidate,
};

fn opts() -> Options {
    Options {
        language: Language::French,
        ..Options::default()
    }
}

fn extract(text: &str) -> Vec<TripleCandidate> {
    extract_candidate_triples(text, &opts()).expect("extraction failed")
}

fn analyze(text: &str) -> DocumentAnalysis {
    analyze_document(text, &opts()).expect("analysis failed")
}

fn has(c: &[TripleCandidate], s: &str, r: &str, o: &str) -> bool {
    c.iter()
        .any(|t| t.subject == s && t.relation == r && t.object == o)
}

fn speakers(text: &str) -> Vec<Option<String>> {
    analyze(text)
        .dialogue
        .lines
        .iter()
        .map(|line| line.speaker.clone())
        .collect()
}

fn named(names: &[&str]) -> Vec<Option<String>> {
    names.iter().map(|n| Some(n.to_string())).collect()
}

#[test]
fn kinship_nouns_yield_their_relation() {
    for (text, s, r, o) in [
        ("Élodie est la sœur de Marc.", "élodie", "sister_of", "marc"),
        ("Bruno est le père de Lucie.", "bruno", "father_of", "lucie"),
        ("Rose est la mère de Tom.", "rose", "mother_of", "tom"),
        (
            "Rose est la grand-mère de Tom.",
            "rose",
            "grandmother_of",
            "tom",
        ),
        ("Yves était l'oncle de Marc.", "yves", "uncle_of", "marc"),
        ("Pia est la cousine d'Élodie.", "pia", "cousin_of", "élodie"),
        (
            "Marthe est la femme de Bruno.",
            "marthe",
            "wife_of",
            "bruno",
        ),
        ("Bruno est le fils de Rose.", "bruno", "son_of", "rose"),
        (
            "Bruno est le frère du Dr Marc.",
            "bruno",
            "brother_of",
            "dr_marc",
        ),
        (
            "Élodie, la sœur de Marc, arriva tard.",
            "élodie",
            "sister_of",
            "marc",
        ),
    ] {
        let c = extract(text);
        assert_eq!(c.len(), 1, "{text:?} yielded {c:?}");
        assert!(has(&c, s, r, o), "{text:?} yielded {c:?}");
    }
}

#[test]
fn a_negated_kinship_claim_is_not_asserted() {
    assert!(extract("Élodie n'est pas la sœur de Marc.").is_empty());
    assert!(extract("Élodie n’est pas la sœur de Marc.").is_empty());
}

#[test]
fn plural_kinship_yields_a_triple() {
    let c = extract("Élodie et Marc sont frères.");
    assert!(
        has(&c, "élodie", "sibling_of", "marc") || has(&c, "élodie", "brother_of", "marc"),
        "{c:?}"
    );
}

#[test]
fn verb_rules_yield_marriage_work_and_mentoring() {
    for text in [
        "Élodie épousa Marc.",
        "Élodie s'est mariée avec Marc.",
        "Élodie est mariée à Marc.",
    ] {
        let c = extract(text);
        assert!(
            has(&c, "marc", "spouse_of", "élodie") || has(&c, "élodie", "spouse_of", "marc"),
            "{text}"
        );
    }
    assert!(has(
        &extract("Marc travaille chez Delmas."),
        "marc",
        "works_at",
        "delmas"
    ));
    assert!(has(
        &extract("Marc, qui travaille chez Delmas, arriva."),
        "marc",
        "works_at",
        "delmas"
    ));
    assert!(has(
        &extract("Élodie mentore Marc."),
        "élodie",
        "mentors",
        "marc"
    ));
}

#[test]
fn speech_verbs_attribute_guillemet_quotes() {
    let text = "«Viens ici», dit Marc. «Pourquoi ?», demanda Élodie.";
    assert_eq!(speakers(text), named(&["marc", "élodie"]));
    // Narrow no-break space and no-break space inside the guillemets.
    let text = "«\u{202F}Viens ici\u{202F}», dit Marc. «\u{00A0}Pourquoi\u{00A0}?\u{00A0}», demanda Élodie.";
    assert_eq!(speakers(text), named(&["marc", "élodie"]));
}

#[test]
fn speech_verbs_attribute_curly_quotes() {
    let text = "“Je ne veux pas”, répondit Élodie. “Alors je pars”, cria Marc.";
    assert_eq!(speakers(text), named(&["élodie", "marc"]));
}

#[test]
fn inversion_tags_attribute_the_speaker() {
    assert_eq!(
        speakers("« Viens », répondit Élodie. « Non », dit Marc."),
        named(&["élodie", "marc"])
    );
    for text in [
        "M. Duval entra. « Bonjour », dit-il.",
        "M. Duval entra. « Bonjour », s'écria-t-il.",
        "M. Duval entra. « Bonjour », dit M. Duval.",
        "M. Duval entra. « Bonjour », dit-il.",
    ] {
        assert_eq!(speakers(text), named(&["m_duval"]), "{text:?}");
    }
    let text = "Mme Ibert sourit. « Viens », s'écria-t-elle.";
    assert_eq!(speakers(text), named(&["mme_ibert"]));
}

#[test]
fn an_incise_inside_the_guillemets_names_the_speaker() {
    assert_eq!(speakers("« Oui, dit Marc, je viens. »"), named(&["marc"]));
    assert_eq!(
        speakers("Mme Ibert sourit. « Oui, dit-elle, je viens. »"),
        named(&["mme_ibert"])
    );
    assert_eq!(
        speakers("« Oui, dit Marc, je viens. » « Non, répondit Élodie, reste. »"),
        named(&["marc", "élodie"])
    );
}

#[test]
fn dash_dialogue_marks_speaker_turns() {
    let text = "— Viens ici, dit Marc.\n— Pourquoi ? demanda Élodie.\n— Parce que.\n";
    let found = speakers(text);
    assert!(found.len() >= 2, "{found:?}");
    assert_eq!(found[0].as_deref(), Some("marc"));
    assert_eq!(found[1].as_deref(), Some("élodie"));
    let text = "— Viens ici, dit Marc.\n\n— Pourquoi ? demanda Élodie.\n";
    assert_eq!(speakers(text), named(&["marc", "élodie"]));
}

#[test]
fn honorific_names_are_one_character_with_gender() {
    let doc = analyze("M. Duval vit Mme Ibert. Mlle Rey arriva. Docteur Mathis partit.");
    let gender = |id: &str| {
        doc.characters
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{id} missing in {:?}", doc.characters))
            .gender
    };
    assert_eq!(gender("m_duval"), Some(Gender::Masculine));
    assert_eq!(gender("mme_ibert"), Some(Gender::Feminine));
    assert_eq!(gender("mlle_rey"), Some(Gender::Feminine));
    assert_eq!(gender("docteur_mathis"), Some(Gender::Masculine));
}

#[test]
fn a_subject_pronoun_resolves_by_gender() {
    for (text, id) in [
        ("M. Duval vit Mme Ibert. Elle sourit.", "mme_ibert"),
        ("Mme Ibert vit M. Duval. Il sourit.", "m_duval"),
    ] {
        let pronouns: Vec<_> = analyze(text)
            .mentions
            .into_iter()
            .filter(|m| m.kind == MentionKind::Pronoun)
            .map(|m| m.id)
            .collect();
        assert_eq!(pronouns, [id], "{text:?}");
    }
}

#[test]
fn a_sentence_initial_article_is_not_a_name() {
    let doc = analyze("Le frère de Marc arriva. La mère d'Élodie sortit.");
    let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["marc", "élodie"]);
}

#[test]
fn english_pack_is_unchanged_by_the_french_pack() {
    let en = extract_candidate_triples("Élodie is Marc's sister.", &Options::default()).unwrap();
    assert!(has(&en, "élodie", "sister_of", "marc"));
    assert!(extract("Élodie is Marc's sister.").is_empty());
}

#[test]
fn bcp47_tags_select_the_reader() {
    for (tag, language) in [
        ("fr", Some(Language::French)),
        ("fr-CA", Some(Language::French)),
        ("FR_be", Some(Language::French)),
        ("french", Some(Language::French)),
    ] {
        assert_eq!(Language::from_tag(tag), language, "{tag:?}");
    }
    assert_eq!(Language::French.tag(), "fr");
}

#[test]
fn french_section_labels_are_headings_not_names() {
    let doc = analyze(
        "Chapitre 3\n\nÉlodie ouvrit la porte. Marc la regarda en silence.\n\n\
         CHAPITRE IV\n\nInès arriva.\n\nÉpilogue\n\nLéa partit.\n\nPrologue\n\nNoé dormit.\n",
    );
    let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
    assert!(
        !ids.iter()
            .any(|id| id.contains("prologue") || id.contains("chapitre") || id.contains("iv")),
        "{ids:?}"
    );
    assert!(ids.contains(&"inès") && ids.contains(&"noé"), "{ids:?}");
}

#[test]
fn speech_resumes_after_an_incise_until_the_paragraph_ends() {
    // French goes back to speech after “dit Marc.” without a new dash; other dash languages do not.
    let text = "— Bon, dit Marc. On y va ?\n\nIl partit.\n";
    let doc = analyze(text);
    let line = &doc.dialogue.lines[0];
    assert_eq!(line.speaker.as_deref(), Some("marc"));
    assert!(line.span[1] > text.find("On y va").unwrap(), "{line:?}");
    assert!(line.span[1] < text.find("partit").unwrap(), "{line:?}");
}
