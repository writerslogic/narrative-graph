'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const {
  extractAggregatesNapi,
  extractCandidateTriplesNapi,
  findConflictsNapi,
  analyzeNapi,
  analyzeAsyncNapi,
  NarrativeSeries,
} = require('../../index.js')

test('document analysis exposes profiles, calibrated facts, and positioned events', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const text = '😀. Mr. Hale waved. He met Nora. Mr. Hale went to Paris. Mr. Hale learned that Nora left.'
  const result = analyzeDocumentNapi(text)
  const hale = result.characters.find((person) => person.id === 'mr_hale')
  assert.equal(hale.gender, 'masculine')
  assert.deepEqual(hale.aliases, ['Mr. Hale'])
  const match = result.timeline.find((fact) => fact.candidate.relation === 'meets')
  assert.equal(match.candidate.subject, hale.id)
  assert.ok(match.calibratedConfidence > 0 && match.calibratedConfidence < 1)
  assert.equal(text.slice(...match.candidate.span), 'He met Nora')
  const [journey] = result.events
  assert.equal(journey.kind, 'journey')
  assert.equal(journey.location, 'paris')
  assert.equal(text.slice(...journey.span), 'Mr. Hale went to Paris')
  assert.equal(text.slice(...journey.trigger), 'went to')
  const he = result.mentions.find((mention) => mention.kind === 'pronoun')
  assert.equal(text.slice(...he.span), 'He')
  assert.equal(he.id, hale.id)
  const [learned] = result.knowledge
  assert.equal(learned.topic, 'nora')
  assert.equal(text.slice(...learned.content), 'Nora left')
})

test('reader dialogue retains confident attribution and validates UTF-16 source quotes', async () => {
  const { analyzeReaderDialogueNapi } = await import('../../index.mjs')
  const text = '😀 Mara said, “Wait.”\n\nÉva left.'
  const reader = {
    identities: [{ id: 'eva', aliases: ['Éva'] }],
    quotes: ['Wait.', 'Éva'].map((quote) => {
      const start = text.indexOf(quote)
      return { span: [start, start + quote.length], quote, speaker: 'eva' }
    }),
  }
  const result = await analyzeReaderDialogueNapi(text, reader)
  assert.deepEqual(result.lines.map((line) => [
    text.slice(...line.span), line.source, line.speaker,
  ]), [['Wait.', 'graph', 'g:mara'], ['Éva', 'reader', 'r:eva']])
  assert.equal(text.slice(...result.lines[0].reportingSubject), 'Mara')
  assert.equal(text.slice(...result.lines[0].speakerMention), 'Mara')
  assert.equal(result.lines[1].reportingSubject, undefined)
  assert.equal(result.lines[1].speakerMention, undefined)
  const mara = { ...reader, identities: [{ id: 'eva', aliases: ['Mara', 'Éva'] }] }
  const shared = await analyzeReaderDialogueNapi(text, mara)
  assert.deepEqual(shared.lines.map((line) => line.speaker), ['g:mara', 'g:mara'])
  assert.deepEqual(shared.identities.map((person) => person.id), ['g:mara'])
  const separate = await analyzeReaderDialogueNapi(text, mara, { separate: [['Mara', 'Éva']] })
  assert.deepEqual(separate.lines.map((line) => line.speaker), ['g:mara', 'r:eva'])
  await assert.rejects(async () => analyzeReaderDialogueNapi(text, {
    ...reader,
    quotes: [{ ...reader.quotes[0], span: [1, 2] }],
  }), /reader quote is outside/i)
})

