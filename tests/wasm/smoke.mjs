// Usage: node tests/wasm/smoke.mjs <dir containing wasm-bindgen --target nodejs output>
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import path from "node:path";

const dir = path.resolve(process.argv[2] ?? "");
const wasm = createRequire(import.meta.url)(path.join(dir, "narrative_graph.js"));

const text = "Ada Quill met Boris Vane in the harbor. Ada thanked Boris.";
const analysis = JSON.parse(wasm.analyze(text));
assert.equal(typeof analysis, "object");
assert.ok(Array.isArray(analysis.candidates) && Array.isArray(analysis.aggregates) && Array.isArray(analysis.conflicts), "analysis arrays");
assert.equal(wasm.analyze(text, "{}"), wasm.analyze(text), "empty options equal defaults");

assert.throws(() => wasm.analyze(text, "{"), /invalid options JSON/);
assert.throws(() => wasm.analyze(text, '{"min_confidence":1.5}'), /confidence/i);

const sceneText = "🐉. Nora waved.";
const scene = JSON.parse(wasm.analyzeScene(sceneText));
assert.equal(scene.schema, 1);
assert.deepEqual(scene.read.sections, [[0, Buffer.byteLength(sceneText)]]);
assert.deepEqual(scene.read.gaps, []);
assert.deepEqual(scene.evidence.aggregates, scene.read.document.analysis.aggregates);

const speech = "🐉. Nora whispered, “I will wait.”";
const compact = JSON.parse(wasm.analyzeNamesAndSpeech(speech));
const slice = ([start, end]) => Buffer.from(speech).subarray(start, end).toString();
assert.deepEqual(compact.names.map(slice), ["Nora"]);
assert.deepEqual(compact.spoken.map(slice), ["“I will wait.”"]);
const command = "🐉. Nora whispered, “Stay here.”";
const { mentions, dialogue } = JSON.parse(wasm.analyzeScene(command)).read.document;
assert.deepEqual(JSON.parse(wasm.analyzeNamesAndSpeech(command)), {
  names: mentions.filter(m => m.kind === "name").map(m => m.span),
  spoken: dialogue.lines.flatMap(line => line.spoken_spans),
});
assert.throws(() => wasm.analyzeNamesAndSpeech(speech, "{"), /invalid options JSON/);
if (wasm.tag_parts_of_speech) {
  const full = JSON.parse(wasm.tag_parts_of_speech(speech, "en"));
  for (const span of full.spans) span.feats = "";
  assert.deepEqual(JSON.parse(wasm.tag_without_features(speech, "en")), full);
}
console.log("wasm smoke ok");
