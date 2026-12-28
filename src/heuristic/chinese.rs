//! Chinese prose, read without the English detector.
//!
//! IMPORTANT: none of the three assumptions `pack.rs` names hold here. Han
//! script has no capitals, so capitalization cannot find a name; words are not
//! separated by spaces, so no rule can ask for a word boundary; and a sentence
//! ends at `。．！？` with nothing after them to inspect. This reader therefore
//! shares no detector with the English pipeline, only its output type, and the
//! caller's scoring, rejections and ontology apply to both alike.
//!
//! A name is one of two things:
//!
//! - A key of `Options::aliases`, matched as a literal run of characters. The
//!   caller has asserted the run names someone, which is the only way a bare
//!   given name (黛玉) can be told from ordinary words without a segmenter.
//! - A surname directly followed by a title: 王夫人, 林姑娘, 邢氏, 賈母. The
//!   title is what makes the surname a name rather than the word it also is.
//!
//! In attributed speech, a complete role claim can also resolve 我, 你, 妳 or 您.
//!
//! Hard-wrapped text breaks lines mid-word, so line breaks inside a paragraph
//! are dropped before anything is matched. Traditional and simplified forms
//! are both listed wherever they differ.

use super::claims::Claim;
use super::pack::is_symmetric;
use super::relations::cooccurrence::base;
use super::relations::{normalize_relation, RelationCandidate, Stance};
use super::DocumentEvidence;
use crate::types::{
    CharacterMention, CharacterProfile, Dialogue, DialogueLine, MentionKind, Options,
    RelationshipState,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_GAP: usize = 12;

const SPEECH: f32 = 0.70;

const SURNAMES: &[&str] = &[
    "歐陽", "欧阳", "司馬", "司马", "諸葛", "诸葛", "上官", "東方", "东方", "王", "李", "張", "张",
    "劉", "刘", "陳", "陈", "楊", "杨", "趙", "赵", "黃", "黄", "周", "吳", "吴", "徐", "孫", "孙",
    "胡", "朱", "高", "林", "何", "郭", "馬", "马", "羅", "罗", "梁", "宋", "鄭", "郑", "謝", "谢",
    "韓", "韩", "唐", "馮", "冯", "董", "蕭", "萧", "程", "曹", "袁", "鄧", "邓", "許", "许", "傅",
    "沈", "曾", "彭", "呂", "吕", "蘇", "苏", "盧", "卢", "蔣", "蒋", "蔡", "賈", "贾", "丁", "魏",
    "薛", "葉", "叶", "閻", "阎", "余", "潘", "杜", "戴", "夏", "鍾", "钟", "汪", "田", "任", "姜",
    "范", "方", "石", "姚", "譚", "谭", "廖", "鄒", "邹", "熊", "金", "陸", "陆", "郝", "孔", "白",
    "崔", "康", "毛", "邱", "秦", "江", "史", "顧", "顾", "侯", "邵", "孟", "龍", "龙", "萬", "万",
    "段", "雷", "錢", "钱", "湯", "汤", "尹", "黎", "易", "常", "武", "喬", "乔", "賀", "贺", "賴",
    "赖", "龔", "龚", "文", "邢", "尤", "甄", "鳳", "凤", "柳", "祝", "嚴", "严", "魯", "鲁",
];

const TITLES: &[&str] = &[
    "老太太",
    "老太爺",
    "老太爷",
    "夫人",
    "太太",
    "老爺",
    "老爷",
    "先生",
    "小姐",
    "姑娘",
    "奶奶",
    "大人",
    "公子",
    "少爺",
    "少爷",
    "員外",
    "员外",
    "大爺",
    "大爷",
    "二爺",
    "二爷",
    "太君",
    "氏",
    "母",
];

const KIN: &[(&str, &str)] = &[
    ("外祖母", "grandmother_of"),
    ("外祖父", "grandfather_of"),
    ("外甥女", "niece_of"),
    ("妻子", "wife_of"),
    ("老婆", "wife_of"),
    ("夫人", "wife_of"),
    ("太太", "wife_of"),
    ("妻", "wife_of"),
    ("丈夫", "husband_of"),
    ("夫君", "husband_of"),
    ("母親", "mother_of"),
    ("母亲", "mother_of"),
    ("娘親", "mother_of"),
    ("娘亲", "mother_of"),
    ("母", "mother_of"),
    ("父親", "father_of"),
    ("父亲", "father_of"),
    ("爹爹", "father_of"),
    ("父", "father_of"),
    ("女兒", "daughter_of"),
    ("女儿", "daughter_of"),
    ("女", "daughter_of"),
    ("兒子", "son_of"),
    ("儿子", "son_of"),
    ("子", "son_of"),
    ("姐姐", "sister_of"),
    ("姊姊", "sister_of"),
    ("妹妹", "sister_of"),
    ("姐", "sister_of"),
    ("妹", "sister_of"),
    ("哥哥", "brother_of"),
    ("弟弟", "brother_of"),
    ("兄長", "brother_of"),
    ("兄长", "brother_of"),
    ("兄", "brother_of"),
    ("弟", "brother_of"),
    ("祖母", "grandmother_of"),
    ("奶奶", "grandmother_of"),
    ("祖父", "grandfather_of"),
    ("爺爺", "grandfather_of"),
    ("爷爷", "grandfather_of"),
    ("孫女", "granddaughter_of"),
    ("孙女", "granddaughter_of"),
    ("孫子", "grandson_of"),
    ("孙子", "grandson_of"),
    ("舅舅", "uncle_of"),
    ("叔叔", "uncle_of"),
    ("伯父", "uncle_of"),
    ("叔父", "uncle_of"),
    ("舅父", "uncle_of"),
    ("姑媽", "aunt_of"),
    ("姑妈", "aunt_of"),
    ("姨媽", "aunt_of"),
    ("姨妈", "aunt_of"),
    ("姑母", "aunt_of"),
    ("舅母", "aunt_of"),
    ("嬸娘", "aunt_of"),
    ("婶娘", "aunt_of"),
    ("姪女", "niece_of"),
    ("侄女", "niece_of"),
    ("姪兒", "nephew_of"),
    ("侄儿", "nephew_of"),
    ("侄子", "nephew_of"),
    ("姪子", "nephew_of"),
    ("外甥", "nephew_of"),
    ("表哥", "cousin_of"),
    ("表弟", "cousin_of"),
    ("表兄", "cousin_of"),
    ("表姐", "cousin_of"),
    ("表妹", "cousin_of"),
    ("堂兄", "cousin_of"),
    ("堂弟", "cousin_of"),
    ("堂姐", "cousin_of"),
    ("堂妹", "cousin_of"),
    ("丫鬟", "servant_of"),
    ("丫頭", "servant_of"),
    ("丫头", "servant_of"),
    ("侍女", "servant_of"),
    ("小廝", "servant_of"),
    ("小厮", "servant_of"),
    ("僕人", "servant_of"),
    ("仆人", "servant_of"),
    ("朋友", "friend_of"),
    ("好友", "friend_of"),
    ("師父", "teacher_of"),
    ("师父", "teacher_of"),
    ("老師", "teacher_of"),
    ("老师", "teacher_of"),
    ("徒弟", "student_of"),
    ("學生", "student_of"),
    ("学生", "student_of"),
];

const GENITIVES: &[&str] = &["的", "之"];

/// Two-character words ending in a surname character; a title after them
/// does not make the final character a name.
const SURNAME_COMPOUNDS: &[&str] = &[
    "地方", "對方", "对方", "雙方", "双方", "前方", "後方", "后方", "各方", "四方", "多方", "東方",
    "东方", "西方", "南方", "北方", "遠方", "远方", "官方", "我方", "敵方", "敌方", "男方", "女方",
];

/// Sentence particles that may follow a complete copular kin term.
const KIN_TAILS: &[&str] = &[
    "了", "啊", "呀", "呢", "吧", "罢", "罷", "哦", "噢", "嘛", "哇",
];

const APPOSITIVE_FILLERS: &[&str] = &["", "名叫", "叫做", "名", "叫"];

const COPULAS: &[&str] = &["乃是", "便是", "就是", "即是", "是", "乃", "即", "係", "系"];
const DENIED_COPULAS: &[&str] = &["並不是", "并不是", "不是", "並非", "并非", "非"];

const MARRY: &[&str] = &[
    "娶了",
    "娶",
    "嫁給了",
    "嫁给了",
    "嫁給",
    "嫁给",
    "嫁與",
    "嫁与",
    "嫁了",
    "嫁",
];

const ADVERBS: &[&str] = &[
    "已經", "已经", "早已", "已", "便", "就", "又", "遂", "也", "忙",
];

const NEGATORS: &[&str] = &["沒有", "没有", "不曾", "未曾", "未", "沒", "没"];

const TOWARD: &[&str] = &["對着", "对着", "對著", "對", "对", "向", "和", "跟"];

const SPEECH_VERBS: &[&str] = &[
    "笑道", "說道", "说道", "嘆道", "叹道", "喝道", "罵道", "骂道", "問道", "问道", "回道", "笑說",
    "笑说", "告訴", "告诉", "說", "说", "道", "問", "问", "講", "讲", "叫", "喊",
];

const ADDRESSING_VERBS: &[&str] = &["告訴", "告诉", "問", "问"];

const CONDITIONALS: &[&str] = &["如果", "假如", "倘若", "倘或", "若是", "如若"];

const OPENERS: &[char] = &['“', '「', '『', '‘'];
const CLOSERS: &[char] = &['”', '」', '』', '’'];
const TERMINATORS: &[char] = &['。', '．', '！', '？', '!', '?', '…'];

// Keep original UTF-8 byte ranges when dropping indentation and line breaks.
#[derive(Default)]
struct Paragraph {
    chars: Vec<char>,
    spans: Vec<(usize, usize)>,
}

impl Paragraph {
    fn span(&self, start: usize, end: usize) -> [usize; 2] {
        [self.spans[start].0, self.spans[end - 1].1]
    }
}

#[derive(Clone)]
struct Mention {
    start: usize,
    end: usize,
    name: String,
    quoted: bool,
    pronoun: bool,
}

pub(super) fn read(
    text: &str,
    opts: &Options,
    mut evidence: Option<&mut DocumentEvidence>,
) -> Vec<RelationCandidate> {
    let mut keys: Vec<(Vec<char>, &str)> = opts
        .aliases
        .iter()
        .filter(|(key, _)| !key.is_empty())
        .map(|(key, value)| (key.chars().collect(), value.as_str()))
        .collect();
    keys.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
    let titles = chars_of(TITLES);
    let surnames = chars_of(SURNAMES);

    let mut out = Vec::new();
    let mut cast: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut dialogue = Vec::new();
    for para in paragraphs(text) {
        let (quoted, ranges) = quotations(&para.chars);
        let mentions = mentions(&para.chars, &quoted, &keys, &surnames, &titles);
        if let Some(evidence) = evidence.as_deref_mut() {
            for m in &mentions {
                let [start, end] = para.span(m.start, m.end);
                cast.entry(m.name.clone())
                    .or_default()
                    .insert(text[start..end].to_string());
                evidence.mentions.push(CharacterMention {
                    id: m.name.clone(),
                    kind: MentionKind::Name,
                    span: [start, end],
                    confidence: None,
                });
            }
        }
        let mut remaining_quotes = ranges.as_slice();
        // Mentions are sorted and sentences come in order, so one cursor
        // walks both.
        let mut next = 0;
        for (from, to) in sentences(&para.chars) {
            while next < mentions.len() && mentions[next].start < from {
                next += 1;
            }
            let inside: Vec<&Mention> = mentions[next..]
                .iter()
                .take_while(|m| m.start < to)
                .filter(|m| m.end <= to)
                .collect();
            let quote_count = remaining_quotes.partition_point(|&[open, _]| open < to);
            let (quotes, rest) = remaining_quotes.split_at(quote_count);
            remaining_quotes = rest;
            if inside.is_empty() && quotes.is_empty() {
                continue;
            }
            let held_open = contains_any(&para.chars[from..to], CONDITIONALS);
            let question = para.chars[from..to]
                .iter()
                .rev()
                .find(|c| !CLOSERS.contains(c))
                .is_some_and(|c| *c == '？' || *c == '?');
            let sentence = Sentence {
                chars: &para.chars,
                end: to,
                held_open,
                question,
            };
            let near = Near::new(&inside);
            let mut addressed = Vec::new();
            for (i, a) in inside.iter().enumerate() {
                for b in &inside[i + 1..] {
                    if b.start < a.end || b.start - a.end > MAX_GAP {
                        break;
                    }
                    if a.name == b.name || a.quoted != b.quoted {
                        continue;
                    }
                    let between = &para.chars[a.end..b.start];
                    if between
                        .iter()
                        .any(|c| *c == '"' || OPENERS.contains(c) || CLOSERS.contains(c))
                    {
                        continue;
                    }
                    if let Some(found) = sentence.pair(b, between) {
                        if !quotes.is_empty() && !a.quoted && found.rule == "zh-addressed" {
                            addressed.push((*a, *b));
                        }
                        out.push(candidate(found, a, b, between.len(), &para, opts));
                    }
                }
            }
            if near.ordered {
                // Stable, so pairs ending together keep the order they were found in.
                addressed.sort_by_key(|&(_, b): &(&Mention, &Mention)| b.end);
            }
            out.extend(
                vocatives(&para.chars, &quoted, &near, from)
                    .into_iter()
                    .map(|(a, b)| {
                        let found = Found {
                            relation: "speaks_to",
                            rule: "zh-vocative",
                            base: SPEECH,
                            stance: Stance::Asserted,
                            swapped: false,
                        };
                        candidate(found, a, b, 0, &para, opts)
                    }),
            );
            for &range in quotes {
                let Some(quote) = attribution(&para, &quoted, &near, &addressed, from, range)
                else {
                    continue;
                };
                out.extend(quote.roles(&para, &mentions, opts, evidence.as_deref_mut()));
                if evidence.is_some() {
                    dialogue.push(quote.line(&para));
                }
            }
        }
    }
    if let Some(evidence) = evidence {
        evidence.dialogue = Dialogue::from_lines(dialogue);
        evidence.characters = cast
            .into_iter()
            .map(|(id, aliases)| CharacterProfile {
                id,
                aliases: aliases.into_iter().collect(),
                gender: None,
                family: Vec::new(),
            })
            .collect();
    }
    out
}

/// The mentions of one sentence. Mentions never overlap, so when they are listed in order the ones
/// near a position are found by search; any other list is scanned whole.
struct Near<'m, 'a> {
    all: &'a [&'m Mention],
    ordered: bool,
}

