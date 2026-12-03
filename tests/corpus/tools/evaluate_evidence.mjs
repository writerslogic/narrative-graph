import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { projectExplicitCauses } from './project_explicit_causes.mjs';

const [graphBinary, lensModule, nonlinear, litbank, legacyBinary, privateProjection, syntaxDirectory] = process.argv.slice(2);
if (!graphBinary || !lensModule || !nonlinear || !litbank) {
  throw new Error('Supply a Graph binary, frozen Lens index.mjs, anonymized nonlinear JSON directory, and LitBank event BRAT directory');
}
const { analyzeManuscript, ManuscriptSession } = await import(pathToFileURL(resolve(lensModule)));
let ProjectedSession;
if (privateProjection) {
  // Load the separate local addon instead of reusing the stock addon's override.
  delete process.env.NAPI_RS_NATIVE_LIBRARY_PATH;
  ({ ManuscriptSession: ProjectedSession } = await import(pathToFileURL(resolve(privateProjection))));
}
// The frozen report can assign the same finding fingerprint to different
// missing premises on one passage. The replay scores the uncapped inference table.
const configuration = { rules: ['NL-NARRATIVE-DEPENDENCY'], limits: { maxFindings: 1 } };
const emptyGraph = {
  analysis: { candidates: [], aggregates: [], conflicts: [] },
  characters: [], mentions: [], timeline: [], events: [], knowledge: [],
  dialogue: { lines: [], unattributed: 0 },
};
const asserted = p => p.factuality === 'asserted' && p.modality === 'actual';
const eventRealis = p => asserted(p) && p.polarity === 'asserted';
const score = () => ({ tp: 0, fp: 0, fn: 0, works: 0 });
const edge = (a, b) => JSON.stringify([a, b]);
const count = (m, predicted, gold) => {
  const matched = [...predicted].filter(id => gold.has(id)).length;
  m.tp += matched;
  m.fp += predicted.size - matched;
  m.fn += gold.size - matched;
  m.works++;
};
const measured = {
  incumbentLocalization: score(), candidateLocalization: score(),
  candidateRealisLocalization: score(), candidateWithParticipants: score(),
  candidateWithResolvedParticipant: score(),
  incumbentRawCause: score(), candidateRawLinks: score(),
  candidateContextCause: score(), candidateEstablishedCause: score(), candidateLensCause: score(),
  candidateGoldOrder: score(),
  goldResultsOnly: score(), goldPremisesAndResults: score(), goldPremisesResultsAndOrder: score(),
};
if (ProjectedSession) {
  for (const key of ['projectedExplicitCause', 'projectedInferredCause', 'projectedLensCause', 'projectedGoldOrder']) measured[key] = score();
}
const mapping = {
  propositions: 0, unalignedPropositions: 0, unmappedPropositions: 0,
  explicitCauses: 0, sameSceneCauses: 0, crossSceneCauses: 0,
  unalignedCauses: 0, unmappedCauses: 0, submittedCauses: 0,
  establishedCauses: 0, unestablishedCauses: 0,
};
const legacy = { documents: 0, analysisDifferences: 0, dialogueDifferences: 0 };
const sceneCoverage = { goldPairs: 0, withPredicates: 0, withActualAssertions: 0, withResolvedParticipants: 0, withTimeArguments: 0, withOrderingEvidence: 0 };
const sceneGraphProjection = { crossPassageByKind: {}, unownedLinks: 0 };

function extract(binary, text, syntax) {
  const args = ['document', '-'];
  if (syntax) {
    const key = createHash('sha256').update(text).digest('hex');
    args.push('--syntax', resolve(syntax, `${key}.json`));
  }
  const result = spawnSync(resolve(binary), args, {
    encoding: 'utf8', input: text, maxBuffer: 64 * 1024 * 1024,
  });
  if (result.status !== 0) throw new Error(`Graph extraction failed (${result.status ?? result.error?.code ?? result.signal})`);
  return JSON.parse(result.stdout);
}

function candidateDocument(text) {
  const document = extract(graphBinary, text, syntaxDirectory);
  if (legacyBinary) {
    const { propositions, proposition_links, ...compatible } = document;
    const incumbent = extract(legacyBinary, text);
    legacy.documents++;
    legacy.analysisDifferences += Number(!isDeepStrictEqual(incumbent, compatible));
    legacy.dialogueDifferences += Number(!isDeepStrictEqual(incumbent.dialogue, compatible.dialogue));
  }
  return document;
}

