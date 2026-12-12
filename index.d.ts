import type {
  NapiChapterFactOccurrence,
  NapiCharacterProfile,
  NapiDocumentAnalysis,
  NapiOptions,
  NapiSeriesAggregate,
} from './native.js'
import type { SpeakerAnalysis } from './bindings/SpeakerAnalysis'

export {
  analyzeAsyncNapi,
  analyzeDocumentNapi,
  analyzeDocumentWithSyntaxNapi,
  analyzeNapi,
  extractAggregatesNapi,
  extractCandidateTriplesNapi,
  findConflictsNapi,
} from './native.js'

export type { SpeakerAnalysis } from './bindings/SpeakerAnalysis'
export type { SpeakerCharacter } from './bindings/SpeakerCharacter'
export type { SpeakerQuote } from './bindings/SpeakerQuote'

export type {
  NapiAggregateTriple,
  NapiAnalysis,
  NapiAttributeEvidence,
  NapiCastMember,
  NapiChapterFactOccurrence,
  NapiChapterSpan,
  NapiCharacterMention,
  NapiCharacterProfile,
  NapiConflict,
  NapiDialogue,
  NapiDialogueLine,
  NapiDialogueResponse,
  NapiDocumentAnalysis,
  NapiEventCandidate,
  NapiFactOccurrence,
  NapiFamilyLink,
  NapiKnowledgeFact,
  NapiLockEvidence,
  NapiOptions,
  NapiProposition,
  NapiPropositionArgument,
  NapiPropositionLink,
  NapiPropositionQualifier,
  NapiRejection,
  NapiSeriesAggregate,
  NapiSyntaxToken,
  NapiTransferEvidence,
  NapiTripleCandidate,
} from './native.js'

export declare class NarrativeSeries {
  #private
  constructor(opts?: NapiOptions | null)
  updateChapter(book: number, chapter: number, revision: number, text: string): boolean
  removeChapter(book: number, chapter: number): boolean
  chapter(book: number, chapter: number): NapiDocumentAnalysis | null
  aggregates(): NapiSeriesAggregate[]
  relationshipHistory(person: string, other: string): NapiChapterFactOccurrence[]
  characters(): NapiCharacterProfile[]
}

/**
 * A verified speaker model. Offsets in the analysis are UTF-16 code units into the analysed
 * text, so `text.slice(quote.start, quote.end)` is the quotation. Failures throw an Error whose
 * message is the model's stable failure code. The default build has no speaker model: load and
 * fromBytes throw there (build with `npm run build:model`). This surface does not depend on the
 * speaker functions in native.d.ts, which is generated from the default (lean) build and so omits them.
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
