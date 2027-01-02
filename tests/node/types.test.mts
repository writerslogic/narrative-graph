import binding, {
  analyzeDocumentNapi,
  analyzeSceneNapi,
  type NapiSceneRead,
  analyzeNamesAndDialogueNapi,
  analyzeNamesAndSpeechNapi,
  analyzeDocumentWithSyntaxNapi,
  extractCandidateTriplesNapi,
  readDocument,
  NarrativeSeries,
  DialogueModel,
  SpeakerModel,
  speakerAnswers,
  speakerQuestions,
  tagPartsOfSpeech,
  tagWithoutFeatures,
  type NapiResolvedSpeaker,
  type NapiSpeakerQuestion,
  type SpeakerAnalysis,
  type SpeakerCharacter,
  type SpeakerQuote,
  type NapiOptions,
  type NapiNamesDialogueAnalysis,
  type NapiNamesAndSpeech,
  type NapiDialogueResponse,
  type NapiDocumentAnalysis,
  type NapiPosSpan,
  type NapiPossibleSpeaker,
  type NapiPosTagging,
  type NapiPropositionQualifier,
  type NapiProposition,
  type NapiPropositionArgument,
  type NapiPropositionLink,
  type NapiResolvedEvidence,
  type NapiSeriesDelta,
  type NapiSyntaxToken,
  type NapiTripleCandidate,
  type PosQuality,
  type Upos,
} from 'narrative-graph'

const defaultExport: typeof analyzeDocumentNapi = binding.analyzeDocumentNapi
void defaultExport

const bare: NapiTripleCandidate[] = extractCandidateTriplesNapi('Elena is Marco\'s sister.')
void bare

const opts: NapiOptions = {
  aliases: { Marco: 'marco_reyes' },
  minConfidence: 0.5,
  ontology: { mentors: 'mentorship' },
  language: 'english',
}
const withOpts: NapiTripleCandidate[] = extractCandidateTriplesNapi('Marco mentors Dev.', opts)
void withOpts

extractCandidateTriplesNapi('text', undefined)
extractCandidateTriplesNapi('text', null)

const [candidate] = bare
if (candidate) {
  const subject: string = candidate.subject
  const relation: string = candidate.relation
  const object: string = candidate.object
  const confidence: number = candidate.confidence
  const span: number[] = candidate.span
  const rule: string = candidate.rule
  void [subject, relation, object, confidence, span, rule]
}

// @ts-expect-error text is required, not optional.
extractCandidateTriplesNapi()

// @ts-expect-error minConfidence must be a number, not a string.
const badOpts: NapiOptions = { minConfidence: 'high' }
void badOpts