function coordinates(text) {
  let bytes = 0, utf16 = 0;
  const fromByte = new Map([[0, 0]]), fromScalar = [0];
  for (const char of text) {
    bytes += Buffer.byteLength(char);
    utf16 += char.length;
    fromByte.set(bytes, utf16);
    fromScalar.push(utf16);
  }
  return { fromByte, fromScalar };
}

function countTriggers(metric, spans, gold) {
  const predicted = new Set();
  for (const [a, b] of spans) {
    if (!Number.isInteger(a) || !Number.isInteger(b) || a >= b) throw new Error('Invalid predicate range');
    const match = gold.find(g => g.a >= a && g.b <= b && !predicted.has(g.id));
    predicted.add(match?.id ?? edge(a, b));
  }
  count(metric, predicted, new Set(gold.map(g => g.id)));
}

const roles = {
  action: 'event', state: 'assertion', state_change: 'event', communication: 'tell',
  knowledge: 'knowledge', belief: 'belief', intention: 'intention', goal: 'intention',
  commitment: 'setup', resolution: 'payoff',
};
const actorRoles = new Set(['agent', 'experiencer', 'speaker', 'subject', 'patient']);
const counterpartRoles = ['recipient', 'patient', 'theme'];
const requiresContent = new Set(['tell', 'knowledge', 'belief', 'intention']);
const portableId = s => typeof s === 'string' && s.trim() && Buffer.byteLength(s) <= 256 && !/\p{Cc}/u.test(s);

function participant(proposition, roles) {
  for (const role of roles) {
    const argument = proposition.arguments.find(a => a.role === role && portableId(a.entity));
    if (argument) return argument.entity;
  }
}

function topic(proposition, scene) {
  const content = proposition.arguments.find(a => a.role === 'content');
  if (!content) return;
  const [a, b] = content.span.map(byte => scene.offsets.get(byte - scene.start));
  if (a == null || b == null || a >= b) return;
  const thread = scene.text.slice(a, b).trim().replace(/[.!?]+$/, '').replace(/\s+/g, ' ').toLowerCase();
  if (portableId(thread)) return thread;
}

function candidateAnnotations(scenes, document) {
  let start = 0;
  const aligned = scenes.map(scene => {
    const end = start + Buffer.byteLength(scene.text);
    const row = { ...scene, start, end, offsets: coordinates(scene.text).fromByte, annotations: [] };
    start = end + 2;
    return row;
  });
  const anchors = new Map();
  const coverage = { predicates: new Set(), actual: new Set(), resolved: new Set(), time: new Set(), ordering: new Set() };
  for (const p of document.propositions) {
    mapping.propositions++;
    const [a, b] = p.span;
    const scene = aligned.find(s => a >= s.start && b <= s.end);
    const utf16Start = scene?.offsets.get(a - scene.start), utf16End = scene?.offsets.get(b - scene.start);
    if (utf16Start == null || utf16End == null || utf16Start >= utf16End) {
      mapping.unalignedPropositions++;
      continue;
    }
    const key = p.predicate.join('-');
    if (anchors.has(key)) throw new Error('Duplicate predicate anchor');
    const anchor = { scene, realis: eventRealis(p) };
    anchors.set(key, anchor);
    coverage.predicates.add(scene.id);
    if (anchor.realis) coverage.actual.add(scene.id);
    const quote = scene.text.slice(utf16Start, utf16End);
    const role = p.factuality === 'question' ? 'question' : roles[p.kind];
    const actor = participant(p, actorRoles), counterpart = participant(p, counterpartRoles);
    if (actor) coverage.resolved.add(scene.id);
    if (p.arguments.some(a => a.role === 'time')) coverage.time.add(scene.id);
    const id = `predicate-${key}`;
    const thread = requiresContent.has(role) ? topic(p, scene) : id;
    if ((!asserted(p) && p.factuality !== 'question') || !role ||
        (requiresContent.has(role) && (!actor || !thread || !eventRealis(p))) ||
        !quote.trim() || Buffer.byteLength(quote) > 8192) {
      mapping.unmappedPropositions++;
      continue;
    }
    anchor.annotation = {
      id, source: { sceneId: scene.id, utf16Start, utf16End, quote },
      fact: { role, thread, actor, counterpart: actor === counterpart ? undefined : counterpart, value: p.polarity === 'asserted' },
      premises: [],
    };
    scene.annotations.push(anchor.annotation);
  }
  const direct = new Set();
  for (const link of document.proposition_links.filter(l => l.kind === 'before')) {
    const from = anchors.get(link.from.join('-')), to = anchors.get(link.to.join('-'));
    if (from && to && from.scene !== to.scene) coverage.ordering.add(edge(from.scene.id, to.scene.id));
  }
  for (const link of document.proposition_links.filter(l => l.kind === 'cause')) {
    mapping.explicitCauses++;
    const from = anchors.get(link.from.join('-')), to = anchors.get(link.to.join('-'));
    if (!from || !to) {
      mapping.unalignedCauses++;
      continue;
    }
    if (from.scene === to.scene) mapping.sameSceneCauses++;
    else {
      mapping.crossSceneCauses++;
      if (from.realis && to.realis) direct.add(edge(from.scene.id, to.scene.id));
    }
    if (!from.realis || !to.realis || !from.annotation || !to.annotation || to.annotation.premises.length >= 8) {
      mapping.unmappedCauses++;
      continue;
    }
    if (to.annotation.premises.some(p => isDeepStrictEqual(p.fact, from.annotation.fact))) continue;
    to.annotation.premises.push({ relation: 'explicit_cause', fact: from.annotation.fact });
    mapping.submittedCauses++;
  }
  return { aligned, direct, coverage };
}

