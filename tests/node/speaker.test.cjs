'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const { SpeakerModel } = require('../../index.js')

const directory = process.env.NARRATIVE_GRAPH_SPEAKER_MODEL_DIR
const hasModel = typeof require('../../native.js').loadSpeakerModel === 'function'

test('speaker model attributes a quotation', { skip: !directory || !hasModel }, () => {
  const text =
    'Mira sat by the window. Tobias walked in and closed the door.\n\n' +
    '"Is the kettle on?" Mira asked.\n\n' +
    '"Not yet," said Tobias. "I only just arrived."\n'
  const model = SpeakerModel.load(directory)
  const analysis = model.analyzeSpeakers(text)
  assert.ok(analysis.windows >= 1)
  assert.ok(analysis.quotes.length >= 1)
  const quote = analysis.quotes[0]
  assert.equal(text.slice(quote.start, quote.end), '"Is the kettle on?"')
  assert.notEqual(quote.speaker, null)
  assert.ok(quote.probability > 0 && quote.probability <= 1)
  assert.equal(analysis.characters[quote.speaker].name, 'Mira')
})

test('lean build reports that the speaker model is unavailable', { skip: hasModel }, () => {
  assert.throws(() => SpeakerModel.load('/nonexistent/speaker-model'), /no speaker model.*npm run build:model/)
  assert.throws(
    () => SpeakerModel.fromBytes(new Uint8Array(), new Uint8Array(), new Uint8Array()),
    /no speaker model/
  )
})

test('speaker model reports a missing directory by failure code', { skip: !hasModel }, () => {
  assert.throws(() => SpeakerModel.load('/nonexistent/speaker-model'), /./)
})
