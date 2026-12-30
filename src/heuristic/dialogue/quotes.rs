use crate::heuristic::pack::{lists, LanguagePack};

#[derive(Debug, Default, Clone)]
pub struct QuoteMap {
    /// Byte ranges `[open, close)` of spoken text, quote marks included.
    ranges: Vec<(usize, usize)>,
    pub open_at_end: bool,
    /// The quote still open at the end began with a curly single mark.
    /// The mark that opened the quote left open at the end.
    pub opener_at_end: Option<char>,
    /// The sentence is a dash-introduced speaker turn.
    pub turn: bool,
}

const OPENERS: [char; 8] = [
    '\u{201C}', '\u{201E}', '\u{00AB}', '\u{00BB}', '\u{300C}', '\u{300E}', '\u{2039}', '\u{201A}',
];
const REVERSED_OPENER: char = '\u{00BB}';
const SINGLE_OPENER: char = '\u{2018}';
const CLOSERS: [char; 3] = ['\u{201D}', '\u{00BB}', '\u{300D}'];
/// Closers that end only the quote their own opener began: 』 and the single guillemet ›.
const PAIRED_CLOSERS: [char; 2] = ['\u{300F}', '\u{203A}'];
/// German and Polish open a single quote with ‚, which a ‘ or ’ closes.
const LOW_SINGLE_OPENER: char = '\u{201A}';
/// The dash that opens a speaker turn, and the mark a carried turn is keyed by.
pub(crate) const TURN_DASH: char = '\u{2014}';
const SINGLE_CLOSER: char = '\u{2019}';

/// What `--` reads as in a text that opens speech with it: the dash of Windows-1252, which is as long.
const HYPHEN_DASH: &str = "\u{97}";

fn is_dash(c: char) -> bool {
    matches!(c, '\u{2014}' | '\u{2013}' | '\u{97}')
}

pub fn is_quote_mark(c: char) -> bool {
    c == '"' || OPENERS.contains(&c) || CLOSERS.contains(&c) || PAIRED_CLOSERS.contains(&c)
}

/// A mark that can open speech, including the curly single quote that a nested quotation also uses.
pub fn is_speech_mark(c: char) -> bool {
    c == SINGLE_OPENER || is_quote_mark(c)
}

pub(in crate::heuristic) fn has_paired_quote_marks(text: &str) -> bool {
    matches!(
        (text.chars().next(), text.chars().next_back()),
        (Some('"'), Some('"'))
            | (Some('“' | '„'), Some('”'))
            | (Some('«'), Some('»'))
            | (Some('「'), Some('」'))
            | (Some('‘'), Some('’'))
            | (Some('\''), Some('\''))
    )
}

const REPORTING: [&str; 8] = [
    "said",
    "says",
    "asked",
    "replied",
    "cried",
    "whispered",
    "shouted",
    "answered",
];

/// A single-quoted phrase is speech after punctuation, a dash, a line start or a reporting verb;
/// after any other word it is a title or scare quote.
fn opens_speech(before: &str) -> bool {
    let before = before.trim_end();
    match before.chars().last() {
        None => true,
        Some(c) if !c.is_alphanumeric() => true,
        _ => before
            .rsplit(|c: char| !c.is_alphabetic())
            .next()
            .is_some_and(|w| REPORTING.contains(&w.to_lowercase().as_str())),
    }
}

/// Whether `c` closes a quote begun by `opener`: `„` closes with either curly double mark and `»` with `«`.
fn closes(opener: char, c: char) -> bool {
    match opener {
        '\u{201E}' => c == '\u{201C}' || c == '\u{201D}',
        REVERSED_OPENER => c == '\u{00AB}',
        '\u{00AB}' => c == '\u{00BB}',
        '\u{2039}' => c == '\u{203A}',
        '\u{300C}' => c == '\u{300D}',
        '\u{300E}' => c == '\u{300F}',
        _ => CLOSERS.contains(&c),
    }
}

/// Carries a quotation left open from one sentence of a text to the next.
pub(crate) struct Carry {
    open: Option<char>,
    previous_end: usize,
    paragraph_break: usize,
    /// Each line is a paragraph, so one line break separates as a blank line does elsewhere.
    line_paragraphs: bool,
    /// The quotations of a text that marks speech with `'`; empty for any other text.
    singles: Vec<[usize; 2]>,
    /// The text marks speech with an opening dash alone, whatever its language does.
    dashes: bool,
    /// That dash is written `--`, as plain text writes the dash of a dash dialogue language.
    hyphens: bool,
}

