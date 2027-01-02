//! Part-of-speech tags for prose: a Universal Dependencies UPOS tag for every token, with its byte
//! range in the input.
//!
//! Tagging is deterministic and offline. [`tag`] is built in and rule-based: English uses a lexicon
//! written for this crate with suffix and context rules; [`PosQuality`] states how good the tags
//! are, and `docs/ARCHITECTURE.md` ("Part-of-speech tagging") lists the conventions and the
//! measured accuracy. Other languages are [`PosTagging::Unsupported`]: no reviewed,
//! license-compatible data source backs a built-in tagger for them, and they never fall back to
//! English rules. With the `ud` feature, `tag_with_model` tags German, Spanish, French, Italian and
//! Portuguese with a separately downloaded [`UdModel`](crate::ud::UdModel).

mod english;

use crate::error::{check_text_len, Result};
use crate::text::LetterRuns;
use crate::types::Language;
use std::fmt;
use std::str::FromStr;

/// A Universal Dependencies part-of-speech tag. Symbols such as `$`, `%` and emoji are
/// [`Upos::Sym`], except `&`, which is [`Upos::Cconj`] as in UD English.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "UPPERCASE"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum Upos {
    Noun,
    Verb,
    Adj,
    Adv,
    Propn,
    Aux,
    Pron,
    Det,
    Adp,
    Cconj,
    Sconj,
    Num,
    Part,
    Intj,
    Punct,
    Sym,
    X,
}

impl Upos {
    pub const ALL: [Upos; 17] = [
        Upos::Noun,
        Upos::Verb,
        Upos::Adj,
        Upos::Adv,
        Upos::Propn,
        Upos::Aux,
        Upos::Pron,
        Upos::Det,
        Upos::Adp,
        Upos::Cconj,
        Upos::Sconj,
        Upos::Num,
        Upos::Part,
        Upos::Intj,
        Upos::Punct,
        Upos::Sym,
        Upos::X,
    ];

    /// The tag as Universal Dependencies writes it: `NOUN`, `PROPN`, `CCONJ`.
    pub fn as_str(self) -> &'static str {
        match self {
            Upos::Noun => "NOUN",
            Upos::Verb => "VERB",
            Upos::Adj => "ADJ",
            Upos::Adv => "ADV",
            Upos::Propn => "PROPN",
            Upos::Aux => "AUX",
            Upos::Pron => "PRON",
            Upos::Det => "DET",
            Upos::Adp => "ADP",
            Upos::Cconj => "CCONJ",
            Upos::Sconj => "SCONJ",
            Upos::Num => "NUM",
            Upos::Part => "PART",
            Upos::Intj => "INTJ",
            Upos::Punct => "PUNCT",
            Upos::Sym => "SYM",
            Upos::X => "X",
        }
    }
}

impl fmt::Display for Upos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Upos {
    type Err = ();

    /// Parses an uppercase UD tag such as `NOUN`; unknown tags are errors.
    fn from_str(tag: &str) -> std::result::Result<Self, ()> {
        Upos::ALL
            .into_iter()
            .find(|upos| upos.as_str() == tag)
            .ok_or(())
    }
}

/// One token: its byte range in the input, its tag and its features.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct PosSpan {
    /// Byte offset of the token's first byte, on a character boundary.
    pub start: usize,
    /// Byte offset just past the token, on a character boundary.
    pub end: usize,
    pub upos: Upos,
    /// Universal Dependencies features that follow from the tag and the word's form, as UD's
    /// `FEATS` column writes them (`Number=Plur`, `Mood=Ind|Tense=Past|VerbForm=Fin`), or `_` for
    /// none. English gives nouns and names `Number`; adjectives `Degree` (`Pos`, `Cmp`, `Sup`) and
    /// adverbs `Cmp` or `Sup`; verbs and auxiliaries `VerbForm` with `Tense`, `Mood`, `Number` and
    /// `Person` where the form shows them. A bare verb that could be an imperative or a present
    /// tense carries none. Empty when features were omitted by [`tag_without_features`].
    pub feats: String,
}

/// How good a language's tags are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum PosQuality {
    /// Rule-based tags from a hand-written lexicon with suffix and context rules, not a trained
    /// model: most tokens are right, but expect errors on words the lexicon lacks, on noun/verb
    /// and adjective/adverb ambiguity, and on unpunctuated or ungrammatical text. English accuracy
    /// on held-out prose is in `docs/ARCHITECTURE.md`.
    Approximate,
}