test('reader questions cover the disputed lines and their answers settle them', async () => {
  const { analyzeReaderDialogueNapi, readerQuestionsNapi } = await import('../../index.mjs')
  const text = '😀 Mara met Tom. “Wait,” said Mara.\n\n“Why?”\n\n“It rains.”\n\n“Then stay.”'
  const quotes = ['“Wait,”', '“Why?”', '“It rains.”', '“Then stay.”'].map((quote) => {
    const start = text.indexOf(quote)
    return { span: [start, start + quote.length], quote, speaker: 'x' }
  })
  const reader = { identities: [{ id: 'x', aliases: ['the stranger'] }], quotes }
  const questions = await readerQuestionsNapi(text, reader)
  const lines = questions.flatMap((question) => question.lines)
  assert.ok(lines.length > 0)
  for (const line of lines) {
    assert.ok(quotes.some(({ span }) => span[0] === line.span[0] && span[1] === line.span[1]))
    assert.equal(line.reader, 'the stranger')
    assert.ok(questions[0].prompts[0].includes(`[${line.number}]${text.slice(...line.span)}`))
  }
  const settled = async (graphOverReader) => {
    const answers = lines.map(({ span }) => ({ span, graphOverReader }))
    const result = await analyzeReaderDialogueNapi(text, { ...reader, answers })
    return result.lines
      .filter((line) => lines.some(({ span }) => span[0] === line.span[0]))
      .map((line) => line.source)
  }
  assert.deepEqual(await settled(15), lines.map(() => 'graph'))
  assert.deepEqual(await settled(-15), lines.map(() => 'reader'))
  await assert.rejects(async () => readerQuestionsNapi(text, {
    ...reader,
    answers: [{ span: [1, 2], graphOverReader: 1 }],
  }), /reader answer/i)
})

test('names and dialogue mode preserves linked mentions and spoken spans', async () => {
  const { analyzeDocumentNapi, analyzeNamesAndDialogueNapi } = await import('../../index.mjs')
  const text = '😀 Nora asked, “Where do you work?” Dev answered, “At the Archive.”'
  const full = analyzeDocumentNapi(text)
  const focused = analyzeNamesAndDialogueNapi(text)
  assert.deepEqual(focused.mentions, full.mentions)
  assert.deepEqual(focused.dialogue.lines, full.dialogue.lines)
  assert.equal(focused.dialogue.unattributed, full.dialogue.unattributed)
  assert.deepEqual(focused.dialogue.responses, [])
  assert.deepEqual(Object.keys(focused).sort(), ['dialogue', 'mentions'])
})

test('name and speech ranges omit pronouns and interleaved tags in UTF-16', async () => {
  const { analyzeNamesAndSpeechNapi } = require('../../index.js')
  const { analyzeNamesAndDialogueNapi, analyzeNamesAndSpeechNapi: esmRead } = await import('../../index.mjs')
  const text = '😀. Mr. Hale waved. He met Nora. “Dev, hurry,” said Nora, “or we’ll miss it.”'
  const { mentions, dialogue } = analyzeNamesAndDialogueNapi(text)
  assert.ok(mentions.some(({ kind }) => kind === 'pronoun'))
  const ranges = analyzeNamesAndSpeechNapi(text)
  assert.deepEqual(ranges, {
    names: mentions.filter(({ kind }) => kind === 'name').map(({ span }) => span),
    spoken: dialogue.lines.flatMap(({ spokenSpans }) => spokenSpans),
  })
  const slice = (span) => text.slice(...span)
  assert.ok(ranges.names.map(slice).includes('Nora'))
  assert.deepEqual(ranges.spoken.map(slice), ['“Dev, hurry,”', '“or we’ll miss it.”'])
  assert.deepEqual(esmRead(text), ranges)
  assert.throws(() => esmRead(text, { selection: 'all' }), /Unknown selection/)
  const mentionsInsideEmoji = [{ span: [1, 2], name: 'Nora', confidence: 1 }]
  assert.throws(() => esmRead(text, undefined, { mentions: mentionsInsideEmoji }), /Invalid evidence span/)
})

test('series replacement keeps stable IDs and chapter-relative UTF-16 spans', () => {
  const series = new NarrativeSeries({ aliases: { 'Mr Hale': 'hale', 'Arthur Hale': 'hale' } })
  const text = '😀. Mr. Hale met Nora.'
  assert.equal(series.updateChapter(1, 1, 1, text), true)
  assert.equal(series.updateChapter(1, 1, 1, text), false)
  assert.equal(series.updateChapter(2, 1, 1, 'Arthur Hale met Nora.'), true)
  const [found] = series.aggregates()
  assert.equal(found.subject, 'hale')
  assert.deepEqual(found.spans.map(({ book }) => book), [1, 2])
  assert.equal(text.slice(...found.spans[0].span), 'Mr. Hale met Nora')
  assert.equal(series.chapter(1, 1).analysis.candidates[0].subject, 'hale')
  assert.equal(series.updateChapter(1, 1, 2, 'Mr. Hale married Nora.'), true)
  assert.equal(series.aggregates().length, 2)
  assert.equal(series.removeChapter(2, 1), true)
  assert.equal(series.aggregates()[0].relation, 'spouse_of')
  assert.throws(() => series.updateChapter(-1, 1, 1, text), /book must be an integer/)
  assert.throws(() => series.updateChapter(1, 1, 2 ** 53, text), /revision must be an integer/)
})