#[cfg(test)]
thread_local! {
    static SCAN_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl<'m, 'a> Near<'m, 'a> {
    fn new(all: &'a [&'m Mention]) -> Self {
        let ordered =
            all.iter().all(|m| m.start < m.end) && all.windows(2).all(|w| w[0].end <= w[1].start);
        #[cfg(test)]
        let ordered = ordered && !SCAN_ONLY.with(|f| f.get());
        Self { all, ordered }
    }

    /// A superset, in order, of the mentions ending within `width` characters before `at`.
    fn ending_near(&self, at: usize, width: usize) -> &'a [&'m Mention] {
        if !self.ordered {
            return self.all;
        }
        let from = self.all.partition_point(|m| m.end + width < at);
        let to = self.all.partition_point(|m| m.end <= at);
        &self.all[from..to.max(from)]
    }

    fn starting_at(&self, at: usize) -> impl Iterator<Item = &'m Mention> + 'a {
        let from = if self.ordered {
            self.all.partition_point(|m| m.start < at)
        } else {
            0
        };
        let ordered = self.ordered;
        self.all[from..]
            .iter()
            .copied()
            .take_while(move |m| !ordered || m.start == at)
            .filter(move |m| m.start == at)
    }
}

struct Sentence<'a> {
    chars: &'a [char],
    end: usize,
    held_open: bool,
    question: bool,
}

