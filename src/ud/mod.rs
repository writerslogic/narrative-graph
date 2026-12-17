//! Universal Dependencies analysis: tokens, lemmas, tags, morphological features and a
//! dependency tree for prose in any language a trained model covers.
//!
//! Models are trained by `narrative-graph-ud` from Universal Dependencies treebanks and ship as
//! separate files; [`UdModel::from_bytes`] loads one. See `docs/LANGUAGES.md` for the treebanks and
//! licenses each model may be trained on.

mod adapter;
mod conllu;
mod io;
mod lemma;
mod parser;
mod perceptron;
mod tagger;
mod tokenize;

pub use adapter::syntax_tokens;
pub use conllu::{feature, read as read_conllu, Sentence, Surface, Word};

use crate::error::{check_text_len, NarrativeGraphError, Result};
use io::{Reader, Writer};

const MAGIC: &[u8; 4] = b"NGUD";
const VERSION: u32 = 2;
/// Longer sentences are parsed in pieces of this many words.
const LONGEST_SENTENCE: usize = 200;

/// A syntactic word of the input.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UdWord {
    /// Byte range of the surface token that spells the word. The words of a multiword token, such
    /// as French `du` (`de` + `le`), share its range.
    pub span: [usize; 2],
    pub form: String,
    pub lemma: String,
    /// Universal part-of-speech tag.
    pub upos: String,
    /// UD `FEATS`, limited to Case, Gender, Mood, Number, Person, PronType, Tense and VerbForm.
    pub feats: String,
    /// Index of the governor in the returned words; `None` for a sentence's root.
    pub head: Option<usize>,
    /// UD relation, with its subtype where the treebank has one (`nsubj:pass`).
    pub deprel: String,
    /// Index of the sentence the word belongs to.
    pub sentence: usize,
}

/// Training settings.
#[derive(Debug, Clone, Copy)]
pub struct TrainingOptions {
    pub tagger_epochs: usize,
    pub parser_epochs: usize,
    pub seed: u64,
}

impl Default for TrainingOptions {
    fn default() -> Self {
        Self {
            tagger_epochs: 8,
            parser_epochs: 12,
            seed: 0x5eed,
        }
    }
}

/// Deterministic xorshift64* for shuffling and exploration during training.
pub(crate) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }

    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 * 1.0 < p
    }
}

/// A trained analyzer for one language.
pub struct UdModel {
    language: String,
    provenance: String,
    tokenizer: tokenize::Tokenizer,
    lemmatizer: lemma::Lemmatizer,
    tagger: tagger::Tagger,
    parser: parser::Parser,
}

/// Each word's lemma, tag, features, governor (1-based, 0 for the root) and relation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Analysis {
    pub lemmas: Vec<String>,
    pub upos: Vec<String>,
    pub feats: Vec<String>,
    pub heads: Vec<usize>,
    pub deprels: Vec<String>,
}

impl UdModel {
    /// Trains on `sentences`. `provenance` records the treebanks and their licenses in the model.
    pub fn train(
        language: &str,
        provenance: &str,
        sentences: &[Sentence],
        options: TrainingOptions,
    ) -> Self {
        let mut rng = Rng::new(options.seed);
        Self {
            language: language.to_string(),
            provenance: provenance.to_string(),
            tokenizer: tokenize::Tokenizer::learn(sentences),
            lemmatizer: lemma::Lemmatizer::learn(sentences),
            tagger: tagger::Tagger::train(sentences, options.tagger_epochs, &mut rng),
            parser: parser::Parser::train(sentences, options.parser_epochs, &mut rng),
        }
    }

    /// The BCP 47 tag of the language the model was trained for.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// The treebanks the model was trained on and their licenses.
    pub fn provenance(&self) -> &str {
        &self.provenance
    }

    /// Analyzes words that are already tokenized, as a treebank gives them.
    pub fn analyze_words(&self, forms: &[String]) -> Analysis {
        let (upos, feats) = self.tagger.tag(forms);
        let lemmas = forms
            .iter()
            .zip(&upos)
            .map(|(form, tag)| self.lemmatizer.lemma(form, tag))
            .collect();
        let words = parser::Words::new(forms, &upos, &feats);
        let (heads, deprels) = self.parser.parse(&words);
        Analysis {
            lemmas,
            upos,
            feats,
            heads,
            deprels,
        }
    }