/// Fewer closing marks than this do not show that a text marks speech with `'`.
const MIN_SINGLE_CLOSERS: usize = 3;

/// One sentence's quotations, as [`Carry::scan`] reads them.
pub(crate) struct Scanned {
    pub quotes: QuoteMap,
    /// The sentence continues a quotation left open before it.
    pub opened: bool,
    pub paragraph_start: bool,
    /// Line breaks between the previous sentence and this one.
    pub breaks: usize,
}

impl Carry {
    pub(crate) fn new(text: &str, pack: &LanguagePack) -> Self {
        let line_paragraphs = crate::text::lines_are_paragraphs(text);
        let hyphens = text.contains("--")
            && (dash_speech(&join_hyphens(text), pack)
                || pack.dash_dialogue && opens_hyphen_turn(text, line_paragraphs));
        Self {
            open: None,
            previous_end: 0,
            singles: straight_single_speech(text),
            dashes: hyphens || dash_speech(text, pack),
            hyphens,
            line_paragraphs,
            paragraph_break: if crate::heuristic::context::has_blank_line(text) && !line_paragraphs
            {
                2
            } else {
                1
            },
        }
    }

    /// Scan `sentence`, which starts at byte `start` of `text`; sentences come in order.
    pub(crate) fn scan(
        &mut self,
        text: &str,
        sentence: &str,
        start: usize,
        pack: &LanguagePack,
    ) -> Scanned {
        let breaks = text[self.previous_end..start]
            .bytes()
            .filter(|&c| c == b'\n')
            .count()
            * (1 + usize::from(self.line_paragraphs));
        let paragraph_start = breaks >= self.paragraph_break;
        if !self.singles.is_empty() {
            let end = start + sentence.len();
            self.previous_end = end;
            let first = self.singles.partition_point(|span| span[1] <= start);
            let inside = self.singles[first..].iter().take_while(|s| s[0] < end);
            let open_at_end = inside.clone().any(|span| span[1] > end);
            return Scanned {
                opened: inside.clone().any(|span| span[0] < start),
                quotes: QuoteMap {
                    ranges: inside
                        .map(|&[a, b]| (a.max(start) - start, b.min(end) - start))
                        .collect(),
                    open_at_end,
                    opener_at_end: open_at_end.then_some('\''),
                    turn: false,
                },
                paragraph_start,
                breaks,
            };
        }
        // A quote left open continues onto a new line unless that line opens with its own mark.
        let opened = self.open.filter(|&opener| {
            !paragraph_start
                || opener != TURN_DASH && !sentence.trim_start().starts_with(is_speech_mark)
        });
        let joined = self.hyphens.then(|| join_hyphens(sentence));
        let marked = joined.as_deref().unwrap_or(sentence);
        // “—Is it long? Stephen asked.” is two sentences, the second of them the tag.
        let asked = pack.is_english()
            && opened == Some(TURN_DASH)
            && text[..start].trim_end().ends_with(['?', '!']);
        let quotes = QuoteMap::scan_marked(marked, opened, pack, self.dashes, asked);
        self.open = quotes.opener_at_end;
        self.previous_end = start + sentence.len();
        Scanned {
            quotes,
            opened: opened.is_some(),
            paragraph_start,
            breaks,
        }
    }
}

/// Fewer turns than this do not show that a text marks speech with an opening dash.
const MIN_DASH_TURNS: usize = 3;

/// Whether a text marks speech with an opening dash alone, as Joyce does: a dash and a capital open
/// lines or follow a colon, one such line has a verb of speaking, and hardly any quotation mark is in
/// use.
fn dash_speech(text: &str, pack: &LanguagePack) -> bool {
    let turns = text.lines().filter(|line| {
        let line = line.trim_start();
        let at = (!line.starts_with(is_dash)).then(|| inner_turn(line));
        at.unwrap_or(Some(0)).is_some_and(|at| {
            let turn = line[at..].trim_start_matches(|c: char| is_dash(c) || c.is_whitespace());
            turn.starts_with(char::is_uppercase)
        })
    });
    let count = turns.clone().count();
    count >= MIN_DASH_TURNS
        && turns.clone().any(|turn| {
            turn.split(|c: char| !c.is_alphabetic())
                .any(|word| lists(pack.speech_verbs, word))
        })
        && text.chars().filter(|&c| is_speech_mark(c)).count() < count
}

