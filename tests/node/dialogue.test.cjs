'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const { createHash } = require('node:crypto')
const { DialogueModel, analyzeDocumentNapi } = require('../../index.js')

const hasModel = typeof require('../../native.js').loadDialogueModel === 'function'

// The hand-made graph of src/dialogue_model/tests.rs: a person scores 1 where the text names them
// by the quotation, and nobody scores as much as the best person.
const GRAPH = Buffer.from(
  'CAg6jwMKNgoDY3VlEgZwZW9wbGUiCVJlZHVjZU1heCoLCgRheGVzQAOgAQcqDwoIa2VlcGRpbXMYAKABAgo5CgZw' +
  'ZW9wbGUSBm5vYm9keSIJUmVkdWNlTWF4KgsKBGF4ZXNAAqABByoPCghrZWVwZGltcxgBoAECCi4KBnBlb3BsZQoG' +
  'bm9ib2R5EgdzcGVha2VyIgZDb25jYXQqCwoEYXhpcxgCoAECEgRzdHViWhYKA2lkcxIPCg0IBxIJCgIIAQoDCIAC' +
  'WhwKBXF1b3RlEhMKEQgHEg0KAggBCgMSAXEKAggCWhoKBG5hbWUSEgoQCAcSDAoCCAEKAggYCgIIAloeCgdtZW50' +
  'aW9uEhMKEQgHEg0KAggBCgMSAW0KAggCWhcKBGtpbmQSDwoNCAcSCQoCCAEKAxIBbVoZCgZsaW5rZWQSDwoNCAcS' +
  'CQoCCAEKAxIBbVoeCgNjdWUSFwoVCAESEQoCCAEKAxIBcQoCCBgKAggDYh4KB3NwZWFrZXISEwoRCAESDQoCCAEK' +
  'AxIBcQoCCBlCAhAN',
  'base64'
)
const TOKENIZER = Buffer.from(
  JSON.stringify({
    version: '1.0',
    truncation: null,
    padding: null,
    added_tokens: [],
    normalizer: null,
    pre_tokenizer: { type: 'Whitespace' },
    post_processor: null,
    decoder: null,
    model: { type: 'WordLevel', vocab: { '[UNK]': 0 }, unk_token: '[UNK]' },
  })
)

function manifest(nobody) {
  const digest = (bytes) => createHash('sha256').update(bytes).digest('hex')
  return Buffer.from(
    JSON.stringify({
      schemaVersion: 1,
      kind: 'dialogue_model',
      profile: 'dialogue_model_v1',
      modelSha256: digest(GRAPH),
      tokenizerSha256: digest(TOKENIZER),
      maxTokens: 256,
      stride: 64,
      rosterSlots: 24,
      paddingTokenId: 50283,
      inputs: ['ids', 'quote', 'name', 'mention', 'kind', 'linked', 'cue'],
      weights: { model: 0, graph: 1, nobody },
      threshold: 0,
    })
  )
}

const text =
  '😀 Mira sat by the window. Tobias walked in and closed the door.\n\n' +
  '“Is the kettle on?” Mira asked.\n\n“Not yet,” said Tobias. “I only just arrived.”\n'
const speakers = (document) => document.dialogue.lines.map((line) => line.speaker ?? null)

test('a dialogue model decides who speaks', { skip: !hasModel }, async () => {
  const own = analyzeDocumentNapi(text)
  assert.deepEqual(speakers(own), ['mira', 'tobias'])
  const agreeing = DialogueModel.fromBytes(manifest(-100), GRAPH, TOKENIZER)
  const document = agreeing.analyzeDocument(text)
  assert.deepEqual(speakers(document), ['mira', 'tobias'])
  assert.equal(text.slice(...document.dialogue.lines[0].spokenSpans[0]), '“Is the kettle on?”')
  assert.deepEqual(await agreeing.analyzeDocumentAsync(text), document)
  const silent = DialogueModel.fromBytes(manifest(100), GRAPH, TOKENIZER)
  assert.deepEqual(speakers(silent.analyzeDocument(text)), [null, null])
})

test('a dialogue model reports a missing directory and foreign files by failure code', { skip: !hasModel }, () => {
  assert.throws(() => DialogueModel.load('/nonexistent/dialogue-model'), /./)
  assert.throws(
    () => DialogueModel.fromBytes(manifest(0), GRAPH, Buffer.from('{}')),
    /dialogue_tokenizer_digest/
  )
})

test('lean build reports that the dialogue model is unavailable', { skip: hasModel }, () => {
  assert.throws(() => DialogueModel.load('/nonexistent/dialogue-model'), /no dialogue model.*npm run build`/)
})
