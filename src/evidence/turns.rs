use super::{confidence, contains, valid};
use crate::NarrativeGraphError::{InvalidEvidenceSpan, InvalidReaderEvidence};
use crate::{
    CharacterMention, Dialogue, DocumentAnalysis, NamesDialogueAnalysis, Result, VoiceResolution,
};

type Span = [usize; 2];

impl NamesDialogueAnalysis {
    /// Check mentions and dialogue against the original UTF-8 text.
    ///
    /// # Errors
    ///
    /// Rejects malformed ranges, identities, confidence values and any response links.
    pub fn validate_ranges(&self, text: &str) -> Result<()> {
        if let Some(response) = self.dialogue.responses.first() {
            return Err(InvalidEvidenceSpan(response.utterance));
        }
        validate_dialogue(text, &self.mentions, &self.dialogue)
    }
}

impl DocumentAnalysis {
    /// Check mentions, dialogue lines, story ranges and voice roles before projecting turns.
    /// Response links require separate validation against propositions.
    ///
    /// # Errors
    ///
    /// Rejects malformed ranges, ordering, identities or confidence values.
    pub fn validate_turns(&self, text: &str) -> Result<()> {
        validate_dialogue(text, &self.mentions, &self.dialogue)?;
        for span in self.story.spans() {
            if !valid(text, span) {
                return Err(InvalidEvidenceSpan(span));
            }
        }
        let mut previous = [0, 0];
        for voice in &self.story.voices {
            if voice.span < previous {
                return Err(InvalidEvidenceSpan(voice.span));
            }
            previous = voice.span;
            let mut end = voice.span[0];
            for &piece in &voice.content {
                if piece[0] < end || !contains(voice.span, piece) {
                    return Err(InvalidEvidenceSpan(piece));
                }
                end = piece[1];
            }
            for role in &voice.roles {
                let invalid = match &role.resolution {
                    VoiceResolution::Known { characters } => invalid_assignment(characters),
                    VoiceResolution::Ambiguous { alternatives } => {
                        alternatives.is_empty()
                            || alternatives.iter().any(|ids| invalid_assignment(ids))
                    }
                    VoiceResolution::Unknown
                    | VoiceResolution::Absent
                    | VoiceResolution::NotApplicable => false,
                };
                if invalid {
                    return Err(InvalidReaderEvidence);
                }
            }
        }
        Ok(())
    }
}

fn invalid_assignment(ids: &[String]) -> bool {
    ids.is_empty() || ids.iter().any(|id| id.trim().is_empty())
}

fn validate_dialogue(text: &str, mentions: &[CharacterMention], dialogue: &Dialogue) -> Result<()> {
    for mention in mentions {
        if !valid(text, mention.span) {
            return Err(InvalidEvidenceSpan(mention.span));
        }
        if mention.id.trim().is_empty() {
            return Err(InvalidReaderEvidence);
        }
        if let Some(value) = mention.confidence {
            confidence(value)?;
        }
    }
    let mut enclosing = Vec::<Span>::new();
    for line in &dialogue.lines {
        while enclosing
            .last()
            .is_some_and(|outer| outer[1] <= line.span[0])
        {
            enclosing.pop();
        }
        if !valid(text, line.span)
            || line.spoken_spans.is_empty()
            || enclosing
                .last()
                .is_some_and(|outer| line.span[0] <= outer[0] || line.span[1] > outer[1])
        {
            return Err(InvalidEvidenceSpan(line.span));
        }
        enclosing.push(line.span);
        if let Some(tag) = line.tag_span.filter(|&span| !valid(text, span)) {
            return Err(InvalidEvidenceSpan(tag));
        }
        let mut end = line.span[0];
        for &piece in &line.spoken_spans {
            if piece[0] < end
                || !contains(line.span, piece)
                || !valid(text, piece)
                || line
                    .tag_span
                    .is_some_and(|[a, b]| a < piece[1] && piece[0] < b)
            {
                return Err(InvalidEvidenceSpan(piece));
            }
            end = piece[1];
        }
        if line
            .speaker
            .iter()
            .chain(&line.listener)
            .any(|id| id.trim().is_empty())
        {
            return Err(InvalidReaderEvidence);
        }
        for value in line.confidence.into_iter().chain(line.listener_confidence) {
            confidence(value)?;
        }
        for candidate in &line.possible_speakers {
            if candidate.speaker.trim().is_empty() {
                return Err(InvalidReaderEvidence);
            }
            confidence(candidate.confidence)?;
        }
    }
    Ok(())
}
