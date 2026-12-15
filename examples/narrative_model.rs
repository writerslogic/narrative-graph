//! Print the narrative model's mentions, clusters and quotation speakers for a
//! text file as JSON: `narrative_model MODEL_DIR TEXT_FILE [QUOTES_JSON]`. Quotations are the
//! byte spans in QUOTES_JSON, else [`narrative_graph::narrative_model::quotations`].

use narrative_graph::{analyze_document, narrative_model::quotations, NarrativeModel, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(directory), Some(path)) = (args.next(), args.next()) else {
        return Err("usage: narrative_model MODEL_DIR TEXT_FILE".into());
    };
    let model = NarrativeModel::load(directory)?;
    let text = std::fs::read_to_string(path)?;
    let quotes = match args.next() {
        Some(spans) => serde_json::from_str(&std::fs::read_to_string(spans)?)?,
        None => quotations(
            &text,
            &analyze_document(&text, &Options::default())?.dialogue,
        ),
    };
    let analysis = model.analyze(&text, &quotes)?;
    println!("{}", serde_json::to_string_pretty(&analysis)?);
    Ok(())
}
