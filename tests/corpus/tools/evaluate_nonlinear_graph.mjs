import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';

const [binary, directory] = process.argv.slice(2);
if (!binary || !directory) throw new Error('Supply a Graph CLI and a nonlinear JSON directory');

const totals = {
  works: 0, passages: 0, goldCauses: 0, propositions: 0,
  stateChanges: 0, stateAssertions: 0, stateSourceKeys: 0, stateResultKeys: 0,
  surfaceCompatibleCrossPassageStates: 0, causeLinks: 0, samePassageCauses: 0,
  passagesStartingWithConsequenceCue: 0, crossPassageCauses: 0,
  crossPassageCauseTruePositives: 0, crossPassageCauseFalsePositives: 0,
  goldCausesWithBothPredicates: 0, goldCausesWithResolvedParticipants: 0,
};
const pair = (a, b) => JSON.stringify([a, b]);
const role = (p, name) => p.arguments.find(a => a.role === name);
const normalize = s => s.toLowerCase().replace(/\s+/g, ' ').trim();
const families = new Set();

for (const file of readdirSync(directory).filter(f => f.endsWith('.json')).sort()) {
  const work = JSON.parse(readFileSync(join(directory, file), 'utf8'));
  if (work.story_id === 'S01' || work.source_index === 1) continue;
  assert.ok(!families.has(work.source_index), 'repeated source work');
  families.add(work.source_index);
  const scenes = work.syuzhet_order.map(i => ({
    id: work.story_graph.events[i - 1].id,
    text: work.events_chronological[i - 1],
  }));
  totals.passagesStartingWithConsequenceCue += scenes.filter(s =>
    /^(?:(?:therefore|consequently|thus|hence|accordingly|as a result|as a consequence|for this reason|this is why)\b|so,)/i.test(s.text.trimStart())).length;
  const text = scenes.map(s => s.text).join('\n\n');
  const run = spawnSync(resolve(binary), ['document', '-'], {
    input: text, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  if (run.status !== 0) throw new Error(`Graph extraction failed: ${run.status ?? run.error?.code}`);
  const graph = JSON.parse(run.stdout);
  const ranges = [];
  let cursor = 0;
  for (const scene of scenes) {
    const end = cursor + Buffer.byteLength(scene.text);
    ranges.push({ id: scene.id, start: cursor, end });
    cursor = end + 2;
  }
  const owner = ([a, b]) => ranges.find(s => s.start <= a && a < b && b <= s.end)?.id;
  const source = span => Buffer.from(text).subarray(...span).toString('utf8');
  const anchors = new Map(), participants = new Set();
  const stateAssertions = new Map(), stateSources = [];
  for (const p of graph.propositions) {
    const scene = owner(p.predicate);
    if (!scene) continue;
    assert.ok(!anchors.has(pair(...p.predicate)), 'duplicate predicate anchor');
    anchors.set(pair(...p.predicate), scene);
    if (p.arguments.some(a => a.entity && ['agent', 'patient', 'subject', 'experiencer', 'speaker'].includes(a.role))) participants.add(scene);
    const holder = role(p, 'patient') ?? role(p, 'subject') ?? role(p, 'agent');
    const holderKey = holder && normalize(holder.entity ?? source(holder.span));
    if (!holderKey) continue;
    for (const [kind, name] of [['assertion', 'state'], ['source', 'source'], ['result', 'state']]) {
      if (p.kind !== (kind === 'assertion' ? 'state' : 'state_change')) continue;
      const arg = role(p, name);
      if (!arg) continue;
      const key = pair(holderKey, normalize(source(arg.span)));
      if (kind === 'assertion') {
        if (!stateAssertions.has(key)) stateAssertions.set(key, new Set());
        stateAssertions.get(key).add(scene);
      } else if (kind === 'source') {
        stateSources.push([key, scene]);
        totals.stateSourceKeys++;
      } else totals.stateResultKeys++;
    }
  }
  const predicted = new Set();
  for (const link of graph.proposition_links.filter(l => l.kind === 'cause')) {
    totals.causeLinks++;
    const a = anchors.get(pair(...link.from)), b = anchors.get(pair(...link.to));
    if (a && b && a === b) totals.samePassageCauses++;
    if (a && b && a !== b && owner(link.cue)) predicted.add(pair(a, b));
  }
  const gold = new Set(work.story_graph.edges.filter(e => e.type === 'CAUSES').map(e => pair(e.from, e.to)));
  totals.works++;
  totals.passages += scenes.length;
  totals.goldCauses += gold.size;
  totals.propositions += graph.propositions.length;
  totals.stateChanges += graph.propositions.filter(p => p.kind === 'state_change').length;
  totals.stateAssertions += graph.propositions.filter(p => p.kind === 'state').length;
  totals.surfaceCompatibleCrossPassageStates += stateSources.filter(([key, scene]) =>
    [...stateAssertions.get(key) ?? []].some(other => other !== scene)).length;
  totals.crossPassageCauses += predicted.size;
  totals.crossPassageCauseTruePositives += [...predicted].filter(e => gold.has(e)).length;
  totals.crossPassageCauseFalsePositives += [...predicted].filter(e => !gold.has(e)).length;
  totals.goldCausesWithBothPredicates += [...gold].filter(e => {
    const [a, b] = JSON.parse(e); return [...anchors.values()].includes(a) && [...anchors.values()].includes(b);
  }).length;
  totals.goldCausesWithResolvedParticipants += [...gold].filter(e => {
    const [a, b] = JSON.parse(e); return participants.has(a) && participants.has(b);
  }).length;
}

console.log(JSON.stringify(totals, null, 2));
