'use strict'

const binding = require('./native.js')

class NarrativeSeries {
  #handle

  constructor(opts) {
    this.#handle = binding.createSeries(opts)
  }

  updateChapter(book, chapter, revision, text) {
    return binding.updateSeriesChapter(this.#handle, book, chapter, revision, text)
  }

  refreshChapters(chapters, workers) {
    return binding.refreshSeriesChapters(this.#handle, chapters, workers)
  }

  removeChapter(book, chapter) {
    return binding.removeSeriesChapter(this.#handle, book, chapter)
  }

  chapter(book, chapter) {
    return binding.seriesChapter(this.#handle, book, chapter)
  }

  aggregates() {
    return binding.seriesAggregates(this.#handle)
  }

  relationshipHistory(person, other) {
    return binding.seriesRelationshipHistory(this.#handle, person, other)
  }

  characters() {
    return binding.seriesCharacters(this.#handle)
  }
}

class SpeakerModel {
  #handle

  constructor(handle) {
    this.#handle = handle
  }

  static load(directory) {
    requireModel('speaker')
    return new SpeakerModel(binding.loadSpeakerModel(directory))
  }

  static fromBytes(manifest, model, tokenizer) {
    requireModel('speaker')
    return new SpeakerModel(binding.speakerModelFromBytes(manifest, model, tokenizer))
  }

  analyzeSpeakers(text) {
    return JSON.parse(binding.analyzeSpeakersNapi(this.#handle, text))
  }
}

class DialogueModel {
  #handle

  constructor(handle) {
    this.#handle = handle
  }

  static load(directory) {
    requireModel('dialogue')
    return new DialogueModel(binding.loadDialogueModel(directory))
  }

  static installed() {
    requireModel('dialogue')
    const handle = binding.installedDialogueModel(__dirname)
    return handle ? new DialogueModel(handle) : null
  }

  static fromBytes(manifest, model, tokenizer) {
    requireModel('dialogue')
    return new DialogueModel(binding.dialogueModelFromBytes(manifest, model, tokenizer))
  }

  analyzeDocument(text, opts, evidence) {
    return binding.analyzeDocumentWithModelNapi(this.#handle, text, opts, evidence)
  }

  analyzeDocumentAsync(text, opts, evidence) {
    return binding.analyzeDocumentWithModelAsyncNapi(this.#handle, text, opts, evidence)
  }
}

function requireModel(kind) {
  if (typeof binding.loadSpeakerModel !== 'function') {
    throw new Error(
      `this build of narrative-graph has no ${kind} model; it was built without the ` +
        '`model` feature (`npm run build:lean`); rebuild with `npm run build`'
    )
  }
}

function readDocument(text, opts, evidence) {
  return typeof binding.readDocumentNapi === 'function'
    ? binding.readDocumentNapi(__dirname, text, opts, evidence)
    : binding.analyzeDocumentAsyncNapi(text, opts, evidence)
}

function missingPos() {
  throw new Error(
    'this build of narrative-graph has no part-of-speech tagger; it was built without the ' +
      '`pos` feature'
  )
}

module.exports.NarrativeSeries = NarrativeSeries
module.exports.DialogueModel = DialogueModel
module.exports.SpeakerModel = SpeakerModel
module.exports.readDocument = readDocument
module.exports.analyzeAsyncNapi = binding.analyzeAsyncNapi
module.exports.analyzeDocumentAsyncNapi = binding.analyzeDocumentAsyncNapi
module.exports.analyzeDocumentNapi = binding.analyzeDocumentNapi
module.exports.analyzeSceneNapi = binding.analyzeSceneNapi
module.exports.analyzeReaderDialogueNapi = binding.analyzeReaderDialogueNapi
module.exports.readerQuestionsNapi = binding.readerQuestionsNapi
module.exports.analyzeNamesAndDialogueNapi = binding.analyzeNamesAndDialogueNapi
module.exports.analyzeNamesAndSpeechNapi = binding.analyzeNamesAndSpeechNapi
module.exports.analyzeDocumentWithSyntaxNapi = binding.analyzeDocumentWithSyntaxNapi
module.exports.analyzeNapi = binding.analyzeNapi
module.exports.extractAggregatesNapi = binding.extractAggregatesNapi
module.exports.extractCandidateTriplesNapi = binding.extractCandidateTriplesNapi
module.exports.findConflictsNapi = binding.findConflictsNapi
module.exports.speakerAnswers = binding.speakerAnswers
module.exports.speakerQuestions = binding.speakerQuestions
module.exports.tagPartsOfSpeech = binding.tagPartsOfSpeech ?? missingPos
module.exports.tagWithoutFeatures = binding.tagWithoutFeatures ?? missingPos