const document = analyzeDocumentNapi('Cass met Nora.')
const namesDialogue: NapiNamesDialogueAnalysis = analyzeNamesAndDialogueNapi('Cass met Nora.')
const narrowedLines: typeof document.dialogue.lines = namesDialogue.dialogue.lines
void narrowedLines
const ranges: NapiNamesAndSpeech = analyzeNamesAndSpeechNapi('Cass met Nora.', opts, { narrator: 'cass' })
const names: [number, number][] = ranges.names
const spoken: [number, number][] = ranges.spoken
void [names, spoken]
// @ts-expect-error The compact result contains only ranges.
void ranges.dialogue
const syntax: NapiSyntaxToken[] = [{ span: [5, 8], head: 0, kind: 'verb', dependency: 'root' }]
const decoded: typeof document = analyzeDocumentWithSyntaxNapi('Cass met Nora.', syntax, undefined, { narrator: 'cass' })
void decoded
const confidence: number | undefined = document.timeline[0]?.calibratedConfidence
const unattributed: number = document.dialogue.unattributed
const speakerChance: number | undefined = document.dialogue.lines[0]?.confidence
const listenerChance: number | undefined = document.dialogue.lines[0]?.listenerConfidence
const installed: DialogueModel | null = DialogueModel.installed()
const reading: Promise<NapiDocumentAnalysis> = readDocument('Cass met Nora.', { language: 'english' })
void [installed, reading]
const possibleSpeakers: NapiPossibleSpeaker[] | undefined = document.dialogue.lines[0]?.possibleSpeakers
const pronounChance: number | undefined = document.mentions[0]?.confidence
const question: NapiSpeakerQuestion | undefined = speakerQuestions('Cass met Nora.', opts, 0.85)[0]
const answers: NapiResolvedSpeaker[] = question ? speakerAnswers(question, '{"1":"A"}', 0.6) : []
void [speakerChance, listenerChance, possibleSpeakers, pronounChance, answers]
const speaker: string | undefined = document.dialogue.lines[0]?.speaker
const spokenSpans: number[][] | undefined = document.dialogue.lines[0]?.spokenSpans
const tagSpan: number[] | undefined | null = document.dialogue.lines[0]?.tagSpan
const lockState: string | undefined = document.locks[0]?.state
const receiver: string | undefined = document.transfers[0]?.receiver
const value: string | undefined = document.attributes[0]?.value
const proposition: NapiProposition | undefined = document.propositions[0]
const predicate: [number, number] | undefined = proposition?.predicate
const argument: NapiPropositionArgument | undefined = proposition?.arguments[0]
const link: NapiPropositionLink | undefined = document.propositionLinks[0]
const cause: NapiPropositionLink['kind'] = 'cause'
const prevents: NapiPropositionLink['kind'] = 'prevents'
const qualifier: NapiPropositionQualifier | undefined = proposition?.qualifiers[0]
const response: NapiDialogueResponse | undefined = document.dialogue.responses[0]
const cue: [number, number] | undefined = qualifier?.cue
const replacement: [number, number] | undefined = response?.replacement
void [cue, replacement, prevents]
const cast: NapiOptions = { cast: [{ id: 'nora', aliases: ['Nora'] }], separate: [['Dev', 'Nora']] }
void [tagSpan, lockState, receiver, value, predicate, argument, link, cause, cast]
const series = new NarrativeSeries(opts)
const updated: boolean = series.updateChapter(1, 1, 1, 'Cass met Nora.')
const span: number[] | undefined = series.aggregates()[0]?.spans[0]?.span
const historySpan: number[] | undefined = series.relationshipHistory('cass', 'nora')[0]?.fact.candidate.span
void [confidence, unattributed, speaker, spokenSpans, updated, span, historySpan]
const evidence: NapiResolvedEvidence = {
  narrator: 'cass',
  mentions: [{ span: [0, 4], name: 'Cass', confidence: 0.9 }],
  speakers: [{ quote: [0, 4], speaker: 'Nora', confidence: 0.9 }],
}
const resolved = analyzeDocumentNapi('Cass met Nora.', { selection: 'high_precision' }, evidence)
const fact = resolved.timeline[0]
const claim: 'asserted' | 'reported' | 'embedded' | 'hypothetical' | 'counterfactual' | 'question' | 'directive' | undefined =
  fact?.factuality
const mentionKind: 'name' | 'pronoun' | 'description' | undefined = fact?.evidence?.subject.kind
const delta: NapiSeriesDelta = series.refreshChapters([{ book: 1, chapter: 2, text: '', evidence }], 2)
const reported: boolean | undefined = delta.added[0]?.reported
void [claim, mentionKind, reported]
// @ts-expect-error an unknown selection is rejected
const unknownSelection: NapiOptions = { selection: 'everything' }
void unknownSelection

const analysis: SpeakerAnalysis = SpeakerModel.load('unused').analyzeSpeakers('x')
const firstQuote: SpeakerQuote | undefined = analysis.quotes[0]
const firstCharacter: SpeakerCharacter | undefined = analysis.characters[0]
const chosen: number | null | undefined = firstQuote?.speaker
void [firstCharacter, chosen]

const reader = DialogueModel.load('unused')
const modelled: NapiDocumentAnalysis = reader.analyzeDocument('x', { language: 'english' }, evidence)
const later: Promise<NapiDocumentAnalysis> = reader.analyzeDocumentAsync('x')
void [modelled, later]

const tagging: NapiPosTagging = tagPartsOfSpeech('Zoë ran.', 'en')
const withoutFeatures: NapiPosTagging = tagWithoutFeatures('Zoë ran.', 'en')
void withoutFeatures
const quality: PosQuality | undefined = tagging.quality
const posSpan: NapiPosSpan | undefined = tagging.spans[0]
const upos: Upos | undefined = posSpan?.upos
const symbol: Upos = 'SYM'
void [quality, upos, symbol, posSpan?.feats]
// @ts-expect-error UPOS tags are the uppercase UD names.
const lowerTag: Upos = 'noun'
void lowerTag

const scene: Promise<NapiSceneRead> = analyzeSceneNapi('Nora entered.')
void scene