struct Found {
    relation: &'static str,
    rule: &'static str,
    base: f32,
    stance: Stance,
    swapped: bool,
}

impl Sentence<'_> {
    fn pair(&self, b: &Mention, between: &[char]) -> Option<Found> {
        let speech = self.speech(b, between);
        if speech.is_some() {
            return speech;
        }
        if self.held_open || self.question {
            return None;
        }
        self.appositive(between)
            .or_else(|| self.copula(b, between))
            .or_else(|| marriage(between))
    }

    fn appositive(&self, between: &[char]) -> Option<Found> {
        let rest = strip_any(between, GENITIVES)?;
        let (kin, relation) = longest_prefix(rest, KIN)?;
        let filler = &rest[kin..];
        APPOSITIVE_FILLERS
            .iter()
            .any(|f| equals(filler, f))
            .then_some(Found {
                relation,
                rule: "zh-possessive",
                base: base::POSSESSIVE_FACTUAL,
                stance: Stance::Asserted,
                swapped: true,
            })
    }

    fn copula(&self, b: &Mention, between: &[char]) -> Option<Found> {
        let (stance, rest) = copula(between)?;
        if !rest.is_empty() {
            return None;
        }
        let after = &self.chars[b.end..self.end];
        let after = strip_any(after, GENITIVES)?;
        let (kin, relation) = longest_prefix(after, KIN)?;
        // The kin term must end the clause (or be followed by punctuation or
        // a sentence particle); otherwise 女婿 would read as 女, and a second
        // possessive makes the kinship indirect.
        let tail = &after[kin..];
        let ends = tail.first().map_or(true, |c| !c.is_alphanumeric())
            || KIN_TAILS.iter().any(|t| {
                strip(tail, t).is_some_and(|r| r.first().map_or(true, |c| !c.is_alphanumeric()))
            });
        if !ends {
            return None;
        }
        Some(Found {
            relation,
            rule: "zh-copula",
            base: base::POSSESSIVE_FACTUAL,
            stance,
            swapped: false,
        })
    }

    fn speech(&self, b: &Mention, between: &[char]) -> Option<Found> {
        let rest = skip_adverbs(between);
        let addressed = if let Some(rest) = strip_any(rest, TOWARD) {
            rest.is_empty() && starts_with_any(&self.chars[b.end..self.end], SPEECH_VERBS)
        } else {
            ADDRESSING_VERBS.iter().any(|v| {
                strip_any(rest, &[v]).is_some_and(|tail| tail.is_empty() || equals(tail, "了"))
            })
        };
        addressed.then_some(Found {
            relation: "speaks_to",
            rule: "zh-addressed",
            base: SPEECH,
            stance: Stance::Asserted,
            swapped: false,
        })
    }
}