/// Whether a paragraph of `text` opens a turn with `--`, at its start or after a colon, in a
/// language whose dialogue a dash opens. A `--` pause opens nothing, also where a wrapped line
/// starts with it: without blank lines, only a line that ends a sentence ends a paragraph.
fn opens_hyphen_turn(text: &str, line_paragraphs: bool) -> bool {
    let blank_lines = crate::heuristic::context::has_blank_line(text);
    let mut may_open = true;
    text.lines().any(|line| {
        let ended = line.trim_end();
        let starts = std::mem::replace(
            &mut may_open,
            line_paragraphs
                || ended.is_empty()
                || ended.ends_with(':')
                || !blank_lines && crate::text::ends_sentence(ended),
        );
        let line = join_hyphens(line);
        starts && line.trim_start().starts_with(HYPHEN_DASH) || inner_turn(&line).is_some()
    })
}

/// `text` with every `--` as one dash of the same length in bytes, so that positions hold. A line
/// of three or more hyphens alone is a rule between scenes and stays.
fn join_hyphens(text: &str) -> String {
    let is_rule = |line: &str| line.len() > 2 && line.bytes().all(|b| b == b'-');
    text.split_inclusive('\n')
        .map(|line| {
            if is_rule(line.trim()) {
                line.to_owned()
            } else {
                line.replace("--", HYPHEN_DASH)
            }
        })
        .collect()
}

/// The quotations of a text whose speech stands between straight single quotes, or none when it
/// uses other marks. A straight single quote is also an apostrophe, so the text as a whole decides.
fn straight_single_speech(text: &str) -> Vec<[usize; 2]> {
    let ends_speech = |at: usize| {
        text[..at].ends_with([',', '.', '!', '?', ';', ':', '-', '\u{2014}', ')', '_'])
            && !text[at + 1..].starts_with(char::is_alphanumeric)
    };
    let closers = text
        .match_indices('\'')
        .filter(|&(at, _)| ends_speech(at))
        .count();
    let others = text.matches(['"', '\u{201C}', SINGLE_OPENER, '\u{AB}', '\u{201E}']);
    if closers < MIN_SINGLE_CLOSERS || closers <= others.count() {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let mut paragraphs = paragraphs(text).peekable();
    while let Some([from, to]) = paragraphs.next() {
        let continues = paragraphs
            .peek()
            .is_some_and(|next| text[next[0]..].starts_with('\''));
        let marks: Vec<usize> = text[from..to]
            .match_indices('\'')
            .map(|(at, _)| from + at)
            .collect();
        let opens = |at: usize| {
            let before = text[from..at].chars().next_back();
            let after = &text[at + 1..to];
            let bound = before.map_or(true, |c| matches!(c, ',' | ':' | '-' | '\u{2014}' | '('));
            let word = after
                .split(|c: char| !c.is_alphabetic())
                .next()
                .unwrap_or("");
            (bound || before.is_some_and(char::is_whitespace) && !is_elided(word))
                && after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '"'))
        };
        let mut i = 0;
        while let Some(&start) = marks.get(i) {
            i += 1;
            if !opens(start) {
                continue;
            }
            // A mark after a letter may be an apostrophe (`wi' the`), so it ends only a phrase quoted
            // in mid-clause (`the 'fragile' label`) or one that no punctuated mark ends.
            let rest = &marks[i..];
            let punctuated = rest.iter().position(|&at| ends_speech(at));
            let phrase = text[from..start]
                .trim_end()
                .ends_with(|c: char| c.is_alphanumeric());
            let limit = punctuated.unwrap_or(rest.len());
            let bare = rest[..limit].iter().position(|&at| {
                !text[at + 1..].starts_with(char::is_alphanumeric)
                    && (punctuated.is_none()
                        || phrase && rest[..limit].iter().any(|&next| next > at && opens(next)))
            });
            if let Some(n) = bare.or(punctuated) {
                spans.push([start, rest[n] + 1]);
                i += n + 1;
            } else if continues {
                spans.push([start, to]);
                break;
            }
        }
    }
    spans
}

/// Whether a word written after `'` has lost its opening letters (`'tis`) and is not quoted.
fn is_elided(word: &str) -> bool {
    const ELIDED: [&str; 12] = [
        "tis", "twas", "twere", "twill", "twould", "em", "ee", "til", "cause", "bout", "round",
        "un",
    ];
    ELIDED.iter().any(|e| e.eq_ignore_ascii_case(word))
}

