import type {
  NapiChapterFactOccurrence,
  NapiChapterInput,
  NapiCharacterProfile,
  NapiDocumentAnalysis,
  NapiOptions,
  NapiSeriesAggregate,
  NapiSeriesDelta,
} from './native.js'

export {
  analyzeAsyncNapi,
  analyzeDocumentNapi,
  analyzeDocumentWithSyntaxNapi,
  analyzeNapi,
  extractAggregatesNapi,
  extractCandidateTriplesNapi,
  findConflictsNapi,
} from './native.js'

export type {
  NapiAggregateTriple,
  NapiAnalysis,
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
  NapiRejection,
  NapiResolvedEvidence,
  NapiResolvedMention,
  NapiResolvedSpeaker,
  NapiSeriesAggregate,
  NapiSeriesDelta,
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
