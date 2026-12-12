pub mod base {
    pub const POSSESSIVE_FACTUAL: f32 = 0.85;

    pub const POSSESSIVE_STANCE: f32 = 0.70;

    pub const VERB: f32 = 0.78;

    pub const PHRASE_FACTUAL: f32 = 0.78;

    pub const PHRASE_STANCE: f32 = 0.68;

    pub const PHRASE_EVENT: f32 = 0.62;

    pub const RELATIVE_CLAUSE: f32 = 0.70;
}

pub fn score_confidence(base: f32, gap: usize) -> f32 {
    let proximity_penalty = (gap.saturating_sub(15) as f32 / 15.0).min(1.0) * 0.15;
    (base - base * proximity_penalty).clamp(0.0, 1.0)
}