/// The result of [`tag`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "status", rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum PosTagging {
    /// Every token of the input, in order. Spans do not overlap, and together they cover every
    /// character that is not whitespace.
    Tagged {
        quality: PosQuality,
        spans: Vec<PosSpan>,
    },
    /// The language has no built-in tagger. Nothing is tagged.
    Unsupported,
}

/// The quality of [`tag`] for a language, or `None` when it would return
/// [`PosTagging::Unsupported`]. `language` is read as by [`tag`].
pub fn support(language: &str) -> Option<PosQuality> {
    match Language::from_tag(language)? {
        Language::English => Some(PosQuality::Approximate),
        _ => None,
    }
}

/// Tags every token of `text`. `language` is a BCP 47 tag such as `en-GB`, or one of the names
/// [`Language::from_tag`] accepts. Unlike the extractor, which reads an unknown language with the
/// English reader, this returns [`PosTagging::Unsupported`] for any language other than English, so
/// a caller never shows English tags for Dutch prose.
///
/// Sentences are found as the extractor finds them, and no rule looks across a sentence boundary.
/// Work and memory are linear in the input: at most one span per non-whitespace character, for text
/// no longer than [`TEXT_LIMIT`](crate::error::TEXT_LIMIT) bytes.
///
/// # Errors
///
/// [`NarrativeGraphError::TextTooLong`](crate::NarrativeGraphError::TextTooLong) when `text` is
/// longer than [`TEXT_LIMIT`](crate::error::TEXT_LIMIT) bytes, whatever the language.
pub fn tag(text: &str, language: &str) -> Result<PosTagging> {
    tag_text(text, language, true, LetterRuns::default())
}

/// As [`tag`], but returns an empty [`PosSpan::feats`] on every token.
///
/// # Errors
///
/// Rejects text longer than [`TEXT_LIMIT`](crate::error::TEXT_LIMIT).
pub fn tag_without_features(text: &str, language: &str) -> Result<PosTagging> {
    tag_text(text, language, false, LetterRuns::default())
}

impl crate::WordBoundaries<'_> {
    /// [`tag_without_features`] using the editor's word boundaries.
    ///
    /// # Errors
    ///
    /// Propagates the tagger's input length check.
    pub fn tag_without_features(&self, language: &str) -> Result<PosTagging> {
        tag_text(self.text, language, false, self.runs())
    }
}

fn tag_text(
    text: &str,
    language: &str,
    features: bool,
    runs: LetterRuns<'_>,
) -> Result<PosTagging> {
    check_text_len(text)?;
    Ok(match support(language) {
        Some(quality) => PosTagging::Tagged {
            quality,
            spans: english::tag(text, features, runs),
        },
        None => PosTagging::Unsupported,
    })
}

