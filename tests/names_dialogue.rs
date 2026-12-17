use narrative_graph::{
    analyze_document_in, analyze_names_and_dialogue_in, Context, Language, Options,
};

#[test]
fn names_and_dialogue_match_the_full_reader() {
    for (text, language) in [
        (
            "Mara met Julian at the station. \"I waited for you,\" Mara said. Julian answered, \"I came as soon as I could.\" She smiled.\n\nMara's brother asked whether Julian had left.",
            Language::English,
        ),
        ("“Where do you work?”\n\n“At the Archive.”", Language::English),
        (
            "Elena vio a Marco. \"Estoy aquí,\" dijo Elena. Marco respondió: \"Te esperaba.\"",
            Language::Spanish,
        ),
        ("李明说：“我来了。”王芳回答：“你好。”", Language::Chinese),
    ] {
        let opts = Options {
            language,
            ..Options::default()
        };
        let context = Context::default().with_threads(1);
        let full = analyze_document_in(text, &opts, &context).unwrap();
        let focused = analyze_names_and_dialogue_in(text, &opts, &context).unwrap();
        assert_eq!(focused.mentions, full.mentions, "mentions in {language:?}");
        assert_eq!(focused.dialogue.lines, full.dialogue.lines, "dialogue in {language:?}");
        assert_eq!(focused.dialogue.unattributed, full.dialogue.unattributed);
        assert!(focused.dialogue.responses.is_empty());
    }
}