    /// Splits `text` into sentences and words and analyzes each sentence.
    ///
    /// # Errors
    ///
    /// Returns an error when the text is longer than [`crate::TEXT_LIMIT`].
    pub fn parse(&self, text: &str) -> Result<Vec<UdWord>> {
        check_text_len(text)?;
        let mut out = Vec::new();
        for (sentence, span) in self.tokenizer.sentences(text).into_iter().enumerate() {
            let tokens = self.tokenizer.tokens(text, span);
            let mut words: Vec<(String, [usize; 2])> = Vec::new();
            for token in &tokens {
                words.extend(token.words.iter().map(|w| (w.clone(), token.span)));
            }
            for piece in words.chunks(LONGEST_SENTENCE) {
                let forms: Vec<String> = piece.iter().map(|(f, _)| f.clone()).collect();
                let analysis = self.analyze_words(&forms);
                let base = out.len();
                for (i, (form, span)) in piece.iter().enumerate() {
                    out.push(UdWord {
                        span: *span,
                        form: form.clone(),
                        lemma: analysis.lemmas[i].clone(),
                        upos: analysis.upos[i].clone(),
                        feats: analysis.feats[i].clone(),
                        head: analysis.heads[i].checked_sub(1).map(|h| base + h),
                        deprel: analysis.deprels[i].clone(),
                        sentence,
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Writer::default();
        out.0.extend_from_slice(MAGIC);
        out.u32(VERSION);
        out.str(&self.language);
        out.str(&self.provenance);
        self.tokenizer.write(&mut out);
        self.lemmatizer.write(&mut out);
        self.tagger.write(&mut out);
        self.parser.write(&mut out);
        out.0
    }

    /// Loads a model written by [`UdModel::to_bytes`].
    ///
    /// # Errors
    ///
    /// Returns [`NarrativeGraphError::InvalidParserModel`] for bytes that are not a model of this
    /// version.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.get(..4) != Some(MAGIC.as_slice()) {
            return Err(NarrativeGraphError::InvalidParserModel(
                "not a parser model",
            ));
        }
        let mut input = Reader::new(&bytes[4..]);
        if input.u32()? != VERSION {
            return Err(NarrativeGraphError::InvalidParserModel(
                "unsupported model version",
            ));
        }
        let model = Self {
            language: input.str()?,
            provenance: input.str()?,
            tokenizer: tokenize::Tokenizer::read(&mut input)?,
            lemmatizer: lemma::Lemmatizer::read(&mut input)?,
            tagger: tagger::Tagger::read(&mut input)?,
            parser: parser::Parser::read(&mut input)?,
        };
        input.finish()?;
        Ok(model)
    }
}

/// Accuracy on treebank sentences, each a share of words.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Scores {
    pub words: usize,
    pub upos: f64,
    /// Every predicted category agrees with the treebank's (categories outside the model's ignored).
    pub feats: f64,
    pub lemma: f64,
    pub uas: f64,
    /// Governor and relation without subtype agree, as in the CoNLL 2018 shared task.
    pub las: f64,
}

fn base(deprel: &str) -> &str {
    deprel.split(':').next().unwrap_or(deprel)
}

fn same_feats(predicted: &str, gold: &str) -> bool {
    tagger::CATEGORIES
        .iter()
        .all(|c| feature(predicted, c) == feature(gold, c))
}

/// Scores the model on treebank sentences with the treebank's own tokenization.
pub fn evaluate(model: &UdModel, sentences: &[Sentence]) -> Scores {
    let mut counts = [0usize; 5];
    let mut words = 0;
    for s in sentences {
        let forms: Vec<String> = s.words.iter().map(|w| w.form.clone()).collect();
        let a = model.analyze_words(&forms);
        for (i, gold) in s.words.iter().enumerate() {
            words += 1;
            counts[0] += usize::from(a.upos[i] == gold.upos);
            counts[1] += usize::from(same_feats(&a.feats[i], &gold.feats));
            counts[2] += usize::from(a.lemmas[i] == gold.lemma);
            let head = a.heads[i] == gold.head;
            counts[3] += usize::from(head);
            counts[4] += usize::from(head && base(&a.deprels[i]) == base(&gold.deprel));
        }
    }
    let share = |n: usize| n as f64 / words.max(1) as f64;
    Scores {
        words,
        upos: share(counts[0]),
        feats: share(counts[1]),
        lemma: share(counts[2]),
        uas: share(counts[3]),
        las: share(counts[4]),
    }
}

/// Token and word F1 of the model's segmentation of each sentence's `# text`.
pub fn evaluate_tokens(model: &UdModel, sentences: &[Sentence]) -> (f64, f64) {
    let (mut gold_tokens, mut found_tokens, mut tokens_right) = (0usize, 0usize, 0usize);
    let (mut gold_words, mut found_words, mut words_right) = (0usize, 0usize, 0usize);
    for s in sentences {
        let Some(gold) = gold_spans(s) else {
            continue;
        };
        let predicted = model.tokenizer.tokens(&s.text, [0, s.text.len()]);
        gold_tokens += gold.len();
        found_tokens += predicted.len();
        gold_words += s.words.len();
        found_words += predicted.iter().map(|t| t.words.len()).sum::<usize>();
        for (span, words) in &gold {
            if let Some(token) = predicted.iter().find(|t| t.span == *span) {
                tokens_right += 1;
                let same = token
                    .words
                    .iter()
                    .zip(words)
                    .filter(|(a, b)| a.to_lowercase() == b.to_lowercase())
                    .count();
                words_right += same;
            }
        }
    }
    let f1 =
        |right: usize, gold: usize, found: usize| 2.0 * right as f64 / (gold + found).max(1) as f64;
    (
        f1(tokens_right, gold_tokens, found_tokens),
        f1(words_right, gold_words, found_words),
    )
}

/// Each surface token's span in the sentence text and the words it holds.
fn gold_spans(s: &Sentence) -> Option<Vec<([usize; 2], Vec<String>)>> {
    let mut at = 0;
    let mut out = Vec::new();
    for token in &s.surface {
        let skipped = s.text[at..].len() - s.text[at..].trim_start().len();
        at += skipped;
        if !s.text[at..].starts_with(&token.form) {
            return None;
        }
        let end = at + token.form.len();
        let words = s.words[token.words.clone()]
            .iter()
            .map(|w| w.form.clone())
            .collect();
        out.push(([at, end], words));
        at = end;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TREEBANK: &str = "# text = Il parle du chat.\n\
        1\tIl\til\tPRON\t_\tNumber=Sing|Person=3|PronType=Prs\t2\tnsubj\t_\t_\n\
        2\tparle\tparler\tVERB\t_\tMood=Ind|Number=Sing|Person=3|Tense=Pres|VerbForm=Fin\t0\troot\t_\t_\n\
        3-4\tdu\t_\t_\t_\t_\t_\t_\t_\t_\n\
        3\tde\tde\tADP\t_\t_\t5\tcase\t_\t_\n\
        4\tle\tle\tDET\t_\tGender=Masc|Number=Sing\t5\tdet\t_\t_\n\
        5\tchat\tchat\tNOUN\t_\tGender=Masc|Number=Sing\t2\tobl\t_\tSpaceAfter=No\n\
        6\t.\t.\tPUNCT\t_\t_\t2\tpunct\t_\t_\n\
        \n\
        # text = Elle regarde l'homme.\n\
        1\tElle\til\tPRON\t_\tGender=Fem|Number=Sing|Person=3|PronType=Prs\t2\tnsubj\t_\t_\n\
        2\tregarde\tregarder\tVERB\t_\tMood=Ind|Number=Sing|Person=3|Tense=Pres|VerbForm=Fin\t0\troot\t_\t_\n\
        3\tl'\tle\tDET\t_\tNumber=Sing\t4\tdet\t_\tSpaceAfter=No\n\
        4\thomme\thomme\tNOUN\t_\tGender=Masc|Number=Sing\t2\tobj\t_\tSpaceAfter=No\n\
        5\t.\t.\tPUNCT\t_\t_\t2\tpunct\t_\t_\n";

    #[test]
    fn a_model_learns_its_treebank_and_survives_a_round_trip() {
        let sentences = read_conllu(TREEBANK);
        let model = UdModel::train("fr", "test", &sentences, TrainingOptions::default());
        let scores = evaluate(&model, &sentences);
        assert!(scores.upos > 0.99 && scores.uas > 0.99, "{scores:?}");
        let bytes = model.to_bytes();
        let loaded = UdModel::from_bytes(&bytes).unwrap();
        assert_eq!(loaded.to_bytes(), bytes);
        let text = "Il parle du chat.\nElle regarde l'homme.";
        let words = loaded.parse(text).unwrap();
        let forms: Vec<_> = words.iter().map(|w| w.form.as_str()).collect();
        assert_eq!(
            forms,
            ["Il", "parle", "de", "le", "chat", ".", "Elle", "regarde", "l'", "homme", "."]
        );
        assert_eq!(&text[words[2].span[0]..words[2].span[1]], "du");
        assert_eq!(words[3].span, words[2].span);
        assert_eq!(words[1].head, None);
        assert_eq!(words[0].head, Some(1));
        assert_eq!(words[9].deprel, "obj");
        assert_eq!(words[9].head, Some(7));
        assert_eq!(evaluate_tokens(&loaded, &sentences), (1.0, 1.0));
        // Spaces wider than a byte, as French sets them, before a word that ends a sentence.
        let spaced = "Il parle du\u{a0}chat.\u{2009}Elle regarde\u{202f}l'homme\u{a0}.";
        for w in loaded.parse(spaced).unwrap() {
            assert!(spaced.get(w.span[0]..w.span[1]).is_some(), "{w:?}");
        }
    }

    /// A treebank sentence as parsed words over its own text.
    fn gold_words(s: &Sentence) -> Option<Vec<UdWord>> {
        let spans = gold_spans(s)?;
        let mut out = Vec::new();
        for (token, (span, _)) in s.surface.iter().zip(spans) {
            for w in &s.words[token.words.clone()] {
                out.push(UdWord {
                    span,
                    form: w.form.clone(),
                    lemma: w.lemma.clone(),
                    upos: w.upos.clone(),
                    feats: w.feats.clone(),
                    head: w.head.checked_sub(1),
                    deprel: w.deprel.clone(),
                    sentence: 0,
                });
            }
        }
        Some(out)
    }

    /// Every gold tree of the local UD test sets becomes a forest the extractor accepts.
    #[test]
    #[ignore = "reads UD r2.19 treebanks from UD_TREEBANKS_DIR"]
    fn gold_trees_become_valid_syntax() {
        let root = std::path::PathBuf::from(
            std::env::var_os("UD_TREEBANKS_DIR").expect("UD_TREEBANKS_DIR"),
        );
        for file in [
            "UD_French-GSD/fr_gsd-ud-test.conllu",
            "UD_Spanish-AnCora/es_ancora-ud-test.conllu",
            "UD_Portuguese-Bosque/pt_bosque-ud-test.conllu",
            "UD_Portuguese-Porttinari/pt_porttinari-ud-test.conllu",
            "UD_Italian-MarkIT/it_markit-ud-test.conllu",
            "UD_German-GSD/de_gsd-ud-test.conllu",
        ] {
            let text = std::fs::read_to_string(root.join(file)).expect(file);
            let (mut checked, mut prepositions) = (0, 0);
            for s in read_conllu(&text) {
                let Some(words) = gold_words(&s) else {
                    continue;
                };
                let tokens = syntax_tokens(&words);
                prepositions += tokens
                    .iter()
                    .filter(|t| t.dependency == crate::Dependency::PrepositionalObject)
                    .count();
                let options = crate::types::Options::default();
                crate::analyze_document_with_syntax(&s.text, &options, &tokens, Default::default())
                    .unwrap_or_else(|e| panic!("{file}: {e}: {}", s.text));
                checked += 1;
            }
            assert!(
                checked > 300 && prepositions > checked / 2,
                "{file}: {checked} {prepositions}"
            );
        }
    }

    #[test]
    fn corrupt_models_are_refused_without_panicking() {
        let sentences = read_conllu(TREEBANK);
        let bytes = UdModel::train("fr", "test", &sentences, TrainingOptions::default()).to_bytes();
        for cut in [0, 3, 4, 8, bytes.len() / 2, bytes.len() - 1] {
            assert!(UdModel::from_bytes(&bytes[..cut]).is_err(), "{cut}");
        }
        let mut huge = bytes.clone();
        huge[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(UdModel::from_bytes(&huge).is_err());
        let mut extra = bytes;
        extra.push(0);
        assert!(UdModel::from_bytes(&extra).is_err());
    }
}