/// The paragraphs of `text` without the space around them: its lines when it has no blank line.
fn paragraphs(text: &str) -> impl Iterator<Item = [usize; 2]> + '_ {
    let blank =
        crate::heuristic::context::has_blank_line(text) && !crate::text::lines_are_paragraphs(text);
    let mut lines = text.split_inclusive('\n').scan(0, |at, line| {
        let start = *at;
        *at += line.len();
        let body = line.trim();
        let from = start + (line.len() - line.trim_start().len());
        Some((!body.is_empty()).then_some([from, from + body.len()]))
    });
    std::iter::from_fn(move || {
        let mut found: Option<[usize; 2]> = None;
        for line in lines.by_ref() {
            match (line, &mut found) {
                (Some(line), None) if !blank => return Some(line),
                (Some(line), None) => found = Some(line),
                (Some(line), Some(all)) => all[1] = line[1],
                (None, Some(_)) => return found,
                (None, None) => {}
            }
        }
        found
    })
}

impl QuoteMap {
    pub(crate) fn ranges(&self) -> &[(usize, usize)] {
        &self.ranges
    }

    /// Whether a quotation of `sentence` begins with a straight single quote.
    pub(crate) fn opens_straight(&self, sentence: &str) -> bool {
        self.ranges
            .iter()
            .any(|&(at, _)| sentence[at..].starts_with('\''))
    }

    #[cfg(test)]
    pub fn scan(text: &str, open: bool) -> Self {
        Self::scan_carrying(text, open.then_some('\u{201C}'))
    }

    /// `scan_dialogue` for a pack, which also splits the tags that French writes inside a quotation
    /// and the tags that follow a comma in a dash turn: “— Non voglio, disse Elena.”
    pub fn scan_in(text: &str, carried: Option<char>, pack: &LanguagePack) -> Self {
        Self::scan_marked(text, carried, pack, false, false)
    }

    /// `scan_in` for a text that may mark speech with dashes though its language does not. `asked`: the
    /// turn's last sentence was a question or an exclamation, so that this one may be its tag.
    fn scan_marked(
        text: &str,
        carried: Option<char>,
        pack: &LanguagePack,
        dashes: bool,
        asked: bool,
    ) -> Self {
        let mut map = Self::scan_dialogue(text, carried, dashes || pack.dash_dialogue);
        if pack.inverted_tags || map.turn {
            map.ranges = split_tags(text, &map.ranges, map.turn, asked, pack);
            // Outside French and English, speech after a turn's tag needs a new dash, as it does after
            // “— disse Ana.”
            let cut = map
                .ranges
                .last()
                .map_or(true, |&(_, end)| end < text.trim_end().len());
            if map.turn && !pack.inverted_tags && !pack.is_english() && cut {
                map.open_at_end = false;
                map.opener_at_end = None;
            }
        }
        map
    }

    /// `carried` is the opening mark of a quote the previous sentence left open.
    #[cfg(test)]
    pub fn scan_carrying(text: &str, carried: Option<char>) -> Self {
        Self::scan_dialogue(text, carried, false)
    }

