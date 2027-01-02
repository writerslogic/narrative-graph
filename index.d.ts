import type {
  NapiChapterFactOccurrence,
  NapiChapterInput,
  NapiCharacterProfile,
  NapiDocumentAnalysis,
  NapiNamesDialogueAnalysis,
  NapiOptions,
  NapiResolvedEvidence,
  NapiSeriesAggregate,
  NapiSeriesDelta,
} from './native.js'
import type { SpeakerAnalysis } from './bindings/SpeakerAnalysis'

export {
  analyzeAsyncNapi,
  analyzeDocumentNapi,
  analyzeSceneNapi,
  analyzeDocumentAsyncNapi,
  analyzeReaderDialogueNapi,
  readerQuestionsNapi,
  analyzeNamesAndDialogueNapi,
  analyzeNamesAndSpeechNapi,
  analyzeDocumentWithSyntaxNapi,
  analyzeNapi,
  extractAggregatesNapi,
  extractCandidateTriplesNapi,
  findConflictsNapi,
  speakerAnswers,
  speakerQuestions,
  tagPartsOfSpeech,
  tagWithoutFeatures,
} from './native.js'

export type { SpeakerAnalysis } from './bindings/SpeakerAnalysis'
export type { SpeakerCharacter } from './bindings/SpeakerCharacter'
export type { SpeakerQuote } from './bindings/SpeakerQuote'
export type { Upos } from './bindings/Upos'
export type { PosQuality } from './bindings/PosQuality'
export type { VoiceEvidence } from './bindings/VoiceEvidence.js'
export type { VoiceMode } from './bindings/VoiceMode.js'
export type { VoiceResolution } from './bindings/VoiceResolution.js'
export type { VoiceRole } from './bindings/VoiceRole.js'
export type { VoiceRoleKind } from './bindings/VoiceRoleKind.js'
/** Rust JSON and WASM use half-open UTF-8 byte ranges. Native JS calls use UTF-16. */
export type { Extraction as Utf8Extraction } from './bindings/Extraction.js'
export type { SupportedAddress as Utf8SupportedAddress } from './bindings/SupportedAddress.js'
export type DocumentAnalysis = NapiDocumentAnalysis

export type {
  NapiAddressTerm,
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
  NapiCharacterTrait,
  NapiConflict,
  NapiDialogue,
  NapiDialogueLine,
  NapiDialogueResponse,
  NapiDocumentAnalysis,
  NapiEventCandidate,
  NapiFactEvidence,
  NapiFactOccurrence,
  NapiFamilyLink,
  NapiFeeling,
  NapiKnowledgeChange,
  NapiKnowledgeFact,
  NapiLockEvidence,
  NapiMentionEvidence,
  NapiMovement,
  NapiNamesAndSpeech,
  NapiNamesDialogueAnalysis,
  NapiOptions,
  NapiPossession,
  NapiPossibleSpeaker,
  NapiPosSpan,
  NapiReaderAnswer,
  NapiReaderAttribution,
  NapiReaderChoice,
  NapiReaderDialogue,
  NapiReaderEvidence,
  NapiReaderIdentity,
  NapiReaderQuestion,
  NapiReaderQuote,
  NapiPosTagging,
  NapiPresence,
  NapiProposition,
  NapiPropositionArgument,
  NapiPropositionLink,
  NapiPropositionQualifier,
  NapiRejection,
  NapiResolvedAddressee,
  NapiResolvedEvidence,
  NapiResolvedMention,
  NapiResolvedSpeaker,
  NapiScene,
  NapiSceneRead,
  NapiRangeGap,
  NapiSupportedAddress,
  NapiTurnObservation,
  NapiSeriesAggregate,
  NapiSeriesDelta,
  NapiSpeakerQuestion,
  NapiStory,
  NapiSyntaxToken,
  NapiThought,
  NapiTransferEvidence,
  NapiTripleCandidate,
  NapiTurnEvidence,
  NapiUntruth,
} from './native.js'

export declare class NarrativeSeries {
  #private
  constructor(opts?: NapiOptions | null)
  updateChapter(book: number, chapter: number, revision: number, text: string): boolean
  refreshChapters(chapters: NapiChapterInput[], workers?: number | null): NapiSeriesDelta
  removeChapter(book: number, chapter: number): boolean
  chapter(book: number, chapter: number): NapiDocumentAnalysis | null
  aggregates(): NapiSeriesAggregate[]
  relationshipHistory(person: string, other: string): NapiChapterFactOccurrence[]
  characters(): NapiCharacterProfile[]
}

/** Errors carry the model's stable failure code. A lean build has no model runtime and throws. */
export declare class DialogueModel {
  #private
  private constructor()
  static load(directory: string): DialogueModel
  static fromBytes(manifest: Uint8Array, model: Uint8Array, tokenizer: Uint8Array): DialogueModel
  /** The folder in NARRATIVE_GRAPH_MODEL (`off` for none), this package's, or the user's; null without one. */
  static installed(): DialogueModel | null
  /** Blocks the event loop, for seconds on a long chapter. */
  analyzeDocument(text: string, opts?: NapiOptions | null, evidence?: NapiResolvedEvidence | null): NapiDocumentAnalysis
  analyzeDocumentAsync(text: string, opts?: NapiOptions | null, evidence?: NapiResolvedEvidence | null): Promise<NapiDocumentAnalysis>
}

/** Uses the installed dialogue model for English text, and Graph alone otherwise. */
export declare function readDocument(text: string, opts?: NapiOptions | null, evidence?: NapiResolvedEvidence | null): Promise<NapiDocumentAnalysis>

/** Errors carry the model's stable failure code. A lean build has no model runtime and throws. */
export declare class SpeakerModel {
  #private
  private constructor()
  static load(directory: string): SpeakerModel
  static fromBytes(manifest: Uint8Array, model: Uint8Array, tokenizer: Uint8Array): SpeakerModel
  analyzeSpeakers(text: string): SpeakerAnalysis
}
