export function byteCoordinates(text) {
  let bytes = 0, units = 0;
  const result = new Map([[0, 0]]);
  for (const char of text) {
    bytes += Buffer.byteLength(char);
    units += char.length;
    result.set(bytes, units);
  }
  return result;
}

// This transport retains only Graph's explicit, actual cross-scene assertions.
// Lens still resolves the premise against the supplied source and chronology.
export function projectExplicitCauses(scenes, document) {
  const windows = scenes.map(s => ({ ...s, offsets: byteCoordinates(s.text) }));
  const key = span => span.join(':');
  const contains = ({ start, offsets }, [a, b]) => a < b && offsets.has(a - start) && offsets.has(b - start);
  const anchors = new Map();
  for (const p of document.propositions) {
    if (p.factuality !== 'asserted' || p.modality !== 'actual' || p.polarity !== 'asserted' || p.speaker || p.utterance) continue;
    const scene = windows.find(s => contains(s, p.span) && contains(s, p.predicate));
    if (scene) anchors.set(key(p.predicate), { scene, span: p.span });
  }
  const annotations = new Map(), built = new Map();
  function observation(anchor, evidence) {
    if (built.has(anchor)) return built.get(anchor);
    const { scene, span } = anchors.get(anchor);
    const [a, b] = evidence && contains(scene, evidence) ? [Math.min(span[0], evidence[0]), Math.max(span[1], evidence[1])] : span;
    const [utf16Start, utf16End] = [scene.offsets.get(a - scene.start), scene.offsets.get(b - scene.start)];
    const quote = scene.text.slice(utf16Start, utf16End);
    if (!quote.trim() || b - a > 8192) return;
    const id = `graph-cause-${anchor}`;
    const entry = { id, source: { sceneId: scene.id, utf16Start, utf16End, quote },
      fact: { role: 'assertion', thread: id }, premises: [] };
    if (!annotations.has(scene.id)) annotations.set(scene.id, []);
    annotations.get(scene.id).push(entry);
    built.set(anchor, entry);
    return entry;
  }
  for (const l of document.proposition_links) {
    if (l.kind !== 'cause') continue;
    const origin = key(l.from), target = key(l.to);
    const from = anchors.get(origin), to = anchors.get(target);
    if (!from || !to || from.scene === to.scene || ![from.scene, to.scene].some(s => contains(s, l.cue))) continue;
    const cause = observation(origin, l.cue), effect = observation(target, l.cue);
    if (!cause || !effect || effect.premises.length >= 8 || effect.premises.some(p => p.fact.thread === cause.fact.thread)) continue;
    effect.premises.push({ relation: 'explicit_cause', fact: cause.fact });
  }
  return annotations;
}