    /// With `dashes`, a sentence opening with a dash, or continuing a turn that did, is a speaker turn:
    /// the speech runs to the next spaced dash, where a tag begins, and resumes at a later one.
    pub fn scan_dialogue(text: &str, carried: Option<char>, dashes: bool) -> Self {
        // A dash that ends its line closes the turn before it, as Italian writes “— Vieni! —”.
        if let Some(close) = dashes.then(|| closing_dash(text)).flatten() {
            let mut map = Self::scan_dialogue(&text[close..], None, true);
            for range in &mut map.ranges {
                *range = (range.0 + close, range.1 + close);
            }
            return map;
        }
        if dashes
            && (carried == Some(TURN_DASH)
                || carried.is_none() && text.trim_start().starts_with(is_dash))
        {
            let continued = carried.is_some() && !text.trim_start().starts_with(is_dash);
            return Self::scan_turn(text, continued);
        }
        // A turn can open inside a sentence, after a colon or at the start of a line:
        // “Mirando a Aldeacorba, decía:\n—No volveré más allá.”
        if let Some(at) = dashes.then(|| inner_turn(text)).flatten() {
            if carried.is_none() {
                let mut map = Self::scan_turn(&text[at..], false);
                for range in &mut map.ranges {
                    *range = (range.0 + at, range.1 + at);
                }
                return map;
            }
        }
        let mut ranges = Vec::new();
        let mut open = carried.map(|opener| (0usize, opener));
        let mut nested = 0usize;

        let mut chars = text.char_indices().peekable();
        let mut before = None::<char>;
        while let Some((pos, c)) = chars.next() {
            let after = chars.peek().map(|&(_, n)| n);
            let apostrophe = before.is_some_and(char::is_alphanumeric)
                && after.is_some_and(char::is_alphanumeric);
            before = Some(c);
            if c == SINGLE_CLOSER {
                if apostrophe
                    || !open.is_some_and(|(_, opener)| {
                        matches!(opener, SINGLE_OPENER | LOW_SINGLE_OPENER)
                    })
                {
                    continue;
                }
                // A plural possessive (`James’ bags`) shares the mark with the closing quote after it.
                let possessive = text[..pos].ends_with('s')
                    && after.is_some_and(char::is_whitespace)
                    && text[pos + c.len_utf8()..]
                        .split('\n')
                        .next()
                        .is_some_and(|rest| rest.contains(SINGLE_CLOSER));
                if possessive {
                    continue;
                }
                if nested > 0 {
                    nested -= 1;
                } else if let Some((from, _)) = open.take() {
                    ranges.push((from, pos + c.len_utf8()));
                }
            } else if c == SINGLE_OPENER {
                match open {
                    Some((from, LOW_SINGLE_OPENER)) => {
                        ranges.push((from, pos + c.len_utf8()));
                        open = None;
                    }
                    None if opens_speech(&text[..pos]) => open = Some((pos, c)),
                    Some((_, SINGLE_OPENER)) => nested += 1,
                    _ => {}
                }
            } else if c == '"' {
                match open.take() {
                    Some((from, _)) => ranges.push((from, pos + 1)),
                    None => open = Some((pos, c)),
                }
                nested = 0;
            } else if let Some((from, opener)) = open {
                if closes(opener, c) {
                    ranges.push((from, pos + c.len_utf8()));
                    open = None;
                    nested = 0;
                }
            } else if OPENERS.contains(&c) {
                let spaced = text[..pos]
                    .chars()
                    .next_back()
                    .map_or(true, |b| b.is_whitespace() || "([—–:«„“".contains(b));
                if c != LOW_SINGLE_OPENER || spaced && after.is_some_and(char::is_alphabetic) {
                    open = Some((pos, c));
                    nested = 0;
                }
            }
        }

        if let Some((from, _)) = open {
            ranges.push((from, text.len()));
        }
        Self {
            ranges,
            open_at_end: open.is_some(),
            opener_at_end: open.map(|(_, opener)| opener),
            turn: false,
        }
    }

    fn scan_turn(text: &str, continued: bool) -> Self {
        let mut ranges = Vec::new();
        let mut from = continued.then_some(0);
        let mut before = None::<char>;
        for (pos, c) in text.char_indices() {
            let spaced = before.map_or(true, char::is_whitespace);
            before = Some(c);
            // Speech gives way to a tag at a dash after a space. The tag ends at its next dash, which
            // Spanish writes against the tag's last word: “—Me voy —dijo Ana—. No vuelvo.”
            if !is_dash(c) || from.is_some() && !spaced {
                continue;
            }
            match from.take() {
                Some(start) => ranges.push((start, pos + c.len_utf8())),
                None => from = Some(pos),
            }
        }
        if let Some(start) = from {
            ranges.push((start, text.trim_end().len()));
        }
        Self {
            ranges,
            open_at_end: from.is_some(),
            opener_at_end: from.map(|_| TURN_DASH),
            turn: true,
        }
    }

    /// The ranges are sorted and disjoint, so the only candidate is the last one starting at or before `pos`.
    pub fn range_at(&self, pos: usize) -> Option<(usize, usize)> {
        let after = self.ranges.partition_point(|&(a, _)| a <= pos);
        after
            .checked_sub(1)
            .map(|i| self.ranges[i])
            .filter(|&(_, b)| pos < b)
    }

    pub fn inside(&self, pos: usize) -> bool {
        self.range_at(pos).is_some()
    }

    pub fn contains_span(&self, text: &str, start: usize, end: usize) -> bool {
        if end <= start {
            return true;
        }
        let first = self.inside(start);
        let last = self.inside(end - 1);
        first == last && !text[start..end].chars().any(is_quote_mark)
    }
}

/// The end of a dash that opens `text` and ends its line.
fn closing_dash(text: &str) -> Option<usize> {
    let lead = text.len() - text.trim_start().len();
    let dash = text[lead..].chars().next().filter(|&c| is_dash(c))?;
    let after = lead + dash.len_utf8();
    let line = text[after..].split('\n').next().unwrap_or("");
    line.trim().is_empty().then_some(after)
}