fn copula(chars: &[char]) -> Option<(Stance, &[char])> {
    if let Some(rest) = strip_any(chars, DENIED_COPULAS) {
        Some((Stance::Denied, rest))
    } else {
        Some((Stance::Asserted, strip_any(chars, COPULAS)?))
    }
}

/// `A娶了B`, `A嫁給B`: A and B married.
fn marriage(between: &[char]) -> Option<Found> {
    let rest = skip_adverbs(between);
    let (stance, rest) = match strip_any(rest, NEGATORS) {
        Some(rest) => (Stance::Denied, rest),
        None => (Stance::Asserted, rest),
    };
    MARRY.iter().any(|m| equals(rest, m)).then_some(Found {
        relation: "spouse_of",
        rule: "zh-marriage",
        base: base::VERB,
        stance,
        swapped: false,
    })
}

fn vocatives<'m>(
    chars: &[char],
    quoted: &[bool],
    near: &Near<'m, '_>,
    from: usize,
) -> Vec<(&'m Mention, &'m Mention)> {
    let mut out = Vec::new();
    for listener in near.all.iter().filter(|m| m.quoted) {
        let Some(open) = listener.start.checked_sub(1) else {
            continue;
        };
        if open < from || !OPENERS.contains(&chars[open]) || !vocative_tail(chars, listener.end) {
            continue;
        }
        let end = tag_end(chars, from, open);
        let Some(verb) = speech_verb_start(chars, from, end) else {
            continue;
        };
        if let Some(speaker) = tagged_speaker(quoted, near, verb) {
            if speaker.name != listener.name {
                out.push((speaker, *listener));
            }
        }
    }
    out
}