test('chapter views retain each dialogue span and relationship changes', () => {
  const series = new NarrativeSeries()
  const first = '🦊. Nora was engaged to Dev. “Dev, hurry,” said Nora, “or we’ll miss it.”'
  const second = '😀. Dev married Nora. “I’m home,” said Dev.'
  series.updateChapter(2, 1, 1, second)
  series.updateChapter(1, 1, 1, first)
  const firstDialogue = series.chapter(1, 1).dialogue
  const [line] = firstDialogue.lines
  assert.equal(line.speaker, 'nora')
  assert.equal(line.listener, 'dev')
  assert.deepEqual(line.spokenSpans.map((span) => first.slice(...span)), ['“Dev, hurry,”', '“or we’ll miss it.”'])
  assert.equal(firstDialogue.lines.length, 1)
  assert.equal(firstDialogue.unattributed, 0)
  assert.equal(series.chapter(2, 1).dialogue.unattributed, 1)

  const history = series.relationshipHistory('dev', 'nora')
  assert.deepEqual(history.map(({ book, chapter, fact }) => [book, chapter, fact.state]), [
    [1, 1, 'engaged'],
    [2, 1, 'married'],
  ])
  assert.equal(second.slice(...history[1].fact.candidate.span), 'Dev married Nora')
})

test('chapter views map tag spans, cast attribution and continuity evidence to UTF-16', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const opts = { cast: [{ id: 'nora', aliases: ['Nora'] }, { id: 'edward', aliases: ['Edward'] }] }
  const text =
    '🦊. “Hurry,” said Ned. Nora locked the study door. Ned gave Nora the brass key. ' +
    'Nora had grey eyes. “Coffee?” said Dev.'
  const series = new NarrativeSeries(opts)
  series.updateChapter(1, 1, 1, text)
  for (const view of [series.chapter(1, 1), analyzeDocumentNapi(text, opts)]) {
    const lines = view.dialogue.lines.map((line) => [line.speaker, line.tagSpan && text.slice(...line.tagSpan)])
    assert.deepEqual(lines, [['edward', 'said Ned'], [undefined, undefined]])
    const [lock] = view.locks
    assert.deepEqual([lock.state, lock.actor, lock.object, text.slice(...lock.objectSpan)], [
      'locked',
      'nora',
      'study door',
      'the study door',
    ])
    const [transfer] = view.transfers
    assert.deepEqual([transfer.giver, transfer.receiver, transfer.object, text.slice(...transfer.trigger)], [
      'edward',
      'nora',
      'brass key',
      'gave',
    ])
    const [attribute] = view.attributes
    assert.deepEqual([attribute.subject, attribute.attribute, text.slice(...attribute.valueSpan)], [
      'nora',
      'eyes',
      'grey',
    ])
  }
  assert.throws(() => analyzeDocumentNapi(text, { separate: [['Dev']] }), /two characters/)
})

test('dependency input validates source boundaries and preserves UTF-16 output', async () => {
  const { analyzeDocumentWithSyntaxNapi } = await import('../../index.mjs')
  const text = '🦊 Éva ordered Luc to leave.'
  const token = (word, head, kind, dependency) => {
    const start = text.indexOf(word)
    return { span: [start, start + word.length], head, kind, dependency }
  }
  const syntax = [
    token('Éva', 1, 'nominal', 'subject'),
    token('ordered', 1, 'verb', 'root'),
    token('Luc', 1, 'nominal', 'object'),
    token('to', 4, 'other', 'auxiliary'),
    token('leave', 1, 'infinitive', 'open_complement'),
  ]
  const doc = analyzeDocumentWithSyntaxNapi(text, syntax)
  const proposition = doc.propositions.find(p => text.slice(...p.predicate) === 'leave')
  assert.equal(proposition.factuality, 'embedded')
  assert.equal(text.slice(...proposition.arguments[0].span), 'Luc')
  const passage = 'Éva met Luc. The old smuggler left.'
  const source = (word, head, kind, dependency) => {
    const start = passage.indexOf(word)
    return { span: [start, start + word.length], head, kind, dependency }
  }
  const resolved = analyzeDocumentWithSyntaxNapi(passage, [
    source('The', 2, 'other', 'other'),
    source('old', 2, 'adjective', 'other'),
    source('smuggler', 3, 'nominal', 'subject'),
    source('left', 3, 'verb', 'root'),
  ], undefined, {
    mentions: [{ span: [passage.indexOf('The'), passage.indexOf('smuggler') + 8], name: 'Éva', confidence: 0.9 }],
  })
  assert.equal(resolved.propositions.find(p => passage.slice(...p.predicate) === 'left').arguments[0].entity, 'éva')
  assert.throws(() => analyzeDocumentWithSyntaxNapi(text, [
    { ...syntax[0], span: [1, 2] }, ...syntax.slice(1),
  ]), /Invalid syntax token/)
  assert.throws(() => analyzeDocumentWithSyntaxNapi(text, [
    { ...syntax[0], head: 1.5 }, ...syntax.slice(1),
  ]), /Invalid syntax token/)
})