function lensEdges(reading, kinds, countPremises = false, premiseRelations) {
  const edges = new Set();
  for (const row of reading.inferences.filter(r => kinds.includes(r.kind))) {
    if (row.kind === 'dependency') {
      if (premiseRelations && !premiseRelations.includes(reading.observations[row.anchor].premises[row.premise]?.relation)) continue;
      if (countPremises) {
        mapping[row.status === 'established' ? 'establishedCauses' : 'unestablishedCauses']++;
      }
      if (row.status !== 'established') continue;
    }
    const effect = reading.observations[row.anchor].source.sceneId;
    for (const i of row.support) {
      const cause = reading.observations[i].source.sceneId;
      if (cause !== effect) edges.add(edge(cause, effect));
    }
  }
  return edges;
}

async function replay(input, annotationsByScene, Session = ManuscriptSession, graphs) {
  const session = new Session();
  let revision = await session.submit(input);
  for (const { id } of input.scenes) {
    const observations = annotationsByScene.get(id) ?? [];
    revision = (await session.setUpstream(revision, {
      sceneId: id, textRevision: 1, narrative: graphs?.get(id) ?? emptyGraph,
    })).revision;
    if (observations.length) {
      revision = (await session.update(revision, { kind: 'annotate', sceneId: id, textRevision: 1, observations })).revision;
    }
  }
  for (;;) {
    const delta = await session.step(revision, { maxMillis: 30000, maxWorkUnits: 10000 });
    if (delta.priority === 'deep') break;
    if (!delta.workUnits) throw new Error('Lens analysis did not converge');
  }
  return (await session.currentReport())[1].narrative;
}

function sceneGraphs(scenes, document) {
  const graphs = new Map(), byAnchor = new Map(), crossPassage = [];
  for (const scene of scenes) graphs.set(scene.id, { ...emptyGraph, propositions: [], proposition_links: [] });
  const contains = (scene, [a, b]) => a < b && scene.offsets.has(a - scene.start) && scene.offsets.has(b - scene.start);
  const local = (span, scene) => span.map(n => n - scene.start);
  for (const p of document.propositions) {
    const scene = scenes.find(s => contains(s, p.span));
    if (!scene || !contains(scene, p.predicate)) continue;
    const { propositions } = graphs.get(scene.id);
    byAnchor.set(p.predicate.join('-'), scene);
    propositions.push({ ...p, span: local(p.span, scene), predicate: local(p.predicate, scene),
      utterance: p.utterance && contains(scene, p.utterance) ? local(p.utterance, scene) : null,
      arguments: p.arguments.filter(a => contains(scene, a.span)).map(a => ({ ...a, span: local(a.span, scene) })),
    });
  }
  for (const l of document.proposition_links) {
    const scene = byAnchor.get(l.from.join('-')), target = byAnchor.get(l.to.join('-'));
    const cueOwner = scenes.find(s => contains(s, l.cue));
    if (!scene || !target || !cueOwner) {
      sceneGraphProjection.unownedLinks++;
      continue;
    }
    if (target !== scene || cueOwner !== scene) {
      const anchor = (owner, span) => ({ sceneId: owner.id, span: local(span, owner) });
      crossPassage.push({ kind: l.kind, from: anchor(scene, l.from), to: anchor(target, l.to), cue: anchor(cueOwner, l.cue) });
      continue;
    }
    graphs.get(scene.id).proposition_links.push({ ...l, from: local(l.from, scene), to: local(l.to, scene), cue: local(l.cue, scene) });
  }
  return { graphs, crossPassage };
}