/// Where a dash opens a turn after a colon or at the start of a line, past the sentence's start.
fn inner_turn(text: &str) -> Option<usize> {
    text.char_indices().skip(1).find_map(|(at, c)| {
        if !is_dash(c) {
            return None;
        }
        let before = &text[..at];
        let lead = before.trim_end_matches([' ', '\t', '\u{a0}']);
        (lead.ends_with([':', '\n']) && !before.trim().is_empty()).then_some(at)
    })
}

/// Tags inside a quotation or turn become narration between two quoted ranges, so that
/// `« Oui, dit-il, je viens. »` reads as `« Oui, » dit-il, « je viens. »`. Only French writes them
/// inside guillemets.
fn split_tags(
    text: &str,
    ranges: &[(usize, usize)],
    turn: bool,
    asked: bool,
    pack: &LanguagePack,
) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(ranges.len());
    for &(from, to) in ranges {
        let opens = turn || pack.inverted_tags && text[from..].starts_with('\u{ab}');
        match opens.then(|| incise(text, from, to, asked, pack)).flatten() {
            Some((before, after)) => {
                out.extend((before > from).then_some((from, before)));
                out.extend(after.map(|after| (after, to)));
            }
            None => out.push((from, to)),
        }
    }
    out
}

/// Whether what follows a verb of speaking makes it a statement and no tag: `Nobody said that.`
fn states(tail: &str) -> bool {
    let next = tail
        .trim_start()
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    lists(
        &[
            "that",
            "this",
            "it",
            "so",
            "what",
            "nothing",
            "how",
            "why",
            "if",
            "whether",
            "no",
            "yes",
            "anything",
            "something",
        ],
        next,
    )
}