test('document and cached chapter map nested proposition evidence to UTF-16', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const text =
    '🦊. “Nora recalibrated the dial because the battery failed,” said Elena. Nora did not replace the spring.'
  const opts = { aliases: { Nora: 'operator', Elena: 'observer' } }
  const series = new NarrativeSeries(opts)
  series.updateChapter(1, 1, 1, text)
  for (const view of [analyzeDocumentNapi(text, opts), series.chapter(1, 1)]) {
    const proposition = view.propositions.find(({ predicate }) => text.slice(...predicate) === 'recalibrated')
    assert.ok(proposition)
    assert.match(text.slice(...proposition.span), /^Nora recalibrated the dial/)
    assert.equal(proposition.polarity, 'asserted')
    assert.equal(proposition.factuality, 'reported')
    assert.equal(proposition.speaker, 'observer')
    assert.equal(text.slice(...proposition.utterance), '“Nora recalibrated the dial because the battery failed,”')
    assert.ok(proposition.arguments.some(({ entity, span }) => entity === 'operator' && text.slice(...span) === 'Nora'))
    assert.ok(proposition.arguments.some(({ span }) => text.slice(...span) === 'the dial'))
    const cause = view.propositionLinks.find(({ kind }) => kind === 'cause')
    assert.ok(cause)
    assert.deepEqual([cause.from, cause.to, cause.cue].map((span) => text.slice(...span)), [
      'failed',
      'recalibrated',
      'because',
    ])
    const denial = view.propositions.find(({ predicate }) => text.slice(...predicate) === 'replace')
    assert.equal(denial?.polarity, 'denied')
  }
})

test('document and cached chapter expose qualifier and reply evidence in UTF-16', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const text = '🦊. Éva used to open the gate.\n\n“Where do you work?”\n\n“At the Archive.”'
  const series = new NarrativeSeries()
  series.updateChapter(1, 1, 1, text)
  for (const view of [analyzeDocumentNapi(text), series.chapter(1, 1)]) {
    const event = view.propositions.find(({ predicate }) => text.slice(...predicate) === 'open')
    assert.ok(event)
    assert.deepEqual(event.qualifiers.map(({ kind, cue }) => [kind, text.slice(...cue)]), [
      ['habitual', 'used to'],
    ])
    const [answer] = view.dialogue.responses
    assert.equal(answer.kind, 'answer')
    assert.equal(text.slice(...answer.antecedent), 'work')
    assert.equal(text.slice(...answer.cue), 'At')
    assert.match(text.slice(...answer.utterance), /At the Archive/)
    assert.equal(answer.argument.role, 'location')
    assert.equal(text.slice(...answer.argument.span), 'At the Archive')
    assert.equal(answer.replacement, undefined)
  }
  const correction = '🦊. “You opened the hatch,” Ada said.\n\n“No, I closed the hatch,” Ben replied.'
  series.updateChapter(1, 1, 2, correction)
  for (const view of [analyzeDocumentNapi(correction), series.chapter(1, 1)]) {
    const [reply] = view.dialogue.responses
    assert.equal(reply.kind, 'correction')
    assert.deepEqual([reply.antecedent, reply.cue, reply.replacement].map(span => correction.slice(...span)), [
      'opened', 'No', 'closed',
    ])
  }
})

