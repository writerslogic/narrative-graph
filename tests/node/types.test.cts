import binding = require('narrative-graph')

const opts: binding.NapiOptions = { aliases: { Nora: 'nora' } }
const document: binding.NapiDocumentAnalysis = binding.analyzeDocumentNapi('Nora waved.', opts)
void document
