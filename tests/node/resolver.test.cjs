const assert = require("node:assert/strict");
const test = require("node:test");
const { analyzeDocumentNapi } = require("../..");

test("document reconstruction preserves the UTF-16 spans of interrupted dialogue", () => {
  const text = "🦊 The gate swung shut. “Résumé,” Éva said--“à demain.”";
  const { dialogue } = analyzeDocumentNapi(text);
  assert.equal(dialogue.lines.length, 1);
  const [line] = dialogue.lines;
  assert.equal(line.speaker, "éva");
  assert.deepEqual(line.spokenSpans.map((span) => text.slice(...span)), ["“Résumé,”", "“à demain.”"]);
  assert.equal(text.slice(...line.tagSpan), "Éva said");
});