fn vocative_tail(chars: &[char], end: usize) -> bool {
    chars
        .get(end)
        .is_some_and(|c| matches!(c, '，' | ',' | '！' | '!' | '。' | '．'))
}

fn tag_end(chars: &[char], from: usize, open: usize) -> usize {
    let mut end = open;
    while end > from && matches!(chars[end - 1], '：' | ':' | '，' | ',') {
        end -= 1;
    }
    end
}

fn speech_verb_start(chars: &[char], from: usize, end: usize) -> Option<usize> {
    SPEECH_VERBS.iter().find_map(|verb| {
        let start = end.checked_sub(verb.chars().count())?;
        (start >= from && equals(&chars[start..end], verb)).then_some(start)
    })
}

fn tagged_speaker<'m>(
    quoted: &[bool],
    near: &Near<'m, '_>,
    verb_start: usize,
) -> Option<&'m Mention> {
    near.ending_near(verb_start, 4)
        .iter()
        .copied()
        .filter(|m| !m.quoted && m.end <= verb_start && verb_start - m.end <= 4)
        .filter(|m| !quoted[m.end..verb_start].iter().any(|q| *q))
        .max_by_key(|m| m.end)
}

struct Quotation<'m> {
    range: [usize; 2],
    speaker: Option<&'m Mention>,
    listener: Option<&'m Mention>,
    role_speaker: Option<&'m Mention>,
    role_listener: Option<&'m Mention>,
    /// Character range of the speech tag that names the speaker.
    tag: Option<[usize; 2]>,
}

fn attribution<'m>(
    para: &Paragraph,
    quoted: &[bool],
    near: &Near<'m, '_>,
    addressed: &[(&'m Mention, &'m Mention)],
    from: usize,
    [open, close]: [usize; 2],
) -> Option<Quotation<'m>> {
    let chars = &para.chars;
    if !chars[open..close]
        .iter()
        .any(|c| !c.is_whitespace() && *c != '"' && !OPENERS.contains(c) && !CLOSERS.contains(c))
    {
        return None;
    }
    let end = tag_end(chars, from, open);
    // A pair counts when its listener ends at the tag or a speech verb before it ends it.
    let reach = SPEECH_VERBS
        .iter()
        .map(|v| v.chars().count())
        .max()
        .unwrap_or(0);
    let candidates = if near.ordered {
        let from = addressed.partition_point(|&(_, b)| b.end + reach < end);
        let to = addressed.partition_point(|&(_, b)| b.end <= end);
        &addressed[from..to.max(from)]
    } else {
        addressed
    };
    let directed = candidates
        .iter()
        .copied()
        .filter(|&(_, b)| {
            b.end <= end
                && (b.end == end || SPEECH_VERBS.iter().any(|v| equals(&chars[b.end..end], v)))
        })
        .max_by_key(|&(_, b)| b.end);
    let verb = speech_verb_start(chars, from, end);
    if directed.is_none() && verb.is_none() && !chars[from..open].iter().all(|c| c.is_whitespace())
    {
        return None;
    }
    let speaker = directed.map(|(a, _)| a).or_else(|| {
        verb.filter(|&at| !quoted[at])
            .and_then(|at| tagged_speaker(quoted, near, at))
    });
    let listener = near
        .starting_at(open + 1)
        .find(|m| m.quoted && m.end < close && vocative_tail(chars, m.end))
        .or_else(|| directed.map(|(_, b)| b))
        .filter(|m| speaker.map_or(true, |a| a.name != m.name));
    let role_speaker = speaker.filter(|m| {
        let starts_clause = chars[from..m.start]
            .iter()
            .rev()
            .find(|c| !c.is_whitespace())
            .map_or(true, |c| {
                matches!(c, '，' | ',' | '；' | ';' | '﹔' | '"') || CLOSERS.contains(c)
            });
        starts_clause
            && match directed {
                // 和 and 跟 may coordinate two speakers.
                Some((a, b)) => !matches!(skip_adverbs(&chars[a.end..b.start]), ['和' | '跟']),
                None => matches!(
                    skip_adverbs(&chars[m.end..verb.unwrap_or(end)]),
                    [] | [_, '然'] | [_, '然', '而']
                ),
            }
    });
    let role_listener = listener
        .filter(|m| role_speaker.is_some() && directed.map_or(true, |(_, b)| m.name == b.name));
    Some(Quotation {
        range: [open, close],
        speaker,
        listener,
        role_speaker,
        role_listener,
        tag: speaker.map(|m| [m.start, end]),
    })
}