test('series instances keep separate chapter state across entry points', async () => {
  const { NarrativeSeries: ESMSeries } = await import('narrative-graph')
  const first = new NarrativeSeries()
  const second = new ESMSeries()
  assert.equal(first.updateChapter(1, 1, 1, 'Nora married Dev.'), true)
  assert.equal(second.chapter(1, 1), null)
  assert.throws(() => first.removeChapter.call(second.chapter(1, 1), 1, 1), TypeError)
  assert.equal(first.chapter(1, 1).timeline[0].state, 'married')
})

test('extracts a possessive-sister relation with a confident score', () => {
  const candidates = extractCandidateTriplesNapi("Elena is Marco's sister.")

  assert.equal(candidates.length, 1)
  const [candidate] = candidates
  assert.equal(candidate.subject, 'elena')
  assert.equal(candidate.relation, 'sister_of')
  assert.equal(candidate.object, 'marco')
  assert.equal(candidate.rule, 'possessive-sister-pattern')
  assert.ok(candidate.confidence > 0.7)
  assert.deepEqual(candidate.span, [0, 23])
  const text = "Elena is Marco's sister."
  assert.equal(text.slice(candidate.span[0], candidate.span[1]), "Elena is Marco's sister")
})

test('aliases, ontology, rejections and minConfidence reach the reader', () => {
  const text = "Elena is Marco's sister. Marco mentors Dev."
  const all = extractCandidateTriplesNapi(text)
  assert.equal(all.length, 2)

  const filtered = extractCandidateTriplesNapi(text, { minConfidence: 0.8 })
  for (const candidate of filtered) {
    assert.ok(candidate.confidence >= 0.8)
  }
  assert.ok(filtered.length <= all.length)

  const aliased = extractCandidateTriplesNapi("Elena is Marco's sister.", {
    aliases: { Marco: 'marco_reyes' },
  })
  assert.equal(aliased.length, 1)
  assert.equal(aliased[0].object, 'marco_reyes')

  const mapped = extractCandidateTriplesNapi('Marco mentors Dev.', {
    ontology: { mentors: 'mentorship' },
  })
  assert.equal(mapped.length, 1)
  assert.equal(mapped[0].relation, 'mentorship')

  const kept = extractCandidateTriplesNapi(text, {
    rejections: [{ subject: 'elena', relation: 'sister_of', object: 'marco' }],
  })
  assert.equal(kept.length, 1)
  assert.equal(kept[0].relation, 'mentors')
})

test('rejects an out-of-range minConfidence', () => {
  assert.throws(() => {
    extractCandidateTriplesNapi('Marco mentors Dev.', { minConfidence: 1.5 })
  }, /confidence threshold/i)
  // Rounds to 1.0 as f32, so it must be checked before narrowing.
  assert.throws(() => {
    extractCandidateTriplesNapi('', { minConfidence: 1.00000001 })
  }, /confidence threshold/i)
})

test('aggregates and conflicts carry polarity, rules and every span', () => {
  const repeated = extractAggregatesNapi("Elena is Marco's sister. Elena is Marco's sister.")
  assert.equal(repeated.length, 1)
  assert.equal(repeated[0].spans.length, 2)
  assert.deepEqual(repeated[0].rules, ['possessive-sister-pattern'])

  const text = "Elena is Marco's sister. Later, Elena is not Marco's sister."
  assert.deepEqual(
    extractAggregatesNapi(text).map((a) => a.polarity),
    ['asserted', 'denied'],
  )
  const conflicts = findConflictsNapi(text)
  assert.equal(conflicts.length, 1)
  assert.equal(conflicts[0].kind, 'denial')
  assert.equal(conflicts[0].left.polarity, 'asserted')
  assert.equal(conflicts[0].right.polarity, 'denied')
})

test('spans are UTF-16 offsets that slice the JavaScript string', () => {
  const text = "Élena met Dev. Élena is Marco\u2019s sister. \u{1F600} Marco mentors Dev."
  const candidates = extractCandidateTriplesNapi(text)
  assert.ok(candidates.length >= 2)
  for (const c of candidates) {
    const slice = text.slice(c.span[0], c.span[1]).toLowerCase()
    assert.ok(slice.startsWith(c.subject.replace(/_/g, ' ')) || slice.startsWith(c.object.replace(/_/g, ' ')), slice)
  }
})

