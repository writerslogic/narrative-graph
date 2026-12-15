use narrative_graph::heuristic::extract_entities;
use narrative_graph::{analyze_document, DocumentAnalysis, MentionKind, Options};
use std::collections::BTreeMap;

fn read(text: &str) -> DocumentAnalysis {
    analyze_document(text, &Options::default()).unwrap()
}

fn names(text: &str) -> Vec<String> {
    extract_entities(text, &BTreeMap::new())
        .into_iter()
        .filter(|m| !m.pronoun)
        .map(|m| {
            assert_eq!(
                text[m.start..m.end]
                    .split_whitespace()
                    .map(|word| word.trim_matches(['_', '.']))
                    .collect::<Vec<_>>(),
                m.text.split_whitespace().collect::<Vec<_>>(),
            );
            m.text
        })
        .collect()
}

#[test]
fn ordinary_words_that_open_a_clause_are_not_names() {
    for (text, expected) in [
        ("Suddenly Rowan laughed.", vec!["Rowan"]),
        ("Supposedly Elena left.", vec!["Elena"]),
        ("She smiled!\u{2014}But Harriet slept.", vec!["Harriet"]),
        ("\u{201C}To Emma,\u{201D} he read.", vec!["Emma"]),
        ("Good heavens, Rowan thought.", vec!["Rowan"]),
        ("Nothing moved near Rowan.", vec!["Rowan"]),
        ("\"STOP!\" Ash shouted.", vec!["Ash"]),
        ("NEVER had Vane seen it.", vec!["Vane"]),
        (
            "Rowan met the Duke And Elena.",
            vec!["Rowan", "Duke", "Elena"],
        ),
        ("And Then Elena slept.", vec!["Elena"]),
        (
            "Isn't Elena here? DIDN'T Vane leave?",
            vec!["Elena", "Vane"],
        ),
        ("My dear Elena\n    Can we not meet?", vec!["Elena"]),
        ("They sailed for The Hague.", vec!["The Hague"]),
    ] {
        assert_eq!(names(text), expected, "{text}");
    }
}

#[test]
fn a_name_spans_its_whole_compound() {
    for (text, expected) in [
        (
            "Captain Vane waited at Saint Jude's Hospital.",
            vec!["Captain Vane", "Saint Jude's Hospital"],
        ),
        (
            "Rowan left Saint Jude\u{2019}s Hospital.",
            vec!["Rowan", "Saint Jude\u{2019}s Hospital"],
        ),
        (
            "Rowan served the House of Ash.",
            vec!["Rowan", "House of Ash"],
        ),
        (
            "Jean-Luc Mercer met Mary-Anne.",
            vec!["Jean-Luc Mercer", "Mary-Anne"],
        ),
        (
            "Rowan met Elena's Captain.",
            vec!["Rowan", "Elena", "Captain"],
        ),
        ("Rowan met the Duke of Ash.", vec!["Rowan", "Duke", "Ash"]),
    ] {
        assert_eq!(names(text), expected, "{text}");
    }
}

#[test]
fn headings_name_no_one() {
    let text = "CHAPTER ONE\n\nTHE CROWN AND THE ASH\n\nIn the hall Ash met Vane.\n\n\
                Part Two\n\nNorthwatch fell. Ash loved Vane.\n\n\
                CHAPTER III.\nTHE ARREST\n\nAsh slept.\n\n\
                CHAPTER 4. The Long Road.\n\nVane slept.";
    let document = read(text);
    let ids: Vec<_> = document.characters.iter().map(|c| c.id.as_str()).collect();
    assert!(ids.contains(&"ash") && ids.contains(&"vane"), "{ids:?}");
    for m in document
        .mentions
        .iter()
        .filter(|m| m.kind == MentionKind::Name)
    {
        let words = &text[m.span[0]..m.span[1]];
        assert!(["Ash", "Vane", "Northwatch"].contains(&words), "{words:?}");
    }
}

