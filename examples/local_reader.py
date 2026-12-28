"""Produce Narrative Graph reader evidence with a local llama.cpp server."""

import argparse
from bisect import bisect_left
from concurrent.futures import ThreadPoolExecutor
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path
from urllib.request import ProxyHandler, Request, build_opener


MARK = re.compile("[\"“”„‘’«»「」']")
QUOTE_PAIRS = {'“': '”', '„': '”', '‘': '’', '«': '»', '「': '」', '"': '"', "'": "'"}
NORMAL = re.compile(r"[^\W_]+")


def norm(text):
    return ' '.join(word.casefold() for word in NORMAL.findall(text))


def balanced_quotes(text):
    active = {}
    segments = []
    for match in MARK.finditer(text):
        index, char = match.start(), match.group()
        before = text[index - 1:index] if index else ''
        after = text[index + 1:index + 2]
        if char in ("'", '’') and before.isalpha() and after.isalpha():
            continue
        if char == "'" and before.isalnum() and after.isalnum():
            continue
        if char in active:
            start = active.pop(char)
            if 1 < index - start <= 9000 and any(c.isalpha() for c in text[start + 1:index]):
                segments.append((start, index + 1))
            continue
        if char not in QUOTE_PAIRS:
            continue
        if char == "'" and (before.isalnum() or not after or after.isspace()):
            continue
        active[QUOTE_PAIRS[char]] = index
    return segments


def quote_candidates(text, document):
    utf8 = [0]
    for char in text:
        utf8.append(utf8[-1] + len(char.encode()))

    def codepoint(offset):
        index = bisect_left(utf8, offset)
        if index == len(utf8) or utf8[index] != offset:
            raise ValueError('Graph quotation offset is outside a source character boundary')
        return index

    physical = sorted({
        (codepoint(start), codepoint(end))
        for line in document['dialogue']['lines'] for start, end in line['spoken_spans']
    })
    starts = [start for start, _ in physical]
    points = set(physical)
    for start, end in balanced_quotes(text):
        lo, hi = bisect_left(starts, start), bisect_left(starts, end)
        for left, right in physical[max(0, lo - 2):hi + 1]:
            shorter = min(end - start, right - left)
            longer = max(end - start, right - left)
            overlap = max(0, min(end, right) - max(start, left))
            if overlap >= 0.85 * shorter and longer < 1.6 * shorter:
                break
            if left < start < right < end or start < left < end < right:
                break
        else:
            points.add((start, end))
    return [(start, end, utf8[start], utf8[end]) for start, end in sorted(points)]


def phrase_matches(text, phrase):
    tokens = NORMAL.findall(phrase)
    if not tokens or len(tokens) > 12:
        return False
    pattern = r'(?<!\w)' + r"[\s’'._\-–—]+".join(re.escape(token) for token in tokens) + r'(?!\w)'
    return re.search(pattern, text, re.I) is not None


SYSTEM = """You read fiction and say who speaks each numbered quotation. A mark such as [7] stands just before quotation 7.
Work out untagged turns from the narration, from who answers whom, and from what each person knows and wants. Someone named inside a quotation is usually the person spoken to, not the speaker. Paragraph breaks usually change the speaker.
Answer with the speaker's name exactly as the text writes it, and always the same name for the same person. For a person without a name use the shortest description the text itself uses, such as "the old farmer". Use "narrator" for a first-person narrator whose name is not given. Use "-" for quoted words nobody says aloud (titles, signs, thoughts, words quoted as words). Use "?" only when the text gives no way to tell.
Reply with one JSON object that maps every number to its speaker."""
THIRD = SYSTEM.replace(' Use "narrator" for a first-person narrator whose name is not given.', ' The story is told in the third person: never answer "narrator".')



def third_person(text, quotes):
    parts = []
    previous = 0
    for start, end, *_ in quotes:
        parts.append(text[previous:start])
        previous = max(previous, end)
    narration = ' '.join([*parts, text[previous:]])
    first_person = re.findall(r'\b(?:I|me|my|myself|we|us|our)\b', narration)
    return 100 * len(first_person) < max(200, len(narration.split()))


def answers(text, keys):
    try:
        decoded = json.loads(text)
    except ValueError:
        decoded = dict(re.findall(r'"(\d+)"\s*:\s*"([^"]*)"', text))
    if not isinstance(decoded, dict):
        raise ValueError('Reader response must be a JSON object')
    return [str(decoded.get(key, '?')).strip() for key in keys]


def marked(text, quotes, start, end, ids):
    parts = []
    previous = start
    for index in ids:
        position = quotes[index][0]
        parts.extend((text[previous:position], f'[{index + 1}]'))
        previous = position
    return ''.join(parts) + text[previous:end]


def windows(quotes):
    first = 0
    while first < len(quotes):
        last = first + 1
        while last < len(quotes) and last - first < 20 and quotes[last][1] - quotes[first][0] < 8500:
            last += 1
        yield first, last
        first = last


def make_request(model, system, user, keys):
    schema = {
        'type': 'object',
        'properties': {k: {'type': 'string', 'maxLength': 60} for k in keys},
        'required': keys,
        'additionalProperties': False,
    }
    return {
        'messages': [{'role': 'system', 'content': system}, {'role': 'user', 'content': user}],
        'model': model,
        'temperature': 0,
        'seed': 7,
        'max_tokens': 40 + 16 * len(keys),
        'response_format': {'type': 'json_schema', 'json_schema': {
            'name': 'speakers', 'schema': schema, 'strict': True,
        }},
        'chat_template_kwargs': {'enable_thinking': False},
    }


