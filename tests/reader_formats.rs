//! Speech in formats other than straight double quotes, and who is addressed.

use narrative_graph::{analyze_document, Options};

fn lines(text: &str) -> Vec<(String, Option<String>, Option<String>)> {
    analyze_document(text, &Options::default())
        .unwrap()
        .dialogue
        .lines
        .iter()
        .map(|l| {
            (
                text[l.span[0]..l.span[1]].to_string(),
                l.speaker.clone(),
                l.listener.clone(),
            )
        })
        .collect()
}

#[test]
fn a_script_gives_each_turn_its_name_and_the_other_party() {
    let text = "WARDEN 2ND: We hold until dawn.\n\nMIRA [to the WARDEN]: Then we hold.\n\nWARDEN 2ND: Agreed.\n";
    let found = lines(text);
    let speakers: Vec<_> = found.iter().map(|l| l.1.as_deref()).collect();
    assert_eq!(
        speakers,
        [Some("warden_2nd"), Some("mira"), Some("warden_2nd")]
    );
    assert_eq!(found[1].2.as_deref(), Some("warden_2nd"));
    assert_eq!(found[1].0, "Then we hold.");
}

#[test]
fn curly_single_quotes_carry_speech_and_apostrophes_do_not() {
    let text = "Nora looked up. \u{2018}Where did Marco go?\u{2019} she asked Piet.\n\n\u{2018}He didn\u{2019}t say,\u{2019} said Piet.";
    let found = lines(text);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[1].0, "\u{2018}He didn\u{2019}t say,\u{2019}");
    assert_eq!(found[1].1.as_deref(), Some("piet"));
}

#[test]
fn the_object_of_asked_and_told_is_the_listener() {
    let text = "\u{201C}Where is the key?\u{201D} Anna asked Tom.\n\n\u{201C}On the shelf,\u{201D} Tom told Anna.";
    let found = lines(text);
    assert_eq!(found[0].1.as_deref(), Some("anna"));
    assert_eq!(found[0].2.as_deref(), Some("tom"));
    assert_eq!(found[1].1.as_deref(), Some("tom"));
    assert_eq!(found[1].2.as_deref(), Some("anna"));
}

#[test]
fn an_untagged_reply_is_addressed_to_the_previous_speaker() {
    let text = "\u{201C}Where is the key?\u{201D} Anna asked Tom.\n\n\u{201C}On the shelf,\u{201D} said Tom.\n\n\u{201C}Thanks.\u{201D}";
    let found = lines(text);
    assert_eq!(found.len(), 3, "{found:?}");
    assert_eq!(found[2].1.as_deref(), Some("anna"));
    assert_eq!(found[2].2.as_deref(), Some("tom"));
}

#[test]
fn a_double_hyphen_ends_a_name_and_a_stray_lead_word_is_not_part_of_it() {
    let text = "Mara met Ines--and Mara waved. Ines laughed, and Ines wept. Mara hugged Ines. \
                A poor thing sat, as poor folk do, and a poor man left, poor and tired, with poor luck. \
                Poor Ines slept. Mara smiled at Ines.";
    let document = analyze_document(text, &Options::default()).unwrap();
    let ids: Vec<_> = document.characters.iter().map(|c| c.id.as_str()).collect();
    assert!(ids.contains(&"ines"), "{ids:?}");
    assert!(
        !ids.iter().any(|id| id.contains("--") || *id == "poor_ines"),
        "{ids:?}"
    );
}

#[test]
fn an_untagged_two_party_exchange_alternates_between_its_speakers() {
    let text = "Marco walked with Nora to the hill. \u{201C}What is over there?\u{201D} he asked, pointing north.\n\n\
                \u{201C}The big house,\u{201D} said Nora.\n\n\
                \u{201C}And to the west?\u{201D} he asked.\n\n\
                \u{201C}The school.\u{201D}";
    let found = lines(text);
    let speakers: Vec<_> = found.iter().map(|l| l.1.as_deref()).collect();
    assert_eq!(
        speakers,
        [Some("marco"), Some("nora"), Some("marco"), Some("nora")]
    );
}

#[test]
fn a_quote_continues_over_a_line_break_that_does_not_open_a_new_mark() {
    let text = "\"You do not live anywhere.\nYou are extinct, as a family.\"\n\"That is bad.\"\n\"Yes, it is.\"\n";
    let found = lines(text);
    let quoted: Vec<_> = found.iter().map(|l| l.0.as_str()).collect();
    // The continued speech is read as quoted, so every turn is a line and no mark pairs backwards.
    assert_eq!(quoted.len(), 4, "{quoted:?}");
    assert_eq!(quoted[1], "You are extinct, as a family.\"");
    assert_eq!(quoted[2], "\"That is bad.\"");
}
