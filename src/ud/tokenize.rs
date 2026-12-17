//! Raw text to UD tokens: sentence breaks, surface tokens, and the syntactic words of multiword
//! tokens, all learned from a treebank's own segmentation.

use super::conllu::Sentence;
use super::io::{Reader, Writer};
use crate::error::Result;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A surface token of the input and the syntactic words it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub span: [usize; 2],
    pub words: Vec<String>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Tokenizer {
    /// Elided words split from what follows, ending in an apostrophe: `l'`, `dell'`, `qu'`.
    prefixes: BTreeSet<String>,
    /// Words that end in an apostrophe and stand alone: Italian `po'`.
    apostrophe_words: BTreeSet<String>,
    /// Hyphenated endings split from their verb: French `-il`, `-t-il`.
    suffixes: BTreeSet<String>,
    /// Words ending in a period that keep it: `M.`, `etc.`.
    abbreviations: BTreeSet<String>,
    /// Multiword tokens by lowercase form, with how often the form was split and seen.
    multiword: BTreeMap<String, (Vec<String>, u32, u32)>,
    /// Pronouns written after a hyphen as part of one token: Portuguese `disse-lhe`.
    hyphen_clitics: BTreeSet<String>,
    /// Pronoun endings joined to a verb without a hyphen: Spanish `-melo`, Italian `-gli`.
    clitic_endings: BTreeMap<String, Vec<String>>,
    /// Verb forms, without accents, that take such endings.
    clitic_hosts: BTreeSet<String>,
}

fn normalize(word: &str) -> String {
    word.to_lowercase().replace('\u{2019}', "'")
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '\u{2019}'
}

fn is_joiner(c: char) -> bool {
    matches!(
        c,
        '-' | '\'' | '\u{2019}' | '.' | ',' | '/' | ':' | '@' | '_' | '\u{2010}' | '\u{2011}'
    )
}

/// Lowercase with the acute, grave and circumflex accents of Romance verb stems removed.
fn plain(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' => 'a',
            'é' | 'è' | 'ê' => 'e',
            'í' | 'ì' | 'î' => 'i',
            'ó' | 'ò' | 'ô' => 'o',
            'ú' | 'ù' | 'û' => 'u',
            c => c,
        })
        .collect()
}

impl Tokenizer {
    pub fn learn(sentences: &[Sentence]) -> Self {
        let mut t = Self::default();
        let mut seen: HashMap<String, u32> = HashMap::new();
        let mut split: HashMap<String, BTreeMap<Vec<String>, u32>> = HashMap::new();
        for s in sentences {
            for (i, token) in s.surface.iter().enumerate() {
                let form = normalize(&token.form);
                *seen.entry(form.clone()).or_default() += 1;
                let next = s.surface.get(i + 1);
                let joined = !token.space_after && next.is_some();
                if form.ends_with('\'') && form.chars().count() > 1 {
                    let before_word =
                        next.is_some_and(|n| n.form.starts_with(char::is_alphanumeric));
                    if joined && before_word {
                        t.prefixes.insert(form.clone());
                    } else {
                        t.apostrophe_words.insert(form.clone());
                    }
                }
                let previous = i.checked_sub(1).map(|p| &s.surface[p]);
                if form.starts_with('-')
                    && form[1..].starts_with(char::is_alphabetic)
                    && previous
                        .is_some_and(|p| !p.space_after && p.form.ends_with(char::is_alphabetic))
                {
                    t.suffixes.insert(form.clone());
                }
                if form.ends_with('.') && form.chars().any(char::is_alphabetic) && form.len() > 1 {
                    t.abbreviations.insert(form.clone());
                }
                if token.words.len() > 1 {
                    let words: Vec<String> = s.words[token.words.clone()]
                        .iter()
                        .map(|w| normalize(&w.form))
                        .collect();
                    *split
                        .entry(form.clone())
                        .or_default()
                        .entry(words.clone())
                        .or_default() += 1;
                    t.learn_clitics(&form, &words, &s.words[token.words.clone()]);
                }
            }
        }
        for (form, expansions) in split {
            let (words, count) = expansions
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .expect("a split form has an expansion");
            let total = seen.get(&form).copied().unwrap_or(count);
            t.multiword.insert(form, (words, count, total));
        }
        t
    }

    fn learn_clitics(&mut self, form: &str, words: &[String], syntax: &[super::conllu::Word]) {
        let host = &syntax[0];
        if !matches!(host.upos.as_str(), "VERB" | "AUX")
            || syntax[1..].iter().any(|w| w.upos != "PRON")
        {
            return;
        }
        if let Some((_, clitic)) = form.rsplit_once('-') {
            if words.len() == 2 && !clitic.is_empty() {
                self.hyphen_clitics.insert(clitic.to_string());
            }
            return;
        }
        // The ending is what follows the host's spelling, accents aside: `dá|melo` for `da me lo`.
        let host_form = plain(&words[0]);
        let spelled = plain(form);
        let chars: Vec<char> = form.chars().collect();
        let host_chars = host_form.chars().count();
        if spelled.starts_with(&host_form) && host_chars < chars.len() {
            let ending: String = chars[host_chars..].iter().collect();
            self.clitic_endings.insert(ending, words[1..].to_vec());
            self.clitic_hosts.insert(host_form);
        }
    }