#[test]
fn a_house_is_where_someone_works_and_not_who_they_work_at() {
    let document = read("Rowan worked at the House of Ash. Ash loved Rowan.");
    let works: Vec<_> = document
        .timeline
        .iter()
        .filter(|f| f.candidate.relation == "works_at")
        .map(|f| f.candidate.object.as_str())
        .collect();
    assert_eq!(works, ["house_of_ash"]);
    assert!(document.characters.iter().all(|c| c.id != "house_of_ash"));
}

#[test]
fn a_surname_two_people_share_names_neither() {
    let text = "Dr. Rowan Mercer met the captain. Then Ash Mercer arrived with Ash's dog. \
                At dusk Mercer left for the coast.";
    let document = read(text);
    let at = text.rfind("Mercer").unwrap();
    let last = document.mentions.iter().find(|m| m.span[0] == at);
    assert!(last.map_or(true, |m| m.id == "mercer"), "{last:?}");
}

#[test]
fn a_registered_character_does_not_absorb_a_new_one_with_the_same_name() {
    let options = Options {
        aliases: BTreeMap::from([("Ash".to_string(), "ash_vane".to_string())]),
        ..Options::default()
    };
    let text = "Ash slept in the hall. Then Ash Mercer arrived. Ash Mercer loved Elena.";
    let document = analyze_document(text, &options).unwrap();
    let loves = document
        .timeline
        .iter()
        .find(|f| f.candidate.relation == "loves")
        .unwrap();
    assert_eq!(loves.candidate.subject, "ash_mercer");
    assert_eq!(document.mentions[0].id, "ash_vane");
}

#[test]
fn marks_and_contractions_bound_a_name() {
    for (text, expected) in [
        (
            "He read _Elena_, *Vane* and Elena\u{2026}",
            vec!["Elena", "Vane", "Elena"],
        ),
        (
            "Miss _Vane_ met \u{ab}Elena\u{bb}.",
            vec!["Miss Vane", "Elena"],
        ),
        ("She saw Elena/Vane.", vec!["Elena", "Vane"]),
        ("JUDY'S HOUSE burned.", vec!["JUDY'S HOUSE"]),
        ("She met Henry d'Arcy.", vec!["Henry d'Arcy"]),
        ("She met Judy O'Grady.", vec!["Judy O'Grady"]),
        ("They met I. M. Pei.", vec!["I M Pei"]),
        ("She joined the US Army.", vec!["US Army"]),
    ] {
        assert_eq!(names(text), expected, "{text}");
    }
}

fn ids(document: &DocumentAnalysis) -> Vec<&str> {
    document.characters.iter().map(|c| c.id.as_str()).collect()
}

#[test]
fn a_word_before_a_known_name_is_not_part_of_it() {
    let text = "Elena met Vane in the hall. He had already seen her, and already left. \
                Already Elena was gone. The poor horse slept; a poor dog barked. \
                Poor Elena wept. Vane saw Elena.";
    let document = read(text);
    assert_eq!(ids(&document), ["elena", "vane"]);
    let at = text.find("Already Elena").unwrap() + "Already ".len();
    assert!(document.mentions.iter().any(|m| m.span == [at, at + 5]));
}

#[test]
fn a_given_name_that_is_also_a_word_stays_in_the_name() {
    let text = "Will Ladislaw bowed. He will stay, and she will go. Then Will left. \
                Will Ladislaw slept while Ladislaw\u{2019}s dog barked.";
    let document = read(text);
    assert!(document
        .characters
        .iter()
        .any(|c| c.aliases.iter().any(|a| a == "Will Ladislaw")));
}

