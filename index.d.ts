import type {
  NapiChapterFactOccurrence,
  NapiChapterInput,
  NapiCharacterProfile,
  NapiDocumentAnalysis,
  NapiNamesDialogueAnalysis,
  NapiOptions,
  NapiSeriesAggregate,
  NapiSeriesDelta,
} from './native.js'
import type { SpeakerAnalysis } from './bindings/SpeakerAnalysis'

export {
  analyzeAsyncNapi,
  analyzeDocumentNapi,
  analyzeNamesAndDialogueNapi,
  analyzeDocumentWithSyntaxNapi,
  analyzeNapi,
  extractAggregatesNapi,
  extractCandidateTriplesNapi,
  findConflictsNapi,
  speakerAnswers,
  speakerQuestions,
  tagPartsOfSpeech,
} from './native.js'

export type { SpeakerAnalysis } from './bindings/SpeakerAnalysis'
export type { SpeakerCharacter } from './bindings/SpeakerCharacter'
export type { SpeakerQuote } from './bindings/SpeakerQuote'
export type { Upos } from './bindings/Upos'
export type { PosQuality } from './bindings/PosQuality'

export type {
  NapiAggregateTriple,
  NapiAnalysis,
  NapiAskedLine,
  NapiAskedPerson,
  NapiAttributeEvidence,
  NapiCastMember,
  NapiChapterFactOccurrence,
  NapiChapterInput,
  NapiChapterPosition,
  NapiChapterSpan,
  NapiCharacterMention,
  NapiCharacterProfile,
  NapiConflict,
  NapiDialogue,
  NapiDialogueLine,
  NapiDialogueResponse,
  NapiDocumentAnalysis,
  NapiNamesDialogueAnalysis,
  NapiEventCandidate,
  NapiFactEvidence,
  NapiFactOccurrence,
  NapiFamilyLink,
  NapiKnowledgeFact,
  NapiLockEvidence,
  NapiMentionEvidence,
  NapiOptions,
  NapiProposition,
  NapiPropositionArgument,
  NapiPropositionLink,
  NapiPropositionQualifier,
  NapiPosSpan,
  NapiPosTagging,
  NapiRejection,
  NapiResolvedEvidence,
  NapiResolvedMention,
  NapiResolvedSpeaker,
  NapiSeriesAggregate,
  NapiSeriesDelta,
  NapiSpeakerQuestion,
  NapiSyntaxToken,
  NapiTransferEvidence,
  NapiTripleCandidate,
} from './native.js'

export declare class NarrativeSeries {
  #private
  constructor(opts?: NapiOptions | null)
  updateChapter(book: number, chapter: number, revision: number, text: string): boolean
  /** Read chapters whose text or evidence changed, and report how the graph changed. */
  refreshChapters(chapters: NapiChapterInput[], workers?: number | null): NapiSeriesDelta
  removeChapter(book: number, chapter: number): boolean
  chapter(book: number, chapter: number): NapiDocumentAnalysis | null
  aggregates(): NapiSeriesAggregate[]
  relationshipHistory(person: string, other: string): NapiChapterFactOccurrence[]
  characters(): NapiCharacterProfile[]
}

/**
 * A verified speaker model. Offsets in the analysis are UTF-16 code units into the analysed
 * text, so `text.slice(quote.start, quote.end)` is the quotation. Failures throw an Error whose
 * message is the model's stable failure code. A lean build (`npm run build:lean`) has no speaker
 * model runtime: load and fromBytes throw there.
 */
export declare class SpeakerModel {
  #private
  private constructor()
  /** Reads manifest.json, model.onnx and tokenizer.json from an export directory. */
  static load(directory: string): SpeakerModel
  static fromBytes(manifest: Uint8Array, model: Uint8Array, tokenizer: Uint8Array): SpeakerModel
  /** Synchronous: it blocks the event loop for the duration of the model run. */
  analyzeSpeakers(text: string): SpeakerAnalysis
}
