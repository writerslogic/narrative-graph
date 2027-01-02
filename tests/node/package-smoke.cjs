'use strict'

const assert = require('node:assert/strict')
const { existsSync } = require('node:fs')
const { dirname, join } = require('node:path')
const test = require('node:test')

delete process.env.NAPI_RS_NATIVE_LIBRARY_PATH
delete process.env.NARRATIVE_GRAPH_MODEL

test('installed package selects its bundled addon and exposes the same CJS and ESM API', async () => {
  const cjs = require('narrative-graph')
  const esm = await import('narrative-graph')
  const addon = join(dirname(require.resolve('narrative-graph')), process.env.EXPECTED_ADDON)
  assert.ok(require.cache[addon], `expected to load ${addon}`)
  assert.equal(esm.default, cjs)
  assert.deepEqual(Object.keys(esm).filter((name) => name !== 'default').sort(), Object.keys(cjs).sort())

  const text = "😀. Elena is Marco's sister."
  const document = esm.analyzeDocumentNapi(text)
  assert.deepEqual(await cjs.analyzeAsyncNapi(text), document.analysis)
  const [relation] = document.analysis.candidates
  assert.equal(relation.relation, 'sister_of')
  assert.equal(text.slice(...relation.span), "Elena is Marco's sister")

  const read = await esm.analyzeSceneNapi(text)
  assert.deepEqual(read.document, document)
  assert.deepEqual(read.sections, [[0,text.length]])
  assert.deepEqual(read.gaps, [])

  const compact = esm.analyzeNamesAndSpeechNapi(text)
  assert.deepEqual(compact.names, document.mentions.filter((m) => m.kind === 'name').map((m) => m.span))
  assert.deepEqual(compact.spoken, [])
  const tags = cjs.tagWithoutFeatures(text, 'en')
  assert.equal(tags.status, 'tagged')
  assert.ok(tags.spans.length > 0 && tags.spans.every((s) => s.feats === ''))

  const series = new cjs.NarrativeSeries()
  assert.equal(series.updateChapter(1, 1, 1, text), true)
  assert.deepEqual(series.chapter(1, 1), document)

  const prose = '🦊. Nora sealed the jar because water leaked.'
  const { propositions, propositionLinks } = esm.analyzeDocumentNapi(prose)
  const link = propositionLinks.find(({ kind }) => kind === 'cause')
  assert.ok(link)
  assert.equal(prose.slice(...link.from), 'leaked')
  assert.equal(prose.slice(...link.to), 'sealed')
  assert.ok(propositions.some(({ predicate }) => prose.slice(...predicate) === 'sealed'))

  const state = '😀. The valve changed from closed to open at dawn.'
  const change = cjs.analyzeDocumentNapi(state).propositions.find(({ kind }) => kind === 'state_change')
  assert.ok(change)
  const evidence = Object.fromEntries(change.arguments.map(({ role, span }) => [role, state.slice(...span)]))
  assert.equal(evidence.source, 'closed')
  assert.equal(evidence.state, 'open')
  assert.equal(evidence.time, 'at dawn')
})

const packed = join(dirname(require.resolve('narrative-graph')), 'dialogue-model')
test('installed package reads with the dialogue model packed into it', { skip: !existsSync(packed) }, async () => {
  const { DialogueModel, readDocument } = require('narrative-graph')
  const text = '“It is late,” said Nora.\n\nTom looked up. “Is it?”\n'
  const document = await readDocument(text)
  assert.deepEqual(document.dialogue.lines.map(({ speaker }) => speaker), ['nora', 'tom'])
  assert.deepEqual(DialogueModel.installed().analyzeDocument(text), document)
})