#[test]
fn an_epithet_does_not_rename_a_character() {
    let text = "John Vane left the old house. John met an old friend and an old dog. \
                Elena saw Old John again. Later John Vane slept.";
    let document = read(text);
    let john: Vec<_> = ids(&document)
        .into_iter()
        .filter(|id| id.contains("john"))
        .collect();
    assert_eq!(john, ["john_vane"]);

    let text = "Old Jolyon met Young Jolyon. The old dog and an old cat saw a young man and a \
                young girl. Jolyon slept. Then Old Jolyon left. Then Young Jolyon left.";
    let document = read(text);
    assert!(ids(&document).contains(&"young_jolyon"));

    let text = "Vane met Jerry at dusk. The young dog and a young cat slept. Then Young Jerry \
                came home. Vane saw Jerry wave at Young Jerry.";
    let document = read(text);
    assert!(ids(&document).contains(&"jerry"), "{:?}", ids(&document));
    assert!(ids(&document).contains(&"young_jerry"));
}

#[test]
fn shouted_words_name_only_known_characters() {
    let text = "Elena ran home. \u{201C}GIVE HER YOUR ARM, ELENA!\u{201D} cried Vane. \
                Elena and Vane OUGHT TO KNOW better. HELP ELENA NOW. Vane slept.";
    let document = read(text);
    assert_eq!(ids(&document), ["elena", "vane"]);
}

#[test]
fn an_article_is_part_of_how_a_described_character_is_named() {
    let text = "Elena feared the Invisible Man. Then the Invisible Man left. \
                Vane saw the Invisible Man at dusk.";
    let document = read(text);
    let man = document
        .characters
        .iter()
        .find(|c| c.id == "invisible_man")
        .unwrap();
    assert!(
        man.aliases.iter().any(|a| a == "the Invisible Man"),
        "{man:?}"
    );
}

#[test]
fn how_someone_speaks_is_not_who_speaks() {
    for text in [
        "Elena paused. \u{201C}Stay,\u{201D} she said, and after a few moments added, \u{201C}Go.\u{201D}",
        "Elena sat, and with a forced smile replied, \u{201C}Stay.\u{201D}",
        "Elena met Vane. He said aloud, \u{201C}Stay.\u{201D}",
        "Vane owned a novel called \u{201C}Middlemarch,\u{201D} and Elena read it.",
    ] {
        let document = read(text);
        assert!(
            ids(&document).iter().all(|id| ["elena", "vane"].contains(id)),
            "{text}: {:?}",
            ids(&document)
        );
    }
    let text =
        "\u{201C}Is that you?\u{201D} the concierge called. \u{201C}Yes,\u{201D} said Elena.";
    let document = read(text);
    assert_eq!(
        document.dialogue.lines[0].speaker.as_deref(),
        Some("the concierge")
    );
}

#[test]
fn every_character_is_mentioned() {
    let text = "Nora Vale met Ash Mercer in the hall. Nora smiled. Ash left. Nora slept.";
    let document = read(text);
    for character in &document.characters {
        assert!(
            document.mentions.iter().any(|m| m.id == character.id),
            "{character:?}"
        );
    }
}

#[test]
fn a_character_keeps_the_name_used_most() {
    let text =
        "Vane met Elizabeth. Then Elizabeth smiled. Vane left with Lizzie. Then Elizabeth slept.";
    let document = read(text);
    assert!(
        ids(&document).contains(&"elizabeth"),
        "{:?}",
        ids(&document)
    );
    assert!(!ids(&document).contains(&"lizzie"));
}

#[test]
fn a_general_description_names_someone_only_nearby() {
    let far = "The rain fell on the long road and the grey field. ".repeat(120);
    let text = format!(
        "Elena met Vane. Elena waved at Vane, the man. Then the man left. {far}Then the man ran."
    );
    let document = read(&text);
    let vane = |at: usize| {
        document
            .mentions
            .iter()
            .any(|m| m.id == "vane" && m.span == [at, at + 7])
    };
    assert!(vane(text.find("the man left").unwrap()));
    assert!(!vane(text.find("the man ran").unwrap()));
    let profile = document.characters.iter().find(|c| c.id == "vane").unwrap();
    assert_eq!(profile.aliases, ["Vane"]);
}
