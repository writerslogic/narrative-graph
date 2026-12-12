//! Attribute each quotation of a text file to a character with the speaker model:
//! `speaker_model MODEL_DIR TEXT_FILE`. The window steps are used directly, so a caller
//! could cache results by `SpeakerWindow::key` or run windows on several threads.

use narrative_graph::SpeakerModel;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(directory), Some(path)) = (args.next(), args.next()) else {
        return Err("usage: speaker_model MODEL_DIR TEXT_FILE".into());
    };
    let model = SpeakerModel::load(directory)?;
    let text = std::fs::read_to_string(path)?;

    let plan = model.plan(&text)?;
    let mut results = Vec::new();
    for index in 0..plan.windows().len() {
        results.push(model.run_window(&plan, index)?);
    }
    let analysis = plan.decode(&results)?;

    for quote in &analysis.quotes {
        let speaker = quote
            .speaker
            .map_or("(not scored)", |index| analysis.characters[index].name.as_str());
        println!(
            "{speaker} {:.4} {:?}",
            quote.probability,
            &text[quote.start..quote.end]
        );
    }
    Ok(())
}