def collect(text, graph, model, complete, workers, progress=None):
    quotes = quote_candidates(text, graph)
    system = THIRD if third_person(text, quotes) else SYSTEM

    def read_window(window):
        first, last = window
        start = max(0, quotes[first][0] - 3000)
        end = min(len(text), quotes[last - 1][1] + 1500)
        keys = [str(n + 1) for n in range(first, last)]
        user = f'Quotations {first + 1} to {last}.\n\n' + marked(
            text, quotes, start, end, range(first, last),
        )
        choice = complete(make_request(model, system, user, keys))
        return answers(choice['message']['content'], keys)

    raw = text.encode()
    identities = {}
    reports = []
    verified_phrases = {}
    pending = windows(quotes)
    processed = 0
    if progress is not None:
        progress(0, len(quotes))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        remaining_quotes = iter(quotes)
        while group := [window for _, window in zip(range(workers), pending)]:
            for results in pool.map(read_window, group):
                for answer in results:
                    _, _, start, end = next(remaining_quotes)
                    if answer == '-':
                        continue
                    if norm(answer) in ('the narrator', 'the first-person narrator', 'first-person narrator'):
                        answer = 'narrator'
                    possessive = re.fullmatch(r"(?:the )?narrator['’]s (.+)", answer, re.I)
                    if possessive and phrase_matches(text, 'my ' + possessive[1]):
                        answer = 'my ' + possessive[1]
                    label = norm(answer)
                    speaker = None
                    if label and label not in {'unknown', 'unnamed', 'unidentified', 'someone', 'none'}:
                        identities.setdefault(label, {'id': label, 'aliases': [answer]})
                        if answer not in verified_phrases:
                            verified_phrases[answer] = label == 'narrator' or bool(phrase_matches(text, answer))
                        if verified_phrases[answer]:
                            speaker = label
                    reports.append({'span': [start, end], 'quote': raw[start:end].decode(), 'speaker': speaker})
                processed += len(results)
                if progress is not None:
                    progress(processed, len(quotes))
    return {'identities': list(identities.values()), 'quotes': reports}


def choices(result, count):
    """How much likelier A is than B for each numbered line, from the probabilities of the answers"""
    tokens = result['logprobs']['content']
    margins = []
    for before, token in zip([None, *tokens], tokens):
        letter = token['token'].strip()
        if letter in ('A', 'B', 'C') and before and before['token'].rstrip().endswith(':'):
            chance = {}
            for option in token['top_logprobs']:
                chance.setdefault(option['token'].strip(), option['logprob'])
            margins.append(chance.get('A', -15.0) - chance.get('B', -15.0))
    if len(margins) != count:
        raise ValueError(f'Reader answered {len(margins)} of {count} lines')
    return margins


def settle(questions, model, complete):
    """The reader's choices between its speaker and Graph's, each asked with the names in both orders"""
    settled = []
    for question in questions:
        numbers = [line['number'] for line in question['lines']]
        grammar = 'root ::= ' + ' '.join(f'"{n}:" l "\\n"' for n in numbers) + '\nl ::= " A" | " B" | " C"'
        first, second = (choices(complete({
            'messages': [{'role': 'system', 'content': question['instructions']},
                         {'role': 'user', 'content': prompt}],
            'model': model,
            'temperature': 0,
            'seed': 7,
            'max_tokens': 12 * len(numbers) + 20,
            'logprobs': True,
            'top_logprobs': 12,
            'grammar': grammar,
            'chat_template_kwargs': {'enable_thinking': False},
        }), len(numbers)) for prompt in question['prompts'])
        settled.extend({'span': line['span'], 'graph_over_reader': (a - b) / 2}
                       for line, a, b in zip(question['lines'], first, second))
    return settled


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('input', type=Path)
    parser.add_argument('--binary', default='narrative-graph')
    parser.add_argument('--port', type=int, default=8080)
    parser.add_argument('--model', default='qwen35-9b')
    parser.add_argument('--workers', type=int, default=1)
    parser.add_argument('--settle', action='store_true',
                        help='ask again about the lines where Graph and the reader differ')
    parser.add_argument('--progress', action='store_true', help='write progress to stderr')
    args = parser.parse_args()
    if not 1 <= args.workers <= 8 or not 1 <= args.port <= 65535:
        parser.error('require 1–8 workers and a port between 1 and 65535')
    text = args.input.read_bytes().decode()
    # The reader is combined with Graph alone, so an installed dialogue model is left out here too.
    alone = {**os.environ, 'NARRATIVE_GRAPH_MODEL': 'off'}
    graph = json.loads(subprocess.check_output([args.binary, 'document', str(args.input)], env=alone))
    endpoint = f'http://127.0.0.1:{args.port}/v1/chat/completions'

    def complete(payload):
        request = Request(endpoint, data=json.dumps(payload, ensure_ascii=False, sort_keys=True).encode(),
                          headers={'Content-Type': 'application/json'})
        with build_opener(ProxyHandler({})).open(request, timeout=900) as response:
            result = json.load(response)
        return result['choices'][0]

    def progress(processed, total):
        print(json.dumps({'processed': processed, 'total': total}), file=sys.stderr, flush=True)

    result = collect(text, graph, args.model, complete, args.workers,
                     progress if args.progress else None)
    if args.settle:
        with tempfile.TemporaryDirectory() as folder:
            evidence = Path(folder) / 'reader.json'
            evidence.write_text(json.dumps(result, ensure_ascii=False))
            questions = json.loads(subprocess.check_output([
                args.binary, 'document', str(args.input), '--reader-evidence', str(evidence), '--reader-questions',
            ]))
        result['answers'] = settle(questions, args.model, complete)
    print(json.dumps(result, ensure_ascii=False))


if __name__ == '__main__':
    main()