impl Quotation<'_> {
    fn line(&self, para: &Paragraph) -> DialogueLine {
        let [open, close] = self.range;
        let span = para.span(open, close);
        DialogueLine {
            speaker: self.speaker.map(|m| m.name.clone()),
            listener: self.listener.map(|m| m.name.clone()),
            span,
            spoken_spans: vec![span],
            tag_span: self.tag.map(|[a, b]| para.span(a, b)),
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        }
    }

    fn roles(
        &self,
        para: &Paragraph,
        mentions: &[Mention],
        opts: &Options,
        mut evidence: Option<&mut DocumentEvidence>,
    ) -> Vec<RelationCandidate> {
        let [open, close] = self.range;
        let chars = &para.chars;
        if self.role_speaker.is_none()
            || close - open < 3
            || !(OPENERS.contains(&chars[open]) || chars[open] == '"')
            || !(CLOSERS.contains(&chars[close - 1]) || chars[close - 1] == '"')
        {
            return Vec::new();
        }
        let body = &chars[open + 1..close - 1];
        if body
            .iter()
            .any(|c| *c == '"' || OPENERS.contains(c) || CLOSERS.contains(c))
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (from, to) in sentences(body) {
            let sentence = &body[from..to];
            if sentence.iter().any(|c| matches!(c, '？' | '?')) {
                continue;
            }
            let mut start = open + 1 + from;
            if let Some(vocative) = self
                .listener
                .filter(|m| m.start == start && matches!(chars.get(m.end), Some('，' | ',')))
            {
                start = vocative.end + 1;
            }
            let mut end = open + 1 + to;
            while start < end && chars[start].is_whitespace() {
                start += 1;
            }
            while start < end
                && (chars[end - 1].is_whitespace() || TERMINATORS.contains(&chars[end - 1]))
            {
                end -= 1;
            }
            let Some((found, a, b)) = self.role(chars, mentions, start, end) else {
                continue;
            };
            if contains_any(sentence, CONDITIONALS) {
                continue;
            }
            let mut relation = candidate(found, &a, &b, b.start - a.end, para, opts);
            relation.span = para.span(start, end);
            out.push(relation);
            if let Some(evidence) = evidence.as_deref_mut() {
                evidence
                    .mentions
                    .extend(
                        [a, b]
                            .into_iter()
                            .filter(|m| m.pronoun)
                            .map(|m| CharacterMention {
                                id: m.name,
                                kind: MentionKind::Pronoun,
                                span: para.span(m.start, m.end),
                                confidence: None,
                            }),
                    );
            }
        }
        out
    }

    // A whole clause either states who holds a role or names its holder.
    fn role(
        &self,
        chars: &[char],
        mentions: &[Mention],
        start: usize,
        end: usize,
    ) -> Option<(Found, Mention, Mention)> {
        let endpoint = |start| {
            if start >= end {
                return None;
            }
            if let Ok(i) = mentions.binary_search_by_key(&start, |m| m.start) {
                let m = &mentions[i];
                return (m.end <= end && m.quoted).then(|| m.clone());
            }
            let bound = match chars[start] {
                '我' => self.role_speaker,
                '你' | '妳' | '您' => self.role_listener,
                _ => None,
            }?;
            Some(Mention {
                start,
                end: start + 1,
                name: bound.name.clone(),
                quoted: true,
                pronoun: true,
            })
        };
        let a = endpoint(start)?;
        let after = &chars[a.end..end];
        let (b, relation, stance, swapped) = if let Some((stance, rest)) = copula(after) {
            let b = endpoint(end - rest.len())?;
            let (relation, rest) = possessed_role(&chars[b.end..end], b.pronoun)?;
            if !rest.is_empty() {
                return None;
            }
            (b, relation, stance, false)
        } else {
            let (relation, rest) = possessed_role(after, a.pronoun)?;
            let (stance, rest) = copula(rest)?;
            let b = endpoint(end - rest.len())?;
            if b.end != end {
                return None;
            }
            (b, relation, stance, true)
        };
        if !(a.pronoun || b.pronoun) || a.name == b.name {
            return None;
        }
        let found = Found {
            relation,
            rule: "zh-quote-role",
            base: SPEECH,
            stance,
            swapped,
        };
        Some((found, a, b))
    }
}

fn possessed_role(chars: &[char], pronoun: bool) -> Option<(&'static str, &[char])> {
    let rest = strip_any(chars, GENITIVES).or(pronoun.then_some(chars))?;
    let (len, relation) = longest_prefix(rest, KIN)?;
    Some((relation, &rest[len..]))
}

fn candidate(
    found: Found,
    a: &Mention,
    b: &Mention,
    gap: usize,
    para: &Paragraph,
    opts: &Options,
) -> RelationCandidate {
    let (subject, object) = if found.swapped { (b, a) } else { (a, b) };
    let first = a.start.min(b.start);
    let last = a.end.max(b.end);
    RelationCandidate {
        subject: subject.name.clone(),
        relation: normalize_relation(found.relation, &opts.ontology),
        object: object.name.clone(),
        rule: found.rule.to_string(),
        span: para.span(first, last),
        base: found.base,
        gap,
        stance: found.stance,
        single_filler: matches!(found.relation, "mother_of" | "father_of"),
        state: RelationshipState::from_relation(found.relation),
        ends_state: false,
        role: None,
        symmetric: is_symmetric(found.relation),
        claim: Claim::default(),
        source: None,
    }
}

