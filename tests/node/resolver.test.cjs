const assert = require("node:assert/strict");
const test = require("node:test");
const { analyzeDocumentNapi } = require("../..");

test("document attribution revises a speaker without moving its UTF-16 occurrence", () => {
  const prefix = "🦊 The gate swung shut. “I carried the box,” said Raven.";
  const text = prefix + "\n\nRaven’s real name was Lina Voss.";
  const before = analyzeDocumentNapi(prefix).dialogue.lines[0];
  const document = analyzeDocumentNapi(text);
  const after = document.dialogue.lines[0];

  assert.equal(before.speaker, "raven");
  assert.equal(after.speaker, "lina_voss");
  assert.deepEqual(after.spokenSpans, before.spokenSpans);
  assert.equal(text.slice(...after.spokenSpans[0]), "“I carried the box,”");
  assert.equal(text.slice(...after.tagSpan), "said Raven");
  const carried = document.propositions.find((p) => text.slice(...p.predicate) === "carried");
  assert.equal(carried.speaker, "lina_voss");
  assert.equal(carried.arguments.find((a) => text.slice(...a.span) === "I").entity, "lina_voss");
});

test("a completed question and report preserves the separate reply span", () => {
  const text = "“May I come in?” asked Nora. “Please do!”";
  assert.deepEqual(
    analyzeDocumentNapi(text).dialogue.lines.map((line) => text.slice(...line.span)),
    ["“May I come in?”", "“Please do!”"]
  );
});

test("document reconstruction preserves the UTF-16 spans of interrupted dialogue", () => {
  const text = "🦊 The gate swung shut. “Résumé,” Éva said--“à demain.”";
  const { dialogue } = analyzeDocumentNapi(text);
  assert.equal(dialogue.lines.length, 1);
  const [line] = dialogue.lines;
  assert.equal(line.speaker, "éva");
  assert.deepEqual(line.spokenSpans.map((span) => text.slice(...span)), ["“Résumé,”", "“à demain.”"]);
  assert.equal(text.slice(...line.tagSpan), "Éva said");
});