function goldStateAnnotations(scenes, events, order) {
  if (events.every(event => event.pre == null && event.post == null)) return;
  const stateMap = value => value && typeof value === 'object' && !Array.isArray(value)
    && Object.values(value).every(flag => typeof flag === 'boolean');
  if (events.some(event => !stateMap(event.pre) || !stateMap(event.post))) throw new Error('Incomplete gold state annotation');
  const results = new Map(), withPremises = new Map();
  scenes.forEach(({ id, text }, i) => {
    const event = events[order[i] - 1];
    const source = { sceneId: id, utf16Start: 0, utf16End: text.length, quote: text };
    const state = ([thread, value]) => ({ role: 'truth', thread, value });
    const observations = Object.entries(event.post).map((entry, i) => ({
      id: `${id}-result-${i}`, source, fact: state(entry),
    }));
    results.set(id, observations);
    withPremises.set(id, [...observations, ...Object.entries(event.pre).map((entry, i) => ({
      id: `${id}-premise-${i}`, source, fact: { role: 'event', thread: id },
      premises: [{ relation: 'prerequisite', fact: state(entry) }],
    }))]);
  });
  return { results, withPremises };
}

const contextual = ['textual_cause', 'knowledge_source'];
const causal = [...contextual, 'dependency'];
const families = new Set();
for (const file of readdirSync(nonlinear).filter(n => n.endsWith('.json')).sort()) {
  const work = JSON.parse(readFileSync(join(nonlinear, file), 'utf8'));
  if (work.story_id === 'S01' || work.source_index === 1) continue;
  if (families.has(work.source_index)) throw new Error('Repeated source work');
  families.add(work.source_index);
  const { story_graph: graph, syuzhet_order: order, events_chronological: prose } = work;
  const scenes = order.map((i, index) => ({ id: `scene-${index + 1}`, text: prose[i - 1] }));
  const alignedGoldIds = new Map(order.map((i, index) => [graph.events[i - 1].id, scenes[index].id]));
  const input = { documentId: 'evaluation', scenes, configuration };
  const gold = new Set(graph.edges.filter(e => e.type === 'CAUSES').map(e => {
    const from = alignedGoldIds.get(e.from), to = alignedGoldIds.get(e.to);
    if (!from || !to) throw new Error('Gold causal endpoint did not align to a scene');
    return edge(from, to);
  }));
  count(measured.incumbentRawCause, lensEdges(analyzeManuscript(input).narrative, contextual), gold);
  const document = candidateDocument(scenes.map(s => s.text).join('\n\n'));
  const { aligned, direct, coverage } = candidateAnnotations(scenes, document);
  for (const pair of gold) {
    sceneCoverage.goldPairs++;
    const [a, b] = JSON.parse(pair);
    for (const [name, covered] of [
      ['withPredicates', coverage.predicates], ['withActualAssertions', coverage.actual],
      ['withResolvedParticipants', coverage.resolved], ['withTimeArguments', coverage.time],
    ]) {
      sceneCoverage[name] += Number(covered.has(a) && covered.has(b));
    }
    sceneCoverage.withOrderingEvidence += Number(coverage.ordering.has(pair));
  }
  count(measured.candidateRawLinks, direct, gold);
  const candidate = new Map(aligned.map(({ id, annotations }) => [id, annotations]));
  const reading = await replay(input, candidate);
  const context = lensEdges(reading, contextual);
  const dependency = lensEdges(reading, ['dependency'], true);
  count(measured.candidateContextCause, context, gold);
  count(measured.candidateEstablishedCause, dependency, gold);
  count(measured.candidateLensCause, new Set([...context, ...dependency]), gold);

  const ordered = { ...input, scenes: scenes.map((scene, i) => ({
    ...scene, chronology: { lane: 'evaluation', key: String(order[i]).padStart(6, '0') },
  })) };
  count(measured.candidateGoldOrder, lensEdges(await replay(ordered, candidate), causal), gold);
  const stateOracle = goldStateAnnotations(scenes, graph.events, order);
  if (stateOracle) {
    const { results, withPremises } = stateOracle;
    for (const [name, replayInput, observations] of [
      ['goldResultsOnly', input, results],
      ['goldPremisesAndResults', input, withPremises],
      ['goldPremisesResultsAndOrder', ordered, withPremises],
    ]) {
      count(measured[name], lensEdges(await replay(replayInput, observations, ProjectedSession ?? ManuscriptSession), causal), gold);
    }
  }
  if (ProjectedSession) {
    const { graphs, crossPassage } = sceneGraphs(aligned, document);
    for (const { kind } of crossPassage) {
      sceneGraphProjection.crossPassageByKind[kind] = (sceneGraphProjection.crossPassageByKind[kind] ?? 0) + 1;
    }
    const explicitLinks = projectExplicitCauses(aligned, document);
    const projected = await replay(input, explicitLinks, ProjectedSession, graphs);
    const explicit = lensEdges(projected, ['textual_cause', 'dependency'], false, ['explicit_cause']);
    const inferred = lensEdges(projected, ['knowledge_source', 'dependency'], false, ['prerequisite', 'enables']);
    count(measured.projectedExplicitCause, explicit, gold);
    count(measured.projectedInferredCause, inferred, gold);
    count(measured.projectedLensCause, new Set([...explicit, ...inferred]), gold);
    const withOrder = await replay(ordered, explicitLinks, ProjectedSession, graphs);
    count(measured.projectedGoldOrder, lensEdges(withOrder, causal), gold);
  }
}

