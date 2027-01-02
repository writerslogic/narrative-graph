import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const binding = require('./index.js')

export const extractCandidateTriplesNapi = binding.extractCandidateTriplesNapi
export const extractAggregatesNapi = binding.extractAggregatesNapi
export const findConflictsNapi = binding.findConflictsNapi
export const speakerAnswers = binding.speakerAnswers
export const speakerQuestions = binding.speakerQuestions
export const tagPartsOfSpeech = binding.tagPartsOfSpeech
export const tagWithoutFeatures = binding.tagWithoutFeatures
export const analyzeNapi = binding.analyzeNapi
export const analyzeAsyncNapi = binding.analyzeAsyncNapi
export const analyzeDocumentAsyncNapi = binding.analyzeDocumentAsyncNapi
export const analyzeDocumentNapi = binding.analyzeDocumentNapi
export const analyzeSceneNapi = binding.analyzeSceneNapi
export const analyzeReaderDialogueNapi = binding.analyzeReaderDialogueNapi
export const readerQuestionsNapi = binding.readerQuestionsNapi
export const analyzeNamesAndDialogueNapi = binding.analyzeNamesAndDialogueNapi
export const analyzeNamesAndSpeechNapi = binding.analyzeNamesAndSpeechNapi
export const analyzeDocumentWithSyntaxNapi = binding.analyzeDocumentWithSyntaxNapi
export const NarrativeSeries = binding.NarrativeSeries
export const DialogueModel = binding.DialogueModel
export const SpeakerModel = binding.SpeakerModel
export const readDocument = binding.readDocument
export default binding