test('analyze returns the three results, synchronously and on the worker pool', async () => {
  const text = "Ann is Zoe's mother. Bea is Zoe's mother. Marco mentors Dev."
  const sync = analyzeNapi(text)
  assert.deepEqual(sync.candidates, extractCandidateTriplesNapi(text))
  assert.deepEqual(sync.aggregates, extractAggregatesNapi(text))
  assert.deepEqual(sync.conflicts, findConflictsNapi(text))
  assert.deepEqual(await analyzeAsyncNapi(text), sync)
  assert.throws(() => analyzeAsyncNapi(text, { minConfidence: 2 }), /confidence threshold/i)
  assert.throws(() => analyzeAsyncNapi(' '.repeat(1024 * 1024 + 1)), /over the 1048576-byte limit/)
})

test('reads Chinese when asked, with spans in UTF-16 units, and rejects an unknown language', () => {
  const text = '時賈赦之妻邢氏忙亦起身．'
  const candidates = extractCandidateTriplesNapi(text, {
    language: 'chinese',
    aliases: { 賈赦: 'jia_she' },
  })
  assert.deepEqual(
    extractCandidateTriplesNapi(text, { language: 'zh-Hant', aliases: { 賈赦: 'jia_she' } }),
    candidates,
  )
  assert.equal(candidates.length, 1)
  const [candidate] = candidates
  assert.equal(candidate.subject, '邢氏')
  assert.equal(candidate.relation, 'wife_of')
  assert.equal(candidate.object, 'jia_she')
  assert.equal(text.slice(candidate.span[0], candidate.span[1]), '賈赦之妻邢氏')
  assert.throws(() => extractCandidateTriplesNapi('text', { language: 'klingon' }), /Unknown language/)
})

test('facts carry who claims them and UTF-16 evidence, for any selection', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const text = '😀 Nora slept. Nora dreamed that Elena loved Victor.'
  for (const [selection, aggregates] of [
    ['high_precision', 0],
    ['standard', 0],
    ['discovery', 1],
  ]) {
    const document = analyzeDocumentNapi(text, { selection })
    assert.equal(document.analysis.aggregates.length, aggregates, selection)
  }
  const [fact] = analyzeDocumentNapi(text).timeline
  assert.equal(fact.factuality, 'embedded')
  assert.equal(text.slice(...fact.evidence.cue), 'loved')
  assert.equal(text.slice(...fact.evidence.subject.span), 'Elena')
  assert.equal(text.slice(...fact.evidence.sentence), 'Nora dreamed that Elena loved Victor.')
  assert.equal(fact.evidence.object.kind, 'name')
  assert.throws(() => analyzeDocumentNapi(text, { selection: 'all' }), /Unknown selection/)
})

test('supplied evidence uses UTF-16 spans and is validated', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const text = '😀 Nora met Elena. The old smuggler loved Victor.'
  const start = text.indexOf('The old smuggler')
  const span = [start, start + 'The old smuggler'.length]
  const read = (span, confidence = 0.75) =>
    analyzeDocumentNapi(text, undefined, { mentions: [{ span, name: 'Nora', confidence }] })
  const loves = read(span).timeline.find((f) => f.candidate.relation === 'loves')
  assert.equal(loves.candidate.subject, 'nora')
  assert.equal(loves.evidence.subject.supplied, 0.75)
  assert.equal(text.slice(...loves.evidence.subject.span), 'The old smuggler')
  for (const bad of [[1, 4], [4, 1], [0, 999], [0.5, 4], [0]]) {
    assert.throws(() => read(bad), /[Ii]nvalid evidence span/)
  }
  assert.throws(() => read(span, 2), /Evidence confidence/)
})

test('a refresh reads changed chapters and returns the graph difference', () => {
  const series = new NarrativeSeries()
  const chapters = [
    { book: 1, chapter: 1, text: '😀 Nora loved Victor.' },
    { book: 1, chapter: 2, text: '😀 Victor hated Dev. Nora loved Victor.' },
  ]
  const first = series.refreshChapters(chapters, 2)
  assert.deepEqual(first.read, [{ book: 1, chapter: 1 }, { book: 1, chapter: 2 }])
  assert.equal(first.added.length, 2)
  assert.deepEqual(series.refreshChapters(chapters), {
    read: [],
    added: [],
    changed: [],
    removed: [],
  })
  const before = chapters[1].text
  chapters[1].text = 'Nora loved Victor.'
  const { read, added, changed, removed } = series.refreshChapters(chapters)
  assert.deepEqual(read, [{ book: 1, chapter: 2 }])
  assert.equal(added.length, 0)
  assert.deepEqual(removed.map((a) => a.relation), ['hates'])
  assert.equal(before.slice(...removed[0].spans[0].span), 'Victor hated Dev')
  const spans = changed[0].spans.map((s) => chapters[s.chapter - 1].text.slice(...s.span))
  assert.deepEqual(spans, ['Nora loved Victor', 'Nora loved Victor'])
  assert.throws(() => series.refreshChapters(chapters, 1.5), /workers/)
})

