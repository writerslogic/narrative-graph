import binding = require('narrative-graph')

const opts: binding.NapiOptions = { aliases: { Nora: 'nora' } }
const document: binding.NapiDocumentAnalysis = binding.analyzeDocumentNapi('Nora waved.', opts)
void document

const speakers: binding.SpeakerAnalysis = binding.SpeakerModel.load('unused').analyzeSpeakers('x')
const quote: binding.SpeakerQuote | undefined = speakers.quotes[0]
const speaker: number | null | undefined = quote?.speaker
const character: binding.SpeakerCharacter | undefined = speakers.characters[0]
const mention: [number, number] | undefined = character?.mentions[0]
void [speaker, mention]
