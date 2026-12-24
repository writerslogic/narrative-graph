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
    requireSpeakerModel()
    return new SpeakerModel(binding.loadSpeakerModel(directory))
  }

  static fromBytes(manifest, model, tokenizer) {
    requireSpeakerModel()
    return new SpeakerModel(binding.speakerModelFromBytes(manifest, model, tokenizer))
  }

  analyzeSpeakers(text) {
    return JSON.parse(binding.analyzeSpeakersNapi(this.#handle, text))
  }
}

function requireSpeakerModel() {
  if (typeof binding.loadSpeakerModel !== 'function') {
    throw new Error(
      'this build of narrative-graph has no speaker model; it was built without the ' +
        '`model` feature (`npm run build:lean`); rebuild with `npm run build`'
    )
  }
}

function tagPartsOfSpeech(text, language) {
  if (typeof binding.tagPartsOfSpeech !== 'function') {
    throw new Error(
      'this build of narrative-graph has no part-of-speech tagger; it was built without the ' +
        '`pos` feature'
    )
  }
  return binding.tagPartsOfSpeech(text, language)
}

module.exports.NarrativeSeries = NarrativeSeries
module.exports.SpeakerModel = SpeakerModel
module.exports.analyzeAsyncNapi = binding.analyzeAsyncNapi
module.exports.analyzeDocumentAsyncNapi = binding.analyzeDocumentAsyncNapi
module.exports.analyzeDocumentNapi = binding.analyzeDocumentNapi
module.exports.analyzeReaderDialogueNapi = binding.analyzeReaderDialogueNapi
module.exports.analyzeNamesAndDialogueNapi = binding.analyzeNamesAndDialogueNapi
module.exports.analyzeDocumentWithSyntaxNapi = binding.analyzeDocumentWithSyntaxNapi
module.exports.analyzeNapi = binding.analyzeNapi
module.exports.extractAggregatesNapi = binding.extractAggregatesNapi
module.exports.extractCandidateTriplesNapi = binding.extractCandidateTriplesNapi
module.exports.findConflictsNapi = binding.findConflictsNapi
module.exports.speakerAnswers = binding.speakerAnswers
module.exports.speakerQuestions = binding.speakerQuestions
module.exports.tagPartsOfSpeech = tagPartsOfSpeech