fn paragraphs(text: &str) -> Vec<Paragraph> {
    let indents = text
        .lines()
        .any(|l| l.starts_with('\u{3000}') || l.starts_with("  "));
    let blanks = text.contains("\n\n") || text.contains("\r\n\r\n");
    let mut out = Vec::new();
    let mut current = Paragraph::default();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let body = line.trim_end_matches(['\n', '\r']);
        let indented = body.starts_with(|c: char| c.is_whitespace());
        let blank = body.trim().is_empty();
        let breaks = blank || (indents && indented) || (!indents && !blanks);
        if breaks && !current.chars.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        let lead = body.len() - body.trim_start().len();
        for (i, c) in body[lead..].char_indices() {
            let at = start + lead + i;
            current.chars.push(c);
            current.spans.push((at, at + c.len_utf8()));
        }
    }
    if !current.chars.is_empty() {
        out.push(current);
    }
    out
}

fn quotations(chars: &[char]) -> (Vec<bool>, Vec<[usize; 2]>) {
    let mut quoted = vec![false; chars.len()];
    let mut ranges = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut seen_mark = false;
    for (i, c) in chars.iter().enumerate() {
        let straight = *c == '"';
        let opener = OPENERS.contains(c);
        let closer = CLOSERS.contains(c);
        if !(straight || opener || closer) {
            quoted[i] = depth > 0;
            continue;
        }
        let first = !seen_mark;
        seen_mark = true;
        quoted[i] = true;
        if opener {
            if depth == 0 {
                start = i;
            }
            depth += 1;
        } else if depth > 0 {
            depth -= 1;
            if depth == 0 {
                ranges.push([start, i + 1]);
            }
        } else if first && (closer || after_terminator(&chars[..i])) {
            quoted[..i].iter_mut().for_each(|q| *q = true);
            ranges.push([0, i + 1]);
        } else if straight {
            depth += 1;
            start = i;
        } else {
            quoted[i] = false;
        }
    }
    if depth > 0 {
        ranges.push([start, chars.len()]);
    }
    (quoted, ranges)
}

fn after_terminator(before: &[char]) -> bool {
    before
        .iter()
        .rev()
        .find(|c| !c.is_whitespace())
        .is_some_and(|c| TERMINATORS.contains(c))
}

fn sentences(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut i = 0;
    while i < chars.len() {
        if TERMINATORS.contains(&chars[i]) {
            let mut end = i + 1;
            while end < chars.len()
                && (TERMINATORS.contains(&chars[end])
                    || CLOSERS.contains(&chars[end])
                    || chars[end] == '"')
            {
                end += 1;
            }
            out.push((from, end));
            from = end;
            i = end;
        } else {
            i += 1;
        }
    }
    if from < chars.len() {
        out.push((from, chars.len()));
    }
    out
}

fn mentions(
    chars: &[char],
    quoted: &[bool],
    keys: &[(Vec<char>, &str)],
    surnames: &[Vec<char>],
    titles: &[Vec<char>],
) -> Vec<Mention> {
    let mut taken = vec![false; chars.len()];
    let mut out = Vec::new();
    let mut claim = |start: usize, end: usize, name: String, out: &mut Vec<Mention>| {
        if taken[start..end].iter().any(|t| *t) {
            return;
        }
        taken[start..end].iter_mut().for_each(|t| *t = true);
        out.push(Mention {
            start,
            end,
            name,
            quoted: quoted[start],
            pronoun: false,
        });
    };
    for (key, name) in keys {
        let mut i = 0;
        while i + key.len() <= chars.len() {
            if chars[i..i + key.len()] == key[..] {
                claim(i, i + key.len(), (*name).to_string(), &mut out);
                i += key.len();
            } else {
                i += 1;
            }
        }
    }
    let firsts: BTreeSet<char> = surnames.iter().filter_map(|s| s.first().copied()).collect();
    for start in 0..chars.len() {
        if !firsts.contains(&chars[start]) {
            continue;
        }
        let Some(surname) = surnames.iter().find(|s| chars[start..].starts_with(s)) else {
            continue;
        };
        let after = start + surname.len();
        let inside_word = start > 0
            && SURNAME_COMPOUNDS
                .iter()
                .any(|w| equals(&chars[start - 1..start + 1], w));
        if inside_word {
            continue;
        }
        if let Some(title) = titles.iter().find(|t| chars[after..].starts_with(t)) {
            let end = after + title.len();
            claim(start, end, chars[start..end].iter().collect(), &mut out);
        }
    }
    out.sort_by_key(|m| m.start);
    out
}

fn chars_of(words: &[&str]) -> Vec<Vec<char>> {
    let mut out: Vec<Vec<char>> = words.iter().map(|w| w.chars().collect()).collect();
    out.sort_by_key(|w| std::cmp::Reverse(w.len()));
    out
}

fn equals(chars: &[char], word: &str) -> bool {
    chars.iter().copied().eq(word.chars())
}

fn starts_with_any(chars: &[char], words: &[&str]) -> bool {
    words.iter().any(|w| strip(chars, w).is_some())
}

fn contains_any(chars: &[char], words: &[&str]) -> bool {
    (0..chars.len()).any(|i| starts_with_any(&chars[i..], words))
}

