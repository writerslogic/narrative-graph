use super::pack::LanguagePack;
use super::quotes::QuoteMap;
use super::register::Register;
use super::{entities, segment};

/// Document-wide evidence about names, shared across extraction calls.
///
/// ```
/// use narrative_graph::heuristic::{extract_aggregates_in, Context};
/// use narrative_graph::Options;
///
/// let mut context = Context::default().with_narrator("wren");
/// context.learn("Mrs. Chen waved. Then she fed the cat.");
/// let found = extract_aggregates_in("I met my mother, Nora.", &Options::default(), &context)
///     .unwrap();
/// assert!(found.iter().any(|a| a.relation == "mother_of"));
/// ```
#[derive(Debug, Default, Clone)]
pub struct Context {
    register: Register,
    narrator: Option<String>,
}

impl Context {
    /// Resolve first-person narration to the supplied normalized name (lowercase, with underscores).
    pub fn with_narrator(mut self, canonical: &str) -> Self {
        self.narrator = Some(canonical.to_string());
        self
    }

    /// Learn from every paragraph before extracting so all calls share the document's name evidence.
    pub fn learn(&mut self, text: &str) {
        observe_text(&mut self.register, text, &super::pack::ENGLISH);
    }

    pub(super) fn register(&self) -> &Register {
        &self.register
    }

    pub(super) fn narrator(&self) -> Option<&str> {
        self.narrator.as_deref()
    }
}

/// True when any line is blank (whitespace only), independent of line-ending style.
pub(super) fn has_blank_line(text: &str) -> bool {
    let mut newlines = 0;
    for c in text.chars() {
        match c {
            '\n' => {
                newlines += 1;
                if newlines == 2 {
                    return true;
                }
            }
            c if c.is_whitespace() => {}
            _ => newlines = 0,
        }
    }
    false
}

// Exclude quoted vocatives from the evidence used to resolve narrative pronouns.
pub(super) fn observe_text(register: &mut Register, text: &str, pack: &LanguagePack) {
    let mut open = false;
    let mut single = false;
    let mut previous_end = 0usize;
    let paragraph_break = if has_blank_line(text) { 2 } else { 1 };
    for (sent_text, sent_start) in segment::split_sentences(text, pack) {
        if text[previous_end..sent_start].matches('\n').count() >= paragraph_break
            && sent_text
                .trim_start()
                .starts_with(super::quotes::is_speech_mark)
        {
            open = false;
        }
        previous_end = sent_start + sent_text.len();
        let quotes = QuoteMap::scan_carrying(sent_text, open, single);
        open = quotes.open_at_end;
        single = quotes.single_at_end;

        let named = entities::mentions_for_register(sent_text, pack);
        let mentions: Vec<_> = named.iter().filter(|m| !quotes.inside(m.start)).collect();
        let pronouns: Vec<_> = entities::extract_pronouns(sent_text, pack)
            .into_iter()
            .filter(|p| !quotes.inside(p.start))
            .map(|p| (p.text, p.start))
            .collect();
        register.observe(sent_text, &mentions, &pronouns, pack);
    }
}
