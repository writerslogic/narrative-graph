//! CoNLL-U reading for training and evaluation (<https://universaldependencies.org/format.html>).

/// A syntactic word.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Word {
    pub form: String,
    pub lemma: String,
    pub upos: String,
    pub feats: String,
    /// 1-based index of the governor; 0 for the root.
    pub head: usize,
    pub deprel: String,
}

/// A surface token: one word, or a multiword token such as French `du` (`de` + `le`).
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub form: String,
    /// The words it spells, as a range of indices into [`Sentence::words`].
    pub words: std::ops::Range<usize>,
    pub space_after: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sentence {
    pub text: String,
    pub words: Vec<Word>,
    pub surface: Vec<Surface>,
}

/// Reads the sentences of a CoNLL-U document, skipping empty nodes and malformed lines.
pub fn read(source: &str) -> Vec<Sentence> {
    let mut sentences = Vec::new();
    let mut current = Sentence::default();
    // The multiword token being read: its last word id, form and spacing.
    let mut range: Option<(usize, String, bool, usize)> = None;
    for line in source.lines().chain(std::iter::once("")) {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            if !current.words.is_empty() {
                sentences.push(std::mem::take(&mut current));
            }
            current = Sentence::default();
            range = None;
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            if let Some(text) = comment.trim_start().strip_prefix("text = ") {
                current.text = text.to_string();
            }
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 10 || cols[0].contains('.') {
            continue;
        }
        let space_after = !cols[9].split('|').any(|m| m == "SpaceAfter=No");
        if let Some((first, last)) = cols[0].split_once('-') {
            if let (Ok(first), Ok(last)) = (first.parse::<usize>(), last.parse::<usize>()) {
                range = Some((last, cols[1].to_string(), space_after, first));
            }
            continue;
        }
        let Ok(id) = cols[0].parse::<usize>() else {
            continue;
        };
        let index = current.words.len();
        current.words.push(Word {
            form: cols[1].to_string(),
            lemma: cols[2].to_string(),
            upos: cols[3].to_string(),
            feats: cols[5].to_string(),
            head: cols[6].parse().unwrap_or(0),
            deprel: cols[7].to_string(),
        });
        match &range {
            Some((last, form, space, first)) if id >= *first && id <= *last => {
                if id == *last {
                    let start = index + 1 - (last - first + 1);
                    current.surface.push(Surface {
                        form: form.clone(),
                        words: start..index + 1,
                        space_after: *space,
                    });
                    range = None;
                }
            }
            _ => current.surface.push(Surface {
                form: cols[1].to_string(),
                words: index..index + 1,
                space_after,
            }),
        }
    }
    sentences
}

/// The value of feature `name` in a UD `FEATS` string such as `Number=Sing|Person=3`.
pub fn feature<'a>(feats: &'a str, name: &str) -> Option<&'a str> {
    feats.split('|').find_map(|pair| {
        pair.split_once('=')
            .filter(|(key, _)| *key == name)
            .map(|(_, value)| value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_words_multiword_tokens_and_spacing() {
        let source = "# text = Il parle du chat.\n\
            1\tIl\til\tPRON\t_\tPerson=3\t2\tnsubj\t_\t_\n\
            2\tparle\tparler\tVERB\t_\tPerson=3\t0\troot\t_\t_\n\
            3-4\tdu\t_\t_\t_\t_\t_\t_\t_\t_\n\
            3\tde\tde\tADP\t_\t_\t5\tcase\t_\t_\n\
            4\tle\tle\tDET\t_\t_\t5\tdet\t_\t_\n\
            5\tchat\tchat\tNOUN\t_\t_\t2\tobl\t_\tSpaceAfter=No\n\
            5.1\tx\tx\tX\t_\t_\t_\t_\t_\t_\n\
            6\t.\t.\tPUNCT\t_\t_\t2\tpunct\t_\t_\n";
        let sentences = read(source);
        assert_eq!(sentences.len(), 1);
        let s = &sentences[0];
        assert_eq!(s.text, "Il parle du chat.");
        assert_eq!(s.words.len(), 6);
        assert_eq!(s.words[4].head, 2);
        let forms: Vec<_> = s.surface.iter().map(|t| t.form.as_str()).collect();
        assert_eq!(forms, ["Il", "parle", "du", "chat", "."]);
        assert_eq!(s.surface[2].words, 2..4);
        assert!(!s.surface[3].space_after);
        assert_eq!(feature(&s.words[1].feats, "Person"), Some("3"));
    }
}
