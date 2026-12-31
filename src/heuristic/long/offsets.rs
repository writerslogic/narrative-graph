use super::{DocumentAnalysis, Emitted, NarrativeGraphError, Result};

pub(super) fn rebase(
    graph: &mut DocumentAnalysis,
    rows: &mut [Emitted],
    text: &str,
    offset: usize,
) -> Result<()> {
    let mut invalid = None;
    let mut shift = |span: &mut [usize; 2]| {
        if text.get(span[0]..span[1]).is_none() {
            invalid = Some(*span);
            return;
        }
        if let (Some(a), Some(b)) = (span[0].checked_add(offset), span[1].checked_add(offset)) {
            *span = [a, b];
        } else {
            invalid = Some(*span);
        }
    };
    for mention in &mut graph.mentions {
        shift(&mut mention.span);
    }
    for fact in rows {
        shift(&mut fact.candidate.span);
        if let Some(e) = &mut fact.evidence {
            shift(&mut e.sentence);
            shift(&mut e.cue);
            shift(&mut e.subject.span);
            shift(&mut e.object.span);
        }
    }
    for event in &mut graph.events {
        shift(&mut event.span);
        shift(&mut event.trigger);
    }
    for fact in &mut graph.knowledge {
        shift(&mut fact.span);
        shift(&mut fact.content);
    }
    for line in &mut graph.dialogue.lines {
        shift(&mut line.span);
        line.spoken_spans
            .iter_mut()
            .chain(&mut line.tag_span)
            .for_each(&mut shift);
    }
    for response in &mut graph.dialogue.responses {
        shift(&mut response.utterance);
        shift(&mut response.antecedent);
        shift(&mut response.cue);
        if let Some(arg) = &mut response.argument {
            shift(&mut arg.span);
        }
        if let Some(predicate) = &mut response.replacement {
            shift(predicate);
        }
    }
    for lock in &mut graph.locks {
        shift(&mut lock.span);
        shift(&mut lock.object_span);
        shift(&mut lock.trigger);
    }
    for transfer in &mut graph.transfers {
        shift(&mut transfer.span);
        shift(&mut transfer.object_span);
        shift(&mut transfer.trigger);
    }
    for attribute in &mut graph.attributes {
        shift(&mut attribute.span);
        shift(&mut attribute.value_span);
    }
    for p in &mut graph.propositions {
        shift(&mut p.span);
        shift(&mut p.predicate);
        for arg in &mut p.arguments {
            shift(&mut arg.span);
        }
        for q in &mut p.qualifiers {
            shift(&mut q.cue);
        }
        if let Some(span) = &mut p.utterance {
            shift(span);
        }
    }
    for link in &mut graph.proposition_links {
        shift(&mut link.from);
        shift(&mut link.to);
        shift(&mut link.cue);
    }
    let story = &mut graph.story;
    for turn in &mut story.turns {
        shift(&mut turn.utterance);
        turn.manner
            .iter_mut()
            .chain(&mut turn.act_cue)
            .for_each(&mut shift);
        for address in &mut turn.addressed {
            shift(&mut address.span);
        }
    }
    for scene in &mut story.scenes {
        shift(&mut scene.span);
        scene
            .time
            .iter_mut()
            .chain(&mut scene.place)
            .for_each(&mut shift);
        for presence in &mut scene.present {
            shift(&mut presence.evidence);
        }
    }
    for movement in &mut story.movements {
        shift(&mut movement.trigger);
        shift(&mut movement.span);
    }
    for thought in &mut story.thoughts {
        shift(&mut thought.span);
        if let Some(cue) = &mut thought.cue {
            shift(cue);
        }
    }
    for feeling in &mut story.feelings {
        shift(&mut feeling.trigger);
    }
    for change in &mut story.knowledge {
        shift(&mut change.cue);
        shift(&mut change.content);
    }
    for detail in &mut story.traits {
        shift(&mut detail.value);
    }
    for possession in &mut story.possessions {
        shift(&mut possession.thing);
        shift(&mut possession.trigger);
    }
    for untruth in &mut story.untruths {
        shift(&mut untruth.cue);
        shift(&mut untruth.content);
    }

    for voice in &mut story.voices {
        voice.convert_spans(|mut span| {
            shift(&mut span);
            span
        });
    }
    if let Some(span) = invalid {
        return Err(NarrativeGraphError::InvalidEvidenceSpan(span));
    }
    Ok(())
}