/// Where the speech before an embedded tag ends and, if the speech resumes after it, where.
fn incise(
    text: &str,
    from: usize,
    to: usize,
    asked: bool,
    pack: &LanguagePack,
) -> Option<(usize, Option<usize>)> {
    let body = &text[from..to];
    let mut start = None::<usize>;
    for (i, c) in body
        .char_indices()
        .chain(std::iter::once((body.len(), ' ')))
    {
        if c.is_alphabetic() {
            start.get_or_insert(i);
            continue;
        }
        let Some(s) = start.take() else { continue };
        let word = &body[s..i];
        if !(lists(pack.speech_verbs, word)) {
            continue;
        }
        let mut head = &body[..s];
        if let Some(elided) = head.strip_suffix(['\'', '\u{2019}']) {
            head = elided.strip_suffix('s').unwrap_or(elided);
        }
        let named = pack
            .is_english()
            .then(|| match head.rfind([',', '?', '!', '.']) {
                None => asked.then_some(0).filter(|_| !states(&body[i..])),
                at => at.map(|at| at + 1),
            })
            .flatten()
            .filter(|&at| {
                let subject = head[at..].trim();
                let first = subject.split(' ').next().unwrap_or("");
                (1..=4).contains(&subject.split_whitespace().count())
                    && (first.starts_with(char::is_uppercase)
                        || lists(pack.subject_pronouns, first)
                        || lists(pack.determiners, first))
            });
        let prefix = head[..named.unwrap_or(head.len())].trim_end();
        if named != Some(0) && (!prefix.ends_with([',', '?', '!', '.']) || prefix.len() < 2) {
            continue;
        }
        if named.is_none() && prefix.ends_with('.') {
            continue;
        }
        let tail = &body[i..];
        // Without French inversion a tag names its subject or ends: “disse Elena”, “disse la madre”,
        // “respondeu-lhe Helena”, “disse.” Speech goes on in “— Lo so, disse che veniva.”
        let mut subject = tail.trim_start();
        if let Some(enclitic) = subject.strip_prefix('-') {
            subject = enclitic
                .trim_start_matches(char::is_alphabetic)
                .trim_start();
        }
        let first = subject
            .split(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or("");
        if named.is_none()
            && !pack.inverted_tags
            && !subject.starts_with(['.', ',', '!', '?', '\u{2014}', '\u{2013}'])
            && !first.starts_with(char::is_uppercase)
            && !lists(pack.subject_pronouns, first)
            && !lists(pack.determiners, first)
        {
            continue;
        }
        let tag = tail
            .find([',', '.', '!', '?', '\u{bb}'])
            .unwrap_or(tail.len());
        if tail[..tag].split_whitespace().count() > if named.is_some() { 8 } else { 5 } {
            return None;
        }
        let resumes = tail[tag..].starts_with(',');
        let after = resumes
            .then(|| {
                let rest = &tail[tag + 1..];
                let skipped = rest.len() - rest.trim_start().len();
                (rest.trim().len() > 1).then_some(from + i + tag + 1 + skipped)
            })
            .flatten();
        return Some((from + prefix.len(), after));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::QuoteMap;

    #[test]
    fn marks_speech_and_carries_state_across_a_split() {
        let text = "\"Marco left,\" Nora says.";
        let map = QuoteMap::scan(text, false);
        assert!(map.inside(2));
        assert!(!map.inside(text.find("Nora").unwrap()));
        assert!(!map.open_at_end);

        let open = QuoteMap::scan("\"I know.", false);
        assert!(open.open_at_end);
        let second = "You don't.\" she says.";
        let rest = QuoteMap::scan(second, open.open_at_end);
        assert!(rest.inside(0));
        assert!(!rest.inside(second.find("she").unwrap()));
    }

    #[test]
    fn pairs_quotes_by_opener_kind() {
        for (text, spoken, narration) in [
            (
                "\u{201E}Hallo\u{201C}, sagte er. He left.",
                "Hallo",
                "sagte",
            ),
            (
                "\u{00BB}Hallo\u{00AB}, sagte er. He left.",
                "Hallo",
                "sagte",
            ),
            (
                "\u{00AB}Hallo\u{00BB}, sagte er. He left.",
                "Hallo",
                "sagte",
            ),
            ("\u{201C}Hello,\u{201D} he said. He left.", "Hello", "said"),
        ] {
            let map = QuoteMap::scan(text, false);
            assert!(!map.open_at_end, "{text}");
            assert!(map.inside(text.find(spoken).unwrap()), "{text}");
            assert!(!map.inside(text.find(narration).unwrap()), "{text}");
            assert!(!map.inside(text.find("left").unwrap()), "{text}");
        }
    }

    #[test]
    fn a_carried_quote_closes_with_the_mark_of_its_opener() {
        for (first, second) in [
            ("\u{00BB}Er kam.", "Sie ging.\u{00AB} Dann lief Nora."),
            ("\u{201E}Er kam.", "Sie ging.\u{201C} Dann lief Nora."),
            ("\u{00AB}Er kam.", "Sie ging.\u{00BB} Dann lief Nora."),
            ("\u{201C}He came.", "She left.\u{201D} Then Nora ran."),
            ("\"He came.", "She left.\" Then Nora ran."),
        ] {
            let opened = QuoteMap::scan(first, false);
            assert!(opened.open_at_end, "{first}");
            let map = QuoteMap::scan_carrying(second, opened.opener_at_end);
            assert!(map.inside(0), "{second}");
            assert!(!map.open_at_end, "{second}");
            assert!(!map.inside(second.find("Nora").unwrap()), "{second}");
        }
    }

    #[test]
    fn a_span_across_a_mark_is_not_contained() {
        let text = "\"Papa's stuck at work,\" Nora says.";
        let map = QuoteMap::scan(text, false);
        assert!(!map.contains_span(text, 1, text.find("Nora").unwrap() + 4));
        assert!(map.contains_span(text, 1, 5));
    }
}

#[cfg(test)]
mod lookup_tests {
    use super::QuoteMap;

    fn naive(map: &QuoteMap, pos: usize) -> Option<(usize, usize)> {
        map.ranges()
            .iter()
            .copied()
            .find(|&(a, b)| a <= pos && pos < b)
    }

    #[test]
    fn lookups_match_a_linear_scan_at_every_position() {
        let texts = [
            "",
            "\"",
            "\"a\"",
            "\"a\"\"b\"",
            "x \"a\" y \"b\" z \"c",
            "\u{201C}ab\u{201D} \u{2018}cd\u{2019} \u{00AB}e\u{00BB}\u{300C}\u{300D}",
            "He said \"one\" and \u{2018}two, then \"three\"\u{2019} done \"four.",
            "a \"b \"c\" d \"e\"",
        ];
        for text in texts {
            for open in [false, true] {
                let map = QuoteMap::scan(text, open);
                for pos in 0..=text.len() + 2 {
                    assert_eq!(
                        map.range_at(pos),
                        naive(&map, pos),
                        "{text:?} open={open} at {pos}"
                    );
                    assert_eq!(map.inside(pos), naive(&map, pos).is_some());
                }
            }
        }
    }
}

#[cfg(test)]
mod single_quote_tests {
    use super::QuoteMap;

    #[test]
    fn curly_single_quotes_mark_speech_but_apostrophes_do_not() {
        let text = "I said it\u{2019}s fine, \u{2018}Don\u{2019}t go,\u{2019} cried Ana.";
        let map = QuoteMap::scan(text, false);
        let open = text.find('\u{2018}').unwrap();
        assert!(map.inside(open + 3));
        assert!(!map.inside(text.find("cried").unwrap()));
        assert!(!map.inside(text.find("it").unwrap()));
        assert!(!map.open_at_end);
    }

    #[test]
    fn straight_single_quotes_mark_speech_in_a_text_that_uses_them() {
        let quoted = |text: &str| -> Vec<String> {
            super::straight_single_speech(text)
                .iter()
                .map(|&[a, b]| text[a..b].to_string())
                .collect()
        };
        let text = "'Wi' all the 'ooman's heart, zon,' he said; 'tis so.\n\nThe boys' hats lay\nby. 'It's James' bag,' said Ann, 'I think.'\n\n'We walked on.\n\n'Then we slept.'\n\nShe read the 'fragile' label, and cried--'Oh, Tom!' Don't.";
        assert_eq!(
            quoted(text),
            [
                "'Wi' all the 'ooman's heart, zon,'",
                "'It's James' bag,'",
                "'I think.'",
                "'We walked on.",
                "'Then we slept.'",
                "'fragile'",
                "'Oh, Tom!'",
            ]
        );
        assert!(
            quoted("\"I heard 'No.' and 'Go.' and 'Oh.'\" \"Yes.\" \"So?\" \"No.\"").is_empty()
        );
        assert!(quoted("It's the boys' hats, 'tis said.").is_empty());
    }

    #[test]
    fn a_single_quoted_title_is_not_speech() {
        let text = "Ana called \u{2018}Indian Summer\u{2019} her best book. \u{2018}Why?\u{2019} she said.";
        let map = QuoteMap::scan(text, false);
        assert!(!map.inside(text.find("Indian").unwrap()));
        assert!(map.inside(text.find("Why").unwrap()));
    }

    #[test]
    fn a_quote_carried_in_from_a_double_mark_is_not_closed_by_a_possessive() {
        let text = "the Coles\u{2019} dinner was long.\u{201D} she said.";
        let map = QuoteMap::scan_carrying(text, Some('\u{201C}'));
        assert!(map.inside(text.find("dinner").unwrap()));
        assert!(!map.inside(text.find("she").unwrap()));
    }

    #[test]
    fn a_nested_single_quote_does_not_end_the_double_quote() {
        let text = "\u{201C}He said \u{2018}go\u{2019} and left,\u{201D} said Ana.";
        let map = QuoteMap::scan(text, false);
        assert!(map.inside(text.find("left").unwrap()));
        assert!(!map.inside(text.find("Ana").unwrap()));
    }

    #[test]
    fn guillemets_corner_brackets_and_low_singles_close_only_their_own_quote() {
        for (text, inside, outside) in [
            (
                "« Il a dit \u{201C}non\u{201D} puis il est parti », dit Ana.",
                "parti",
                "Ana",
            ),
            ("\u{2039}Oui\u{203A}, dit Ana.", "Oui", "Ana"),
            ("« Il dit ‹ non › et part », dit Ana.", "part", "Ana"),
            ("彼は『いいえ』と言った。", "いいえ", "言った"),
            ("Sie sagte \u{201A}nein\u{2018} und ging.", "nein", "ging"),
            ("Er sagte \u{201A}nein\u{2019} und ging.", "nein", "ging"),
        ] {
            let map = QuoteMap::scan(text, false);
            assert!(map.inside(text.find(inside).unwrap()), "{text}");
            assert!(!map.inside(text.find(outside).unwrap()), "{text}");
        }
        let comma = "eins\u{201A} zwei";
        assert!(!QuoteMap::scan(comma, false).inside(comma.find("zwei").unwrap()));
    }

    #[test]
    fn french_turns_and_incises_split_around_their_tags() {
        use crate::heuristic::pack::FRENCH;
        for (text, spoken, tag) in [
            ("— Viens ici, dit Marc.", "Viens", "Marc"),
            ("« Oui, dit Marc, je viens. »", "viens", "Marc"),
            ("« Quoi ? s\u{2019}écria-t-il. »", "Quoi", "écria"),
        ] {
            let map = QuoteMap::scan_in(text, None, &FRENCH);
            assert!(map.inside(text.find(spoken).unwrap()), "{text}");
            assert!(!map.inside(text.find(tag).unwrap()), "{text}");
        }
    }
}
