//! One person under several names, several people under one name, and who answers whom.

use narrative_graph::{analyze_document, DocumentAnalysis, Options};

fn read(text: &str) -> DocumentAnalysis {
    analyze_document(text, &Options::default()).unwrap()
}

/// The character each of these names belongs to.
fn whose<'a>(document: &'a DocumentAnalysis, names: &[&str]) -> Vec<&'a str> {
    names
        .iter()
        .map(|name| {
            document
                .characters
                .iter()
                .find(|c| c.aliases.iter().any(|alias| alias == name))
                .unwrap_or_else(|| panic!("no one is named {name}: {:?}", document.characters))
                .id
                .as_str()
        })
        .collect()
}

#[track_caller]
fn assert_same(text: &str, names: [&str; 2]) {
    let document = read(text);
    let ids = whose(&document, &names);
    assert_eq!(ids[0], ids[1], "{names:?} are one person");
}

#[track_caller]
fn assert_apart(text: &str, names: [&str; 2]) {
    let document = read(text);
    let ids = whose(&document, &names);
    assert_ne!(ids[0], ids[1], "{names:?} are two people");
}

const MR_VARLEY: &str =
    "Mr. Varley came home late. He was tired. Nobody saw Varley shut the door. \
    Then Varley sat down by the fire. All night Varley slept badly.\n\n\
    Miss Varley sang in the garden. She was happy. Miss Varley picked a rose.";

#[test]
fn a_bare_surname_is_the_man_and_not_his_sister() {
    assert_same(MR_VARLEY, ["Varley", "Mr. Varley"]);
    assert_apart(MR_VARLEY, ["Varley", "Miss Varley"]);
}

#[test]
fn a_man_named_in_full_with_his_title_is_not_his_brother() {
    let text = "Mr. Corwin owned the farm. He was proud of it. Mr. Corwin rode out daily.\n\n\
        Mr. John Corwin lived in town. He disliked the farm. Mr. John Corwin wrote often. \
        Mr. John Corwin kept a carriage.\n\n\
        John read the paper. John yawned. John closed his eyes.\n\n\
        Mr. Corwin sold a horse. He laughed. Mr. Corwin bought two more.";
    assert_apart(text, ["Mr. Corwin", "Mr. John Corwin"]);
}

#[test]
fn a_sister_known_by_her_given_name_disputes_the_family_name() {
    let text = "Helen Selby opened the window. She leaned out. Helen Selby waved. \
        Helen Selby smiled.\n\n\
        Margaret Selby wrote a letter. She sighed. Margaret sealed it. Margaret stood up. \
        Margaret rang the bell. Margaret waited.\n\n\
        Miss Selby came downstairs. She wore grey. Miss Selby went out.";
    assert_apart(text, ["Miss Selby", "Helen Selby"]);
}

#[test]
fn a_full_name_used_once_is_still_the_only_daughter() {
    let often = "At noon Adela walked to the gate. She smiled. Then Adela turned back. \
        Soon Adela sat down. Later Adela drank her tea. ";
    let miss = "Miss Orrin was polite. She bowed. Miss Orrin left early. ".repeat(12);
    let one = format!("In March came Adela Orrin.\n\n{often}\n\n{miss}");
    assert_same(&one, ["Miss Orrin", "Adela Orrin"]);
}

#[test]
fn a_younger_sister_called_by_her_given_name_is_not_the_miss_of_the_family() {
    let often = "At noon Adela walked to the gate. She smiled. Then Adela turned back. ".repeat(12);
    let miss = "Miss Orrin was polite. She bowed. Miss Orrin left early. ".repeat(12);
    let text = format!(
        "In March came Adela Orrin. Everyone liked Miss Adela.\n\n{often}\n\n{miss}\n\n\
        The maid curtsied to Miss Adela."
    );
    assert_apart(&text, ["Miss Orrin", "Adela Orrin"]);
}

#[test]
fn a_given_name_is_the_only_person_who_bears_it() {
    let text = "Dorin Vale entered the studio. He bowed. Dorin Vale sat for the painter. \
        Dorin Vale kept still.\n\n\
        Then Dorin looked at the picture. He wept. At last Dorin covered it. Nobody saw Dorin go.";
    assert_same(text, ["Dorin", "Dorin Vale"]);
}

#[test]
fn a_wife_under_her_husbands_name_is_herself() {
    let text = "Mr. Charles Wexley drove the car. He was angry. Mr. Charles Wexley shouted.\n\n\
        Mrs. Charles Wexley wept. She wanted to stop. Mrs. Charles Wexley shut her eyes.";
    assert_apart(text, ["Mr. Charles Wexley", "Mrs. Charles Wexley"]);
    let text = "Joe Wexley mended the gate. He whistled. Joe came in. Joe sat down.\n\n\
        Mrs. Joe Wexley scolded. She was tall. Mrs. Joe swept the floor. Mrs. Joe frowned.";
    assert_apart(text, ["Joe Wexley", "Mrs. Joe Wexley"]);
    assert_same(text, ["Mrs. Joe", "Mrs. Joe Wexley"]);
    let text = "Dora Corwin came home. She was tired. Dora slept. Dora woke late.\n\n\
        Mrs. Corwin Wexley laughed. She was stout. Mrs. Corwin Wexley ate.\n\n\
        Mrs. Corwin sighed. She was poor. Mrs. Corwin went out.";
    assert_apart(text, ["Mrs. Corwin", "Mrs. Corwin Wexley"]);
    let text = "At dusk Yusuf poured the coffee. He laughed. Then Yusuf sat down.\n\n\
        Yusuf Begum spoke from behind the curtain. Nobody saw Yusuf Begum.";
    assert_apart(text, ["Yusuf", "Yusuf Begum"]);
}

#[test]
fn a_narrator_answers_to_the_name_others_call() {
    let exchange = "\"Where are you going, Ned?\" Bianca asked.\n\n\
        \"To the harbour,\" I said.\n\n\
        \"Take me with you, Ned,\" Bianca said.\n\n\
        \"Not tonight,\" I said.\n\n";
    let document = read(&exchange.repeat(5));
    let speakers: Vec<_> = document
        .dialogue
        .lines
        .iter()
        .map(|line| line.speaker.as_deref())
        .collect();
    let ned = whose(&document, &["Ned"])[0];
    assert!(
        speakers
            .chunks(2)
            .all(|turn| turn == [Some("bianca"), Some(ned)]),
        "{speakers:?}"
    );
}

#[test]
fn a_title_begins_a_new_name() {
    for (text, name) in [
        (
            "On Monday Miss Orrin left town. She took the train.",
            "Miss Orrin",
        ),
        ("Upstairs Mrs. Pell was asleep. She snored.", "Mrs. Pell"),
        (
            "After lunch with Ivo Mr. Pell went home. He slept.",
            "Mr. Pell",
        ),
        (
            "Poor Miss Orrin left town. She took the train.",
            "Miss Orrin",
        ),
    ] {
        let document = read(text);
        let named: Vec<_> = document
            .characters
            .iter()
            .flat_map(|c| &c.aliases)
            .filter(|alias| alias.ends_with(name))
            .collect();
        assert!(
            named
                .iter()
                .all(|alias| *alias == name || alias.starts_with("Poor")),
            "{named:?}"
        );
        assert!(!named.is_empty(), "{text}");
    }
}
