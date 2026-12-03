import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [binary, lensModule, manifest] = process.argv.slice(2);
if (!binary || !lensModule || !manifest) {
  throw new Error('Supply the Graph CLI, private proposition-aware frozen Lens index.mjs, and source-annotated JSON cases');
}
const { ManuscriptSession } = await import(pathToFileURL(resolve(lensModule)));
const configuration = { rules: ['NL-NARRATIVE-DEPENDENCY'], limits: { maxFindings: 1 } };
const anchor = span => span.join(':');
const overlap = (a, b) => Math.max(a[0], b[0]) < Math.min(a[1], b[1]);
const state = a => a.role === 'state' || a.role === 'source';
const time = a => a.role === 'time';
const temporalLink = l => l.kind === 'before' || l.kind === 'overlap';
const cleared = { analysis: { candidates: [], aggregates: [], conflicts: [] }, characters: [], mentions: [],
  timeline: [], events: [], knowledge: [], dialogue: { lines: [], unattributed: 0 } };

function extract(text) {
  const r = spawnSync(resolve(binary), ['document', '-'], { input: text, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (r.status !== 0) throw new Error(`Graph CLI failed (${r.status ?? r.error?.code})`);
  const { propositions, proposition_links } = JSON.parse(r.stdout);
  return { propositions, proposition_links };
}

// Reserve exact matches first and use an overlap only if it has one unclaimed match on each side.
function align(gold, actual) {
  const paired = new Map(), used = new Set();
  for (const g of gold) {
    const a = actual.find(a => !used.has(a) && anchor(g.span) === anchor(a.span));
    if (a) { paired.set(g, a); used.add(a); }
  }
  const remaining = gold.filter(g => !paired.has(g));
  for (const g of remaining) {
    const matches = actual.filter(a => !used.has(a) && overlap(g.span, a.span));
    if (matches.length === 1 && remaining.filter(r => overlap(r.span, matches[0].span)).length === 1) {
      paired.set(g, matches[0]);
      used.add(matches[0]);
    }
  }
  return paired;
}

function replaceOne(gold, actual, stage, spans) {
  const byAnchor = new Map(actual.propositions.map(p => [anchor(p.predicate), p]));
  const propositions = [];
  for (const g of gold.propositions) {
    const p = byAnchor.get(anchor(g.predicate));
    const hasState = ['state', 'state_change'].includes(g.kind);
    const general = a => !(hasState && state(a)) && !time(a);
    if (stage === 'candidatePredicates' && !p) continue;
    if (stage === 'candidateClauseAlignment' && p) {
      propositions.push({ ...g, span: p.span });
    } else if (stage === 'candidateState' && p && hasState) {
      propositions.push({ ...g, kind: p.kind, arguments: [
        ...g.arguments.filter(a => !state(a)), ...p.arguments.filter(state),
      ] });
    } else if (stage === 'candidateTime' && p) {
      propositions.push({ ...g, arguments: [...g.arguments.filter(a => !time(a)), ...p.arguments.filter(time)] });
    } else if (['candidateBoundaries', 'candidateRoles', 'candidateEntities'].includes(stage)) {
      const expected = g.arguments.filter(general), predicted = p?.arguments.filter(general) ?? [];
      const pairs = align(expected, predicted);
      if (stage === 'candidateBoundaries') {
        spans.predicted += predicted.length;
        spans.gold += expected.length;
        spans.relaxed += pairs.size;
        spans.exact += [...pairs].filter(([g, p]) => anchor(g.span) === anchor(p.span)).length;
      }
      const args = [];
      for (const a of expected) {
        const found = pairs.get(a);
        if (stage === 'candidateBoundaries') {
          if (found) args.push({ ...a, span: found.span });
        } else if (stage === 'candidateRoles') {
          args.push(found ? { ...a, role: found.role } : a);
        } else {
          args.push(found ? { ...a, entity: found.entity } : a);
        }
      }
      propositions.push({ ...g, arguments: [...args, ...g.arguments.filter(a => !general(a))] });
    } else {
      propositions.push(g);
    }
  }
  const retained = new Set(propositions.map(p => anchor(p.predicate)));
  const comparable = l => byAnchor.has(anchor(l.from)) && byAnchor.has(anchor(l.to));
  const linked = stage === 'candidateTime' ? [
    ...gold.proposition_links.filter(l => !temporalLink(l) || !comparable(l)), ...actual.proposition_links.filter(temporalLink),
  ] : stage === 'candidateClauseAlignment' ? [
    ...gold.proposition_links.filter(l => l.kind !== 'content' || !comparable(l)), ...actual.proposition_links.filter(l => l.kind === 'content'),
  ] : gold.proposition_links;
  const proposition_links = linked.filter(l => retained.has(anchor(l.from)) && retained.has(anchor(l.to)));
  return { propositions, proposition_links };
}

function causal(reading) {
  const explicit = new Set(), inferred = new Set();
  for (const row of reading.inferences) {
    const target = reading.observations[row.anchor];
    const relation = target.premises[row.premise]?.relation;
    const bucket = row.kind === 'textual_cause' || row.kind === 'dependency' && row.status === 'established' && relation === 'explicit_cause' ? explicit
      : row.kind === 'knowledge_source' || row.kind === 'dependency' && row.status === 'established' && relation === 'prerequisite' ? inferred : null;
    if (!bucket) continue;
    for (const i of row.support) {
      const from = reading.observations[i].source.sceneId, to = target.source.sceneId;
      if (from !== to) bucket.add(JSON.stringify([from, to]));
    }
  }
  return { explicit, inferred };
}

async function replay(scenes, facts, oracleProjection) {
  const session = new ManuscriptSession();
  let revision = await session.submit({ documentId: 'evaluation', scenes, configuration });
  for (let i = 0; i < scenes.length; i++) {
    const { id } = scenes[i];
    const graph = oracleProjection ? {} : facts[i].graph;
    revision = (await session.setUpstream(revision, { sceneId: id, textRevision: 1, narrative: { ...cleared, ...graph } })).revision;
    if (oracleProjection && facts[i].observations?.length) {
      revision = (await session.update(revision, { kind: 'annotate', sceneId: id, textRevision: 1, observations: facts[i].observations })).revision;
    }
  }
  for (;;) {
    const delta = await session.step(revision, { maxMillis: 30000, maxWorkUnits: 1024 });
    if (delta.priority === 'deep') return causal((await session.currentReport())[1].narrative);
    if (!delta.workUnits) throw new Error('Frozen Lens did not converge');
  }
}

const stages = ['candidate', 'candidatePredicates', 'candidateBoundaries', 'candidateRoles', 'candidateEntities',
  'candidateState', 'candidateTime', 'candidateClauseAlignment', 'goldPropositions', 'goldProjection'];
const metric = () => ({ tp: 0, fp: 0, fn: 0, cases: 0 });
const measured = Object.fromEntries(stages.map(stage => [stage, { explicit: metric(), inferred: metric() }]));
const spans = { exact: 0, relaxed: 0, gold: 0, predicted: 0 };
const cases = JSON.parse(readFileSync(manifest, 'utf8'));
if (!Array.isArray(cases) || !cases.length) throw new Error('No source-annotated cases');
for (const { scenes, goldEdges } of cases) {
  const candidate = scenes.map(s => extract(s.text));
  for (const stage of stages) {
    const oracleProjection = stage === 'goldProjection';
    if (oracleProjection && !scenes.every(s => Array.isArray(s.observations))) continue;
    const sources = scenes.map(({ id, text, chronology }) => ({ id, text,
      chronology: ['candidate', 'candidateTime'].includes(stage) ? undefined : chronology,
    }));
    const facts = scenes.map(({ graph, observations }, i) => ({
      observations, graph: stage === 'candidate' ? candidate[i] : replaceOne(graph, candidate[i], stage, spans),
    }));
    const reading = await replay(sources, facts, oracleProjection);
    for (const type of ['explicit', 'inferred']) {
      const gold = new Set(goldEdges[type].map(edge => JSON.stringify(edge)));
      const predicted = reading[type];
      const tp = [...predicted].filter(edge => gold.has(edge)).length;
      const result = measured[stage][type];
      result.tp += tp;
      result.fp += predicted.size - tp;
      result.fn += gold.size - tp;
      result.cases++;
    }
  }
}
console.log(JSON.stringify({ measured, spans }, null, 2));
