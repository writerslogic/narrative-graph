const assert = require("node:assert/strict");
const test = require("node:test");
const { analyzeDocumentNapi, speakerAnswers, speakerQuestions } = require("../..");

// The fox makes UTF-16 and UTF-8 offsets differ.
const text = [
  "🦊 Nora and Elena sat down with Marco by the fire.",
  "“The bridge is out,” said Marco.",
  "“Then we wait,” said Nora.",
  "“We cannot wait.”",
  "“Why not?”",
  "“The river is still rising.”",
].join("\n\n");

test("a question quotes its lines in UTF-16 units and its answers refine the reading", () => {
  const questions = speakerQuestions(text, undefined, 1);
  const asked = questions.flatMap((q) => q.lines.map((line) => [q, line])).filter(([, line]) => line.known == null);
  assert.ok(asked.length > 0);
  for (const [question, line] of asked) {
    assert.match(text.slice(...line.quote), /^“.*”$/u);
    assert.ok(question.passage[0] <= line.quote[0] && line.quote[1] <= question.passage[1]);
    assert.ok(question.prompt.includes(text.slice(...line.quote).slice(1, -1)));
  }

  const [question] = questions;
  const elena = question.people.findIndex((person) => person.id === "elena");
  assert.notEqual(elena, -1);
  const last = text.lastIndexOf("“");
  const at = question.lines.findIndex((line) => line.quote[0] === last);
  const reply = JSON.stringify({ [at + 1]: String.fromCharCode(65 + elena) });
  const speakers = speakerAnswers(question, reply, 0.99);
  assert.deepEqual(speakers.map((s) => [s.quote, s.speaker]), [[question.lines[at].quote, "elena"]]);

  const line = analyzeDocumentNapi(text, undefined, { speakers }).dialogue.lines.find((l) => l.span[0] === last);
  assert.equal(line.speaker, "elena");
  assert.ok(line.supplied && line.confidence > 0.5 && line.confidence <= 1);
});

test("a certainty or a trust outside 0 to 1 is refused", () => {
  assert.throws(() => speakerQuestions(text, undefined, 1.5));
  assert.throws(() => speakerAnswers(speakerQuestions(text, undefined, 1)[0], "{}", -0.1));
});