for (const file of readdirSync(litbank).filter(n => n.endsWith('.ann')).sort()) {
  const text = readFileSync(join(litbank, file.replace(/\.ann$/, '.txt')), 'utf8');
  const { fromByte, fromScalar } = coordinates(text);
  const labels = readFileSync(join(litbank, file), 'utf8').split(/\r?\n/).filter(l => /^T\d+\t/.test(l));
  const gold = labels.map(line => {
    const [id, region, quote] = line.split('\t');
    const match = /^EVENT (\d+) (\d+)$/i.exec(region);
    if (!match) throw new Error('Unsupported BRAT event annotation');
    const a = fromScalar[+match[1]], b = fromScalar[+match[2]];
    if (text.slice(a, b) !== quote) throw new Error('Gold trigger source mismatch');
    return { id, a, b };
  });
  const incumbent = analyzeManuscript({ documentId: 'evaluation', scenes: [{ id: 'excerpt', text }], configuration });
  const legacySpans = incumbent.narrative.observations.filter(o => o.trigger)
    .map(o => [o.trigger.utf16Start, o.trigger.utf16End]);
  countTriggers(measured.incumbentLocalization, legacySpans, gold);
  const { propositions } = candidateDocument(text);
  const spans = rows => rows.map(p => p.predicate.map(byte => fromByte.get(byte)));
  countTriggers(measured.candidateLocalization, spans(propositions), gold);
  const factive = propositions.filter(eventRealis);
  countTriggers(measured.candidateRealisLocalization, spans(factive), gold);
  countTriggers(measured.candidateWithParticipants, spans(factive.filter(p => p.arguments.some(a => actorRoles.has(a.role)))), gold);
  countTriggers(measured.candidateWithResolvedParticipant, spans(factive.filter(p => participant(p, actorRoles))), gold);
}

if (!families.size || !measured.candidateLocalization.works) throw new Error('An evaluation cohort is empty');
for (const m of Object.values(measured)) {
  m.precision = m.tp + m.fp ? m.tp / (m.tp + m.fp) : null;
  m.recall = m.tp + m.fn ? m.tp / (m.tp + m.fn) : null;
  m.f1 = m.tp + m.fp + m.fn ? 2 * m.tp / (2 * m.tp + m.fp + m.fn) : null;
}
console.log(JSON.stringify({
  measured, mapping, sceneCoverage,
  sceneGraphProjection: ProjectedSession ? sceneGraphProjection : undefined,
  legacy: legacyBinary ? legacy : undefined,
}, null, 2));