fn strip<'c>(chars: &'c [char], word: &str) -> Option<&'c [char]> {
    let n = word.chars().count();
    (chars.len() >= n && equals(&chars[..n], word)).then(|| &chars[n..])
}

fn strip_any<'c>(chars: &'c [char], words: &[&str]) -> Option<&'c [char]> {
    words
        .iter()
        .filter_map(|w| strip(chars, w))
        .min_by_key(|rest| rest.len())
}

fn skip_adverbs(mut chars: &[char]) -> &[char] {
    while let Some(rest) = strip_any(chars, ADVERBS) {
        chars = rest;
    }
    chars
}

fn longest_prefix(chars: &[char], table: &[(&str, &'static str)]) -> Option<(usize, &'static str)> {
    table
        .iter()
        .filter(|(word, _)| strip(chars, word).is_some())
        .map(|(word, relation)| (word.chars().count(), *relation))
        .max_by_key(|(len, _)| *len)
}

#[cfg(test)]
mod tests {
    use super::{paragraphs, sentences};

    #[test]
    fn a_hard_wrapped_paragraph_joins_its_lines_and_keeps_byte_spans() {
        let text = "\u{3000}\u{3000}賈赦之妻邢\n氏忙亦起身．\n\u{3000}\u{3000}次段。";
        let paras = paragraphs(text);
        assert_eq!(paras.len(), 2);
        let first: String = paras[0].chars.iter().collect();
        assert_eq!(first, "賈赦之妻邢氏忙亦起身．");
        for (c, (s, e)) in paras[0].chars.iter().zip(&paras[0].spans) {
            assert_eq!(&text[*s..*e], c.to_string());
        }
    }

    #[test]
    fn a_sentence_keeps_the_closing_mark_after_its_terminator() {
        let chars: Vec<char> = "他道：“去罷。”她笑了．".chars().collect();
        let ends: Vec<usize> = sentences(&chars).into_iter().map(|(_, e)| e).collect();
        assert_eq!(ends, vec![8, 12]);
    }
}

#[cfg(test)]
mod lookup_tests {
    use super::SCAN_ONLY;
    use crate::{analyze_document, extract_candidate_triples, Language, Options};

    fn options() -> Options {
        Options {
            language: Language::Chinese,
            aliases: [("黛玉", "daiyu"), ("寶玉", "baoyu"), ("鳳姐", "fengjie")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Default::default()
        }
    }

    fn render(text: &str, scan_only: bool) -> String {
        SCAN_ONLY.with(|flag| flag.set(scan_only));
        let options = options();
        let document = analyze_document(text, &options);
        let triples = extract_candidate_triples(text, &options);
        SCAN_ONLY.with(|flag| flag.set(false));
        format!("{document:?}\\n{triples:?}")
    }

    /// Random passages of names, speech tags, vocatives and quotes, compared between the
    /// positional lookups and the whole-sentence scans they replace.
    #[test]
    fn positional_lookups_match_whole_sentence_scans() {
        const TOKENS: &[&str] = &[
            "王夫人",
            "李先生",
            "林姑娘",
            "黛玉",
            "寶玉",
            "鳳姐",
            "說道",
            "笑道",
            "问",
            "告訴",
            "道",
            "叫",
            "：",
            "，",
            "，",
            "。",
            "！",
            "？",
            "“",
            "”",
            "「",
            "」",
            "對着",
            "和",
            "跟",
            "的",
            "妹妹",
            "是",
            "我",
            "你",
            "然而",
            "已經",
            "了",
            "他",
            "如果",
            " ",
            "\\n",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut speech_seen = 0;
        for text in [
            "王夫人對着李先生說道：「你好。」",
            "王夫人向李先生道：「我是你的姐姐。」",
            "王夫人和林姑娘笑道：“好。” 李先生對着王夫人問：「何事？」",
            "王夫人對着李先生說道：「林姑娘，」李先生對着王夫人道：「鳳姐，來。」",
            "王夫人對着李先生笑說：「你好」，林姑娘對着黛玉叫：「寶玉，」。",
            "「李先生，」王夫人說道，「王夫人，」李先生道。",
        ] {
            let fast = render(text, false);
            assert_eq!(fast, render(text, true), "{text:?}");
            speech_seen += fast.matches("speaks_to").count();
        }
        for case in 0..400 {
            let length = 6 + (next() % 70) as usize;
            let text: String = (0..length)
                .map(|_| TOKENS[(next() % TOKENS.len() as u64) as usize])
                .collect();
            let fast = render(&text, false);
            let scan = render(&text, true);
            assert_eq!(fast, scan, "case {case}: {text:?}");
            speech_seen += fast.matches("speaks_to").count();
        }
        assert!(speech_seen > 50, "the passages exercised too little speech");
    }

    /// Wall-clock only; run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn vocatives_in_one_comma_only_sentence() {
        for units in [20_000usize, 40_000, 80_000] {
            let text = "王夫人說道：「李先生，」，".repeat(units);
            let started = std::time::Instant::now();
            let document = analyze_document(&text, &options()).unwrap();
            eprintln!(
                "vocatives: {units} units, {} lines, {:?}",
                document.dialogue.lines.len(),
                started.elapsed()
            );
        }
    }
}