test('part-of-speech tags carry UTF-16 ranges and refuse unsupported languages', async () => {
  const { tagPartsOfSpeech, tagWithoutFeatures } = require('../../index.js')
  const { tagPartsOfSpeech: esmTag, tagWithoutFeatures: esmLean } = await import('../../index.mjs')
  const text = '🙂 Zoë’s café isn’t open.'
  const tagged = tagPartsOfSpeech(text, 'en')
  assert.equal(tagged.status, 'tagged')
  assert.equal(tagged.quality, 'approximate')
  assert.deepEqual(
    tagged.spans.map(({ start, end, upos }) => [text.slice(start, end), upos]),
    [
      ['🙂', 'SYM'],
      ['Zoë', 'PROPN'],
      ['’s', 'PART'],
      ['café', 'NOUN'],
      ['is', 'AUX'],
      ['n’t', 'PART'],
      ['open', 'ADJ'],
      ['.', 'PUNCT'],
    ],
  )
  assert.equal(tagged.spans[3].feats, 'Number=Sing')
  assert.deepEqual(esmTag(text, 'en'), tagged)
  assert.deepEqual(tagWithoutFeatures(text, 'en'), esmLean(text, 'en'))
  assert.deepEqual(esmLean(text, 'en'), {
    ...tagged,
    spans: tagged.spans.map((span) => ({ ...span, feats: '' })),
  })
  const unsupported = tagPartsOfSpeech(text, 'fr')
  assert.equal(unsupported.status, 'unsupported')
  assert.equal(unsupported.quality ?? undefined, undefined)
  assert.deepEqual(unsupported.spans, [])
  assert.deepEqual(esmLean(text, 'fr'), unsupported)
})

test('story evidence maps scenes, states and address to UTF-16', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const text =
    '🦊. Mary Hale stood in the old kitchen. She was afraid of Tom Reed. Tom Reed was a carpenter.\n\n' +
    '“I was at home, Mary,” Tom lied.\n\nTom found a letter and left the room.\n'
  const { story } = analyzeDocumentNapi(text)
  const at = (span) => text.slice(...span)
  assert.equal(at(story.scenes[0].place), 'the old kitchen')
  assert.equal(story.scenes[0].present.length, 2)
  assert.deepEqual([story.feelings[0].emotion, at(story.feelings[0].trigger)], ['fear', 'afraid'])
  assert.deepEqual([story.traits[0].kind, at(story.traits[0].value)], ['job', 'carpenter'])
  assert.deepEqual([story.untruths[0].kind, at(story.untruths[0].cue)], ['lie', 'lied'])
  assert.equal(at(story.turns[0].addressed[0].span), 'Mary')
  assert.deepEqual([story.possessions[0].kind, at(story.possessions[0].thing)], ['finds', 'a letter'])
  assert.deepEqual([story.movements[0].kind, at(story.movements[0].trigger)], ['leaves', 'left the room'])
})

test('structured voice has the same ranges in standalone and chapter views', async () => {
  const { analyzeDocumentNapi } = await import('../../index.mjs')
  const text = '🦊. Nora met Arun. Nora wrote: “I leave at dawn.” Arun read aloud: “It is late.”'
  const series = new NarrativeSeries()
  series.updateChapter(1, 1, 1, text)
  const voices = analyzeDocumentNapi(text).story.voices
  assert.deepEqual(series.chapter(1, 1).story.voices, voices)
  const [written, read] = voices
  assert.equal(written.mode, 'direct_writing')
  assert.equal(text.slice(...written.artifact), '“I leave at dawn.”')
  const author = written.roles.find((role) => role.kind === 'source_author')
  assert.deepEqual(author.resolution, { status: 'known', characters: ['nora'] })
  assert.equal(text.slice(...author.evidence[0]), 'Nora wrote')
  assert.equal(read.mode, 'read_aloud')
  assert.deepEqual(read.roles.map((role) => role.kind), ['animator'])
  assert.equal(text.slice(...read.reporting), 'Arun read aloud')
})