    /// Sentence spans of `text`: a line break always ends one, and so does final punctuation
    /// before a space and a capital, digit, quote or dash, unless it closes an abbreviation.
    pub fn sentences(&self, text: &str) -> Vec<[usize; 2]> {
        let mut out = Vec::new();
        let mut start = None::<usize>;
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let mut i = 0;
        while i < chars.len() {
            let (at, c) = chars[i];
            if c == '\n' {
                if let Some(s) = start.take() {
                    out.push([s, at]);
                }
                i += 1;
                continue;
            }
            if !c.is_whitespace() && start.is_none() {
                start = Some(at);
            }
            if matches!(
                c,
                '.' | '!' | '?' | '\u{2026}' | '\u{3002}' | '\u{ff01}' | '\u{ff1f}'
            ) {
                let mut j = i + 1;
                while j < chars.len()
                    && (matches!(chars[j].1, '.' | '!' | '?' | '\u{2026}') || is_closer(chars[j].1))
                {
                    j += 1;
                }
                let end = chars.get(j).map_or(text.len(), |&(a, _)| a);
                let next = chars[j..].iter().find(|(_, c)| !c.is_whitespace());
                let spaced = chars.get(j).map_or(true, |&(_, c)| c.is_whitespace());
                let opens = next.map_or(true, |&(_, n)| {
                    n.is_uppercase() || n.is_numeric() || "\"“«»„¿¡—–-(‘'".contains(n)
                });
                if spaced && opens && !(c == '.' && self.ends_abbreviation(text, start, at)) {
                    if let Some(s) = start.take() {
                        out.push([s, end]);
                    }
                }
                i = j;
                continue;
            }
            i += 1;
        }
        if let Some(s) = start {
            let end = text.trim_end().len();
            if end > s {
                out.push([s, end]);
            }
        }
        out
    }

    fn ends_abbreviation(&self, text: &str, start: Option<usize>, period: usize) -> bool {
        let from = start.unwrap_or(0);
        let word_start = text[from..period]
            .char_indices()
            .rfind(|&(_, c)| c.is_whitespace())
            .map_or(from, |(w, c)| from + w + c.len_utf8());
        let word = &text[word_start..=period];
        self.abbreviations.contains(&normalize(word))
    }

    /// The tokens of one sentence, `text[span]`, with offsets into `text`.
    pub fn tokens(&self, text: &str, span: [usize; 2]) -> Vec<Token> {
        let mut pieces = Vec::new();
        let sentence = &text[span[0]..span[1]];
        let mut chunk_start = None::<usize>;
        for (i, c) in sentence
            .char_indices()
            .chain(std::iter::once((sentence.len(), ' ')))
        {
            if c.is_whitespace() {
                if let Some(s) = chunk_start.take() {
                    self.split_chunk(sentence, s, i, &mut pieces);
                }
            } else if chunk_start.is_none() {
                chunk_start = Some(i);
            }
        }
        pieces
            .into_iter()
            .map(|(a, b)| {
                let surface = &sentence[a..b];
                Token {
                    span: [span[0] + a, span[0] + b],
                    words: self.words(surface),
                }
            })
            .collect()
    }

