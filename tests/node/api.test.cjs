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

test('extracts a verb-mentor relation', () => {
  const candidates = extractCandidateTriplesNapi('Marco mentors Dev.')

  assert.equal(candidates.length, 1)
  assert.equal(candidates[0].subject, 'marco')
  assert.equal(candidates[0].relation, 'mentors')
  assert.equal(candidates[0].object, 'dev')
})

test('returns an empty array for text with no entities', () => {
  const candidates = extractCandidateTriplesNapi('the quiet room held nothing.')
  assert.deepEqual(candidates, [])
})

test('returns an empty array for empty input', () => {
  const candidates = extractCandidateTriplesNapi('')
  assert.deepEqual(candidates, [])
})

test('filters candidates below minConfidence', () => {
  const text = "Elena is Marco's sister. Marco mentors Dev."
  const all = extractCandidateTriplesNapi(text)
  assert.ok(all.length > 0)

  const filtered = extractCandidateTriplesNapi(text, { minConfidence: 0.8 })
  for (const candidate of filtered) {
    assert.ok(candidate.confidence >= 0.8)
  }
  assert.ok(filtered.length <= all.length)
})

test('resolves aliases to a canonical entity name', () => {
  const candidates = extractCandidateTriplesNapi("Elena is Marco's sister.", {
    aliases: { Marco: 'marco_reyes' },
  })

  assert.equal(candidates.length, 1)
  assert.equal(candidates[0].object, 'marco_reyes')
})

test('drops a leading title from the identity but keys aliases on the surface form', () => {
  const [styled] = extractCandidateTriplesNapi(
    'Lady Catherine de Bourgh, widow of Sir Lewis de Bourgh, said nothing.',
  )

  assert.equal(styled.subject, 'catherine_de_bourgh')
  assert.equal(styled.object, 'lewis_de_bourgh')

  // The alias key is the surface form, titles and all, with `.` dropped as a
  // separator. This is the form README and docs/INTEGRATION.md document.
  const [aliased] = extractCandidateTriplesNapi("Mr. Marcus Hale is Elena's brother.", {
    aliases: { 'Mr Marcus Hale': 'marcus_hale' },
  })

  assert.equal(aliased.subject, 'marcus_hale')
})

test('maps a recognized relation through a caller-supplied ontology', () => {
  const candidates = extractCandidateTriplesNapi('Marco mentors Dev.', {
    ontology: { mentors: 'mentorship' },
  })

  assert.equal(candidates.length, 1)
  assert.equal(candidates[0].relation, 'mentorship')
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

test('suppresses a rejected triple and leaves every other one', () => {
  const text = "Elena is Marco's sister. Marco mentors Dev."
  const all = extractCandidateTriplesNapi(text)
  assert.equal(all.length, 2)

  const kept = extractCandidateTriplesNapi(text, {
    rejections: [{ subject: 'elena', relation: 'sister_of', object: 'marco' }],
  })

  assert.equal(kept.length, 1)
  assert.equal(kept[0].relation, 'mentors')
})

test('aggregates one fact across a passage, in the order the story states it', () => {
  const text = "Elena is Marco's enemy. Dev works at the Archive. Elena is Marco's ally."
  const aggregates = extractAggregatesNapi(text)

  assert.deepEqual(
    aggregates.map((a) => a.relation),
    ['enemy_of', 'works_at', 'ally_of'],
  )

  const repeated = extractAggregatesNapi("Elena is Marco's sister. Elena is Marco's sister.")
  assert.equal(repeated.length, 1)
  assert.equal(repeated[0].spans.length, 2)
  assert.deepEqual(repeated[0].rules, ['possessive-sister-pattern'])
})

test('records a denial and flags it against the assertion of the same fact', () => {
  const text = "Elena is Marco's sister. Later, Elena is not Marco's sister."

  const aggregates = extractAggregatesNapi(text)
  assert.deepEqual(
    aggregates.map((a) => a.polarity),
    ['asserted', 'denied'],
  )

  const conflicts = findConflictsNapi(text)
  assert.equal(conflicts.length, 1)
  assert.equal(conflicts[0].kind, 'denial')
  assert.equal(conflicts[0].left.polarity, 'asserted')
  assert.equal(conflicts[0].right.polarity, 'denied')

  // A stance that changes over a story is a character arc, not a conflict.
  assert.equal(findConflictsNapi("Elena is Marco's enemy. Later, Elena is Marco's ally.").length, 0)
})

test('links a pronoun to a referent the previous sentence named', () => {
  const linked = extractCandidateTriplesNapi('Mrs. Bennet joined the Archive. She works at it.')

  assert.equal(linked.length, 1)
  assert.equal(linked[0].subject, 'mrs_bennet')
  assert.equal(linked[0].object, 'archive')

  // "He" contradicts what the document says about her, so nothing is claimed.
  const mismatched = extractCandidateTriplesNapi(
    'Mrs. Bennet joined the Archive. He works at it.',
  )
  assert.equal(mismatched.length, 0)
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
})

test('reads Chinese when asked, with spans in UTF-16 units', () => {
  const text = '時賈赦之妻邢氏忙亦起身．'
  const candidates = extractCandidateTriplesNapi(text, {
    language: 'chinese',
    aliases: { 賈赦: 'jia_she' },
  })
  assert.equal(candidates.length, 1)
  const [candidate] = candidates
  assert.equal(candidate.subject, '邢氏')
  assert.equal(candidate.relation, 'wife_of')
  assert.equal(candidate.object, 'jia_she')
  assert.equal(text.slice(candidate.span[0], candidate.span[1]), '賈赦之妻邢氏')
})

test('rejects an unknown language', () => {
  assert.throws(() => extractCandidateTriplesNapi('text', { language: 'klingon' }), /Unknown language/)
})
