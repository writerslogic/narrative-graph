//! Print the narrative model's mentions, clusters and quotation speakers for a
//! text file as JSON: `narrative_model MODEL_DIR TEXT_FILE`. Quotations are the
//! spans between matching straight or curly double quotes.

use narrative_graph::NarrativeModel;

fn quotations(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut open: Option<(usize, char)> = None;
    for (index, ch) in text.char_indices() {
        match (open, ch) {
            (None, '"') => open = Some((index, '"')),
            (None, '\u{201c}') => open = Some((index, '\u{201d}')),
            (Some((start, close)), ch) if ch == close => {
                spans.push((start, index + ch.len_utf8()));
                open = None;
            }
            _ => {}
        }
    }
    spans
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(directory), Some(path)) = (args.next(), args.next()) else {
        return Err("usage: narrative_model MODEL_DIR TEXT_FILE".into());
    };
    let model = NarrativeModel::load(directory)?;
    let text = std::fs::read_to_string(path)?;
    let analysis = model.analyze(&text, &quotations(&text))?;
    println!("{}", serde_json::to_string_pretty(&analysis)?);
    Ok(())
}