/// Tags every token of `text` with a trained Universal Dependencies model, in the model's language
/// ([`UdModel::language`](crate::ud::UdModel::language)). Spans are the model's tokens, so they
/// follow its treebanks' conventions rather than the English rules'.
///
/// A multiword token such as French `du` (`de` + `le`) or Portuguese `dele` (`de` + `ele`) is one
/// span, tagged with its syntactic head: the word whose governor lies outside the token (`dele` is
/// `PRON`), or the first such word when several do (`du` is `ADP`, `dámelo` is `VERB`). Its
/// features are that word's, limited to the categories the model predicts.
///
/// # Errors
///
/// [`NarrativeGraphError::TextTooLong`](crate::NarrativeGraphError::TextTooLong) when `text` is
/// longer than [`TEXT_LIMIT`](crate::error::TEXT_LIMIT) bytes, and
/// [`NarrativeGraphError::InvalidParserModel`](crate::NarrativeGraphError::InvalidParserModel) when
/// the model gives a tag that is not UPOS.
#[cfg(feature = "ud")]
pub fn tag_with_model(text: &str, model: &crate::ud::UdModel) -> Result<PosTagging> {
    let words = model.parse(text)?;
    let mut spans = Vec::new();
    let mut first = 0;
    while first < words.len() {
        let [start, end] = words[first].span;
        let last = words[first..]
            .iter()
            .position(|w| w.span != [start, end])
            .map_or(words.len(), |n| first + n);
        let token = first..last;
        let head = token
            .clone()
            .find(|&w| words[w].head.map_or(true, |h| !token.contains(&h)))
            .unwrap_or(first);
        let word = &words[head];
        let upos = word
            .upos
            .parse()
            .map_err(|_| crate::NarrativeGraphError::InvalidParserModel("a tag is not UPOS"))?;
        spans.push(PosSpan {
            start,
            end,
            upos,
            feats: word.feats.clone(),
        });
        first = last;
    }
    Ok(PosTagging::Tagged {
        quality: PosQuality::Approximate,
        spans,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::TEXT_LIMIT;
    use crate::NarrativeGraphError;

    fn spans(text: &str) -> Vec<PosSpan> {
        match tag(text, "en").unwrap() {
            PosTagging::Tagged { spans, .. } => spans,
            other => panic!("English was not tagged: {other:?}"),
        }
    }

    /// The tag of the token spelled `word`, the first time it occurs in `text`.
    fn tag_of_word(text: &str, word: &str) -> Upos {
        let at = text.find(word).expect("the word is in the text");
        spans(text)
            .into_iter()
            .find(|s| s.start == at && s.end == at + word.len())
            .expect("the word is one token")
            .upos
    }

    #[test]
    fn clause_openers_in_ly_are_adverbs_unless_a_verb_follows() {
        for (text, word, expected) in [
            ("Gravely the men turn in at a house.", "Gravely", Upos::Adv),
            (
                "\u{201c}Frankly, now!\u{201d} she repeated.",
                "Frankly",
                Upos::Adv,
            ),
            ("Truly it was impossible.", "Truly", Upos::Adv),
            (
                "Fully assured by these words, I breathed.",
                "Fully",
                Upos::Adv,
            ),
            ("Partly to show the need of it.", "Partly", Upos::Adv),
            (
                "Dreadful!\u{2014}Extremely disagreeable!",
                "Extremely",
                Upos::Adv,
            ),
            ("It was kindly meant.", "kindly", Upos::Adv),
            ("It was kindly meant.", "meant", Upos::Verb),
            ("Emily ran home.", "Emily", Upos::Propn),
            ("Molly, come here.", "Molly", Upos::Propn),
            ("Lilly sat by Mr. Fernly.", "Fernly", Upos::Propn),
        ] {
            assert_eq!(tag_of_word(text, word), expected, "{word} in {text}");
        }
    }

    #[test]
    fn tags_round_trip_through_their_names() {
        for upos in Upos::ALL {
            assert_eq!(upos.as_str().parse::<Upos>(), Ok(upos));
        }
        assert!("noun".parse::<Upos>().is_err());
        assert!("ADVERB".parse::<Upos>().is_err());
    }

    #[test]
    fn only_english_is_supported() {
        for tag in ["en", "en-GB", "en_US", "English", "ENGLISH"] {
            assert_eq!(support(tag), Some(PosQuality::Approximate), "{tag}");
        }
        for tag in ["es", "pt-BR", "nl", "", "e", "eng"] {
            assert_eq!(support(tag), None, "{tag}");
            assert_eq!(tag_of(tag), PosTagging::Unsupported, "{tag}");
        }
    }

    fn tag_of(language: &str) -> PosTagging {
        tag("Elena opened the door.", language).unwrap()
    }

    #[test]
    fn empty_and_blank_input_has_no_tokens() {
        assert_eq!(spans(""), []);
        assert_eq!(spans(" \n\t\u{a0}\u{3000}"), []);
        assert_eq!(tag("", "nl").unwrap(), PosTagging::Unsupported);
    }

    #[test]
    fn omitting_features_and_reusing_partial_word_boundaries_preserves_tags() {
        let text =
            "Rose left. A rose fell. 🦊 “Don't go,” Éva said. She re-entered Room42 at 3:10 p.m.";
        let mut expected = tag(text, "en-GB").unwrap();
        let PosTagging::Tagged { spans, .. } = &mut expected else {
            unreachable!()
        };
        assert!(spans.iter().any(|s| !s.feats.is_empty()));
        for span in spans {
            span.feats.clear();
        }
        let mut at = 0;
        let hints = [
            "Ro", "se", "left", "rose", "Don't", "Éva", "said", "re", "entered", "Room", "3:10",
            "p.m.",
        ]
        .map(|word| {
            let start = at + text[at..].find(word).unwrap();
            at = start + word.len();
            [start, at]
        });
        let input = crate::WordBoundaries::new(text, hints).unwrap();
        assert_eq!(tag_without_features(text, "en-GB").unwrap(), expected);
        assert_eq!(input.tag_without_features("en-GB").unwrap(), expected);
        assert_eq!(
            input.tag_without_features("fr").unwrap(),
            PosTagging::Unsupported
        );
    }

    #[test]
    fn text_limit_accepts_the_limit_and_rejects_one_over() {
        for length in [TEXT_LIMIT - 1, TEXT_LIMIT] {
            assert_eq!(spans(&" ".repeat(length)), [], "{length}");
        }
        for language in ["en", "fr"] {
            let error = tag(&" ".repeat(TEXT_LIMIT + 1), language).unwrap_err();
            assert_eq!(
                tag_without_features(&" ".repeat(TEXT_LIMIT + 1), language).unwrap_err(),
                error
            );
            assert_eq!(
                error,
                NarrativeGraphError::TextTooLong {
                    length: TEXT_LIMIT + 1,
                    limit: TEXT_LIMIT
                }
            );
        }
    }

    #[test]
    fn multibyte_offsets_are_exact() {
        let text = "“Zoë’s café isn’t open,” said José — 🙂 naïvely.";
        let got: Vec<(&str, Upos)> = spans(text)
            .iter()
            .map(|span| (&text[span.start..span.end], span.upos))
            .collect();
        assert_eq!(
            got,
            [
                ("“", Upos::Punct),
                ("Zoë", Upos::Propn),
                ("’s", Upos::Part),
                ("café", Upos::Noun),
                ("is", Upos::Aux),
                ("n’t", Upos::Part),
                ("open", Upos::Adj),
                (",", Upos::Punct),
                ("”", Upos::Punct),
                ("said", Upos::Verb),
                ("José", Upos::Propn),
                ("—", Upos::Punct),
                ("🙂", Upos::Sym),
                ("naïvely", Upos::Adv),
                (".", Upos::Punct),
            ]
        );
    }

    #[test]
    fn decomposed_accents_and_joined_emoji_stay_in_their_token() {
        let text = "cafe\u{301} \u{1F469}\u{200D}\u{1F467} x";
        let got: Vec<&str> = spans(text)
            .iter()
            .map(|span| &text[span.start..span.end])
            .collect();
        assert_eq!(got, ["cafe\u{301}", "\u{1F469}\u{200D}\u{1F467}", "x"]);
    }

    #[test]
    fn spans_cover_every_visible_character_once() {
        let text = "Mr. O'Brien's dog—a well-known mutt—ran 3.5 km at 6:45 a.m.!! \"Why?\" (Nobody knew…) \
                    dogs' bowls, rock'n'roll, U.S.A., $12, 50%, #1, e-mail, y'all, cannot, gonna";
        let all = spans(text);
        let mut covered = vec![false; text.len()];
        let mut previous_end = 0;
        for span in &all {
            assert!(
                span.start >= previous_end && span.start < span.end,
                "{span:?}"
            );
            assert!(text.is_char_boundary(span.start) && text.is_char_boundary(span.end));
            assert!(
                !text[span.start..span.end].contains(char::is_whitespace),
                "{span:?}"
            );
            covered[span.start..span.end].fill(true);
            previous_end = span.end;
        }
        for (at, c) in text.char_indices() {
            assert_eq!(covered[at], !c.is_whitespace(), "{at} {c:?}");
        }
    }

    #[test]
    fn rules_do_not_cross_sentence_boundaries() {
        let tags = |text: &str| spans(text).iter().map(|s| s.upos).collect::<Vec<_>>();
        let together = tags("He bought the. Walk home.");
        assert_eq!(together[4..], tags("Walk home."));
    }

    #[test]
    fn features_follow_the_form() {
        let text =
            "She has walked further than the boys, who were singing. Run! It's the best $5 meal.";
        let all = spans(text);
        let got: Vec<(&str, &str)> = all
            .iter()
            .map(|span| (&text[span.start..span.end], span.feats.as_str()))
            .collect();
        let expected = [
            ("She", "_"),
            (
                "has",
                "Mood=Ind|Number=Sing|Person=3|Tense=Pres|VerbForm=Fin",
            ),
            ("walked", "Tense=Past|VerbForm=Part"),
            ("further", "Degree=Cmp"),
            ("than", "_"),
            ("the", "_"),
            ("boys", "Number=Plur"),
            (",", "_"),
            ("who", "_"),
            ("were", "Mood=Ind|Tense=Past|VerbForm=Fin"),
            ("singing", "Tense=Pres|VerbForm=Part"),
            (".", "_"),
            ("Run", "_"),
            ("!", "_"),
            ("It", "_"),
            (
                "'s",
                "Mood=Ind|Number=Sing|Person=3|Tense=Pres|VerbForm=Fin",
            ),
            ("the", "_"),
            ("best", "Degree=Sup"),
            ("$", "_"),
            ("5", "_"),
            ("meal", "Number=Sing"),
            (".", "_"),
        ];
        assert_eq!(got, expected);
        let symbol = all.iter().find(|s| &text[s.start..s.end] == "$");
        assert_eq!(symbol.map(|s| s.upos), Some(Upos::Sym));
    }

    #[cfg(feature = "ud")]
    #[test]
    fn a_model_tags_each_token_once_with_its_head_word() {
        use crate::ud::{read_conllu, TrainingOptions, UdModel};
        let treebank = "# text = O livro dele caiu.\n\
            1\tO\to\tDET\t_\tGender=Masc|Number=Sing|PronType=Art\t2\tdet\t_\t_\n\
            2\tlivro\tlivro\tNOUN\t_\tGender=Masc|Number=Sing\t5\tnsubj\t_\t_\n\
            3-4\tdele\t_\t_\t_\t_\t_\t_\t_\t_\n\
            3\tde\tde\tADP\t_\t_\t4\tcase\t_\t_\n\
            4\tele\tele\tPRON\t_\tGender=Masc|Number=Sing|Person=3|PronType=Prs\t2\tnmod\t_\t_\n\
            5\tcaiu\tcair\tVERB\t_\tMood=Ind|Number=Sing|Person=3|Tense=Past|VerbForm=Fin\t0\troot\t_\tSpaceAfter=No\n\
            6\t.\t.\tPUNCT\t_\t_\t5\tpunct\t_\t_\n\
            \n\
            # text = Ele não fala do gato.\n\
            1\tEle\tele\tPRON\t_\tGender=Masc|Number=Sing|Person=3|PronType=Prs\t3\tnsubj\t_\t_\n\
            2\tnão\tnão\tADV\t_\t_\t3\tadvmod\t_\t_\n\
            3\tfala\tfalar\tVERB\t_\tMood=Ind|Number=Sing|Person=3|Tense=Pres|VerbForm=Fin\t0\troot\t_\t_\n\
            4-5\tdo\t_\t_\t_\t_\t_\t_\t_\t_\n\
            4\tde\tde\tADP\t_\t_\t6\tcase\t_\t_\n\
            5\to\to\tDET\t_\tGender=Masc|Number=Sing|PronType=Art\t6\tdet\t_\t_\n\
            6\tgato\tgato\tNOUN\t_\tGender=Masc|Number=Sing\t3\tobl\t_\tSpaceAfter=No\n\
            7\t.\t.\tPUNCT\t_\t_\t3\tpunct\t_\t_\n";
        let sentences = read_conllu(treebank);
        let model = UdModel::train("pt", "test", &sentences, TrainingOptions::default());
        let text = "O livro dele caiu. Ele não fala do gato.";
        let PosTagging::Tagged { quality, spans } = tag_with_model(text, &model).unwrap() else {
            panic!("a model always tags");
        };
        assert_eq!(quality, PosQuality::Approximate);
        let tokens: Vec<(&str, &str)> = spans
            .iter()
            .map(|s| (&text[s.start..s.end], s.upos.as_str()))
            .collect();
        assert_eq!(
            tokens,
            [
                ("O", "DET"),
                ("livro", "NOUN"),
                ("dele", "PRON"),
                ("caiu", "VERB"),
                (".", "PUNCT"),
                ("Ele", "PRON"),
                ("não", "ADV"),
                ("fala", "VERB"),
                ("do", "ADP"),
                ("gato", "NOUN"),
                (".", "PUNCT"),
            ]
        );
        assert!(spans.windows(2).all(|w| w[0].end <= w[1].start));
        assert_eq!(
            spans[2].feats,
            "Gender=Masc|Number=Sing|Person=3|PronType=Prs"
        );
        assert_eq!(spans[8].feats, "_");
        assert_eq!(tag(text, "pt").unwrap(), PosTagging::Unsupported);
        assert_eq!(tag_with_model("", &model).unwrap(), tag("", "en").unwrap());
        let long = " ".repeat(TEXT_LIMIT + 1);
        assert!(matches!(
            tag_with_model(&long, &model),
            Err(crate::NarrativeGraphError::TextTooLong { .. })
        ));
    }
}