test('async document analysis applies exact addressee feedback and preserves explicit address', async () => {
  const { analyzeDocumentAsyncNapi, analyzeDocumentNapi } = await import('../../index.mjs')
  const text = '🦊. Maya saw Inez. Far away, Otto waited. “Come back tomorrow,” Maya said.'
  const fixture = analyzeDocumentNapi(text)
  const [line] = fixture.dialogue.lines
  const quote = line.spokenSpans[0]
  const addressee = { quote, addressee: 'otto', confidence: 0.9 }
  const result = await analyzeDocumentAsyncNapi(text, null, { addressees: [addressee] })
  assert.equal(result.dialogue.lines[0].listener, 'otto')
  assert.ok(result.story.voices.some((voice) => voice.roles.some((role) =>
    role.kind === 'live_addressee' && role.supplied && role.resolution.characters[0] === 'otto'
  )))
  const conflict = { ...addressee, addressee: 'inez' }
  const disputed = await analyzeDocumentAsyncNapi(text, null, { addressees: [addressee, conflict] })
  assert.deepEqual(disputed, fixture)

  const explicit = text.replace('Come back tomorrow', 'Inez, come back tomorrow')
  const explicitQuote = analyzeDocumentNapi(explicit).dialogue.lines[0].spokenSpans[0]
  const preserved = await analyzeDocumentAsyncNapi(explicit, null, {
    addressees: [{ ...addressee, quote: explicitQuote }],
  })
  assert.equal(preserved.dialogue.lines[0].listener, 'inez')
  await assert.rejects(analyzeDocumentAsyncNapi(text, null, {
    addressees: [{ ...addressee, quote: [1, quote[1]] }],
  }), /Invalid evidence span/)
})

test('scene turns index one document in UTF-16 after supplementary characters', async () => {
  const { analyzeSceneNapi } = await import('../../index.mjs')
  const text = '🦊 Nora was in the cellar. “I am here,” Nora said.'
  const scene = await analyzeSceneNapi(text)
  const [state] = scene.document.propositions
  assert.equal(text.slice(...state.predicate), 'was')
  assert.deepEqual(state.arguments.map(a => [a.role, text.slice(...a.span)]), [
    ['subject', 'Nora'], ['location', 'in the cellar'],
  ])
  assert.equal(scene.schema, 1)
  assert.deepEqual(scene.sections, [[0, text.length]])
  assert.deepEqual(scene.gaps, [])
  const [turn] = scene.turns
  const line = scene.document.dialogue.lines[turn.line]
  assert.equal(turn.speaker, 'nora')
  assert.ok(text.slice(...line.span).includes('I am here'))
  assert.deepEqual(turn.addressees, [])
  assert.equal(turn.disputedVoice, false)
  assert.equal(scene.document.story.voices[turn.voice].mode, 'direct_speech')
})

test('scene speaker feedback keeps absolute UTF-16 offsets beyond the first section', async () => {
  const { analyzeSceneNapi } = await import('../../index.mjs')
  const lead = '🦊.'
  const prefix = lead + ' '.repeat(1024 * 1024 - Buffer.byteLength(lead) - 2) + '\n\n'
  const text = prefix + 'Nora and Elena met Victor by the gate.\n\n“It is late.”\n\n“Go home,” said Elena.'
  const start = text.indexOf('“It is late.”')
  const quote = [start, start + '“It is late.”'.length]
  const scene = await analyzeSceneNapi(text, null, {
    speakers: [{ quote, speaker: 'Victor', confidence: 1 }],
  })
  assert.deepEqual(scene.sections, [[0, prefix.length], [prefix.length, text.length]])
  assert.ok(scene.gaps.some(({ reason, span: [a, b] }) =>
    reason === 'boundary_context' && 0 <= a && a < prefix.length && prefix.length < b && b <= text.length
  ))
  const [turn] = scene.turns
  const line = scene.document.dialogue.lines[turn.line]
  assert.deepEqual(line.spokenSpans, [quote])
  assert.equal(turn.speaker, 'victor')
  assert.equal(line.confidence, 1)
})