    fn split_chunk(&self, text: &str, from: usize, to: usize, out: &mut Vec<(usize, usize)>) {
        let chars: Vec<(usize, char)> = text[from..to]
            .char_indices()
            .map(|(i, c)| (from + i, c))
            .collect();
        let mut raw: Vec<(usize, usize, bool)> = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let (at, c) = chars[i];
            if c.is_alphanumeric() {
                let mut j = i + 1;
                while j < chars.len() {
                    let d = chars[j].1;
                    if d.is_alphanumeric() {
                        j += 1;
                    } else if is_joiner(d)
                        && chars.get(j + 1).is_some_and(|n| n.1.is_alphanumeric())
                    {
                        j += 2;
                    } else {
                        break;
                    }
                }
                let end = chars.get(j).map_or(to, |&(a, _)| a);
                raw.push((at, end, true));
                i = j;
            } else {
                let mut j = i + 1;
                while j < chars.len() && chars[j].1 == c {
                    j += 1;
                }
                let end = chars.get(j).map_or(to, |&(a, _)| a);
                raw.push((at, end, false));
                i = j;
            }
        }
        let mut k = 0;
        while k < raw.len() {
            let (a, mut b, word) = raw[k];
            // `M.` and `po'` keep the mark that follows them.
            if word {
                if let Some(&(_, mark_end, false)) = raw.get(k + 1) {
                    let joined = normalize(&text[a..mark_end]);
                    let mark = &text[b..mark_end];
                    if (mark == "." && self.abbreviations.contains(&joined))
                        || (mark.chars().count() == 1
                            && mark.starts_with(is_apostrophe)
                            && self.apostrophe_words.contains(&joined))
                    {
                        b = mark_end;
                        k += 1;
                    }
                }
                self.split_word(text, a, b, out);
            } else {
                out.push((a, b));
            }
            k += 1;
        }
    }

    fn split_word(&self, text: &str, mut a: usize, b: usize, out: &mut Vec<(usize, usize)>) {
        // Elided prefixes, left to right: `qu'` then `l'` in `qu'l'...`.
        while let Some(p) = text[a..b].find(is_apostrophe) {
            let end = a + p + text[a + p..].chars().next().map_or(1, char::len_utf8);
            if end < b && self.prefixes.contains(&normalize(&text[a..end])) {
                out.push((a, end));
                a = end;
            } else {
                break;
            }
        }
        // Hyphenated endings, outermost first: `donne-le-moi` gives `-moi`, then `-le`.
        let mut tail = Vec::new();
        let mut end = b;
        'outer: loop {
            for (h, _) in text[a..end].match_indices('-') {
                let at = a + h;
                if at > a && self.suffixes.contains(&normalize(&text[at..end])) {
                    tail.push((at, end));
                    end = at;
                    continue 'outer;
                }
            }
            break;
        }
        out.push((a, end));
        out.extend(tail.into_iter().rev());
    }

    /// The syntactic words a surface token spells.
    pub fn words(&self, surface: &str) -> Vec<String> {
        let form = normalize(surface);
        let capital = surface.starts_with(char::is_uppercase);
        let cased = |mut words: Vec<String>| {
            if capital {
                if let Some(first) = words.first_mut() {
                    let mut chars = first.chars();
                    if let Some(c) = chars.next() {
                        *first = c.to_uppercase().chain(chars).collect();
                    }
                }
            }
            words
        };
        if let Some((words, split, total)) = self.multiword.get(&form) {
            if split * 2 >= *total {
                return cased(words.clone());
            }
            return vec![surface.to_string()];
        }
        if let Some((host, clitic)) = surface.rsplit_once('-') {
            if !host.is_empty() && self.hyphen_clitics.contains(&normalize(clitic)) {
                return vec![host.to_string(), clitic.to_lowercase()];
            }
        }
        let chars: Vec<char> = surface.chars().collect();
        for cut in 2..chars.len() {
            let ending: String = chars[cut..].iter().collect::<String>().to_lowercase();
            let Some(clitics) = self.clitic_endings.get(&ending) else {
                continue;
            };
            let host = plain(&chars[..cut].iter().collect::<String>());
            if self.clitic_hosts.contains(&host) {
                let mut words = vec![host];
                words.extend(clitics.iter().cloned());
                return cased(words);
            }
        }
        vec![surface.to_string()]
    }

    pub fn write(&self, out: &mut Writer) {
        for set in [
            &self.prefixes,
            &self.apostrophe_words,
            &self.suffixes,
            &self.abbreviations,
            &self.hyphen_clitics,
            &self.clitic_hosts,
        ] {
            out.strs(&set.iter().collect::<Vec<_>>());
        }
        out.len(self.multiword.len());
        for (form, (words, split, total)) in &self.multiword {
            out.str(form);
            out.strs(words);
            out.u32(*split);
            out.u32(*total);
        }
        out.len(self.clitic_endings.len());
        for (ending, words) in &self.clitic_endings {
            out.str(ending);
            out.strs(words);
        }
    }

    pub fn read(input: &mut Reader<'_>) -> Result<Self> {
        let mut set = || -> Result<BTreeSet<String>> { Ok(input.strs()?.into_iter().collect()) };
        let prefixes = set()?;
        let apostrophe_words = set()?;
        let suffixes = set()?;
        let abbreviations = set()?;
        let hyphen_clitics = set()?;
        let clitic_hosts = set()?;
        let mut multiword = BTreeMap::new();
        for _ in 0..input.len(16)? {
            let form = input.str()?;
            let words = input.strs()?;
            let split = input.u32()?;
            let total = input.u32()?;
            multiword.insert(form, (words, split, total));
        }
        let mut clitic_endings = BTreeMap::new();
        for _ in 0..input.len(8)? {
            let ending = input.str()?;
            clitic_endings.insert(ending, input.strs()?);
        }
        Ok(Self {
            prefixes,
            apostrophe_words,
            suffixes,
            abbreviations,
            multiword,
            hyphen_clitics,
            clitic_endings,
            clitic_hosts,
        })
    }
}

fn is_closer(c: char) -> bool {
    matches!(
        c,
        '"' | '\u{201d}' | '\u{2019}' | '\u{bb}' | '\u{ab}' | ')' | ']'
    )
}
