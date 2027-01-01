"""Scene membership and vocative evidence for a set of recipients."""

import itertools
import re
from collections import Counter, deque

from audience import examples, normalized, resolve, roster

MOVE = re.compile(
    r"\b(?:arrived|entered|joined|departed|left|returned|came in|went out|went away|walked out|gone|alone|retired|entered the room)\b",
    re.IGNORECASE,
)
EXIT = re.compile(
    r"\b(?:departed|left|went out|went away|walked out|retired|gone)\b", re.IGNORECASE
)
ARRIVE = re.compile(r"\b(?:joined|entered|arrived|returned|came in)\b", re.IGNORECASE)
GROUP = re.compile(
    r"\b(?:you all|the two of you|both of you|all of you|my friends|ladies|gentlemen|everyone|everybody|both|children|girls|boys|all together|ye|each of you)\b",
    re.IGNORECASE,
)
REPORT = re.compile(
    r"\b(?:said|replied|whispered|answered|spoke|asked|exclaimed|cried|told|returned|addressed|turned to|called|shouted)\b",
    re.IGNORECASE,
)
BREAK = re.compile(
    r"(?:^|\n)\s*(?:[=*#_ -]{3,}|chapter\s+\w+|(?:next|the following)\s+(?:day|morning|night|evening))",
    re.IGNORECASE,
)
QUOTE = re.compile(r'["”“]')


def match(persons, role, side, exact, names):
    line = persons.get(side, {})
    name = line.get(role)
    if not name:
        return None
    return resolve({"line": {"listener": name}, "cast": persons["cast"]}, exact, names)[
        0
    ]


def between(last, row):
    left = row["before"]
    if last is None:
        return left, True
    tail = (last["before"] + last["turn"])[-36:]
    at = left.rfind(tail)
    if tail and at >= 0:
        return left[at + len(tail) :], False
    return left, True


def sound(text, who):
    return [who[t] for t in normalized(text).split() if t in who]


def signal(text, tokens):
    """Near-speech evidence separates a name after 'to' from a person being discussed."""
    matches = list(re.finditer(r"[^\W_]+", text))
    state = {}
    for m in matches:
        identity = tokens.get(m.group().casefold())
        if identity is None:
            continue
        left = text[: m.start()].rstrip()
        right = text[m.end() :].lstrip()
        prefix = left[-80:]
        suffix = right[:80]
        values = (
            True,
            not left or left.endswith((",", ":", "!", "?", "—", "“", "”", '"')),
            bool(right) and right.startswith((",", "!", ":", "?", "—")),
            bool(
                re.search(
                    r"\b(?:to|toward|towards|at|told|addressed|asked|called|greeted)\s*(?:mr\.?|mrs\.?|miss|sir)?$",
                    prefix,
                    re.IGNORECASE,
                )
            ),
            bool(REPORT.search(prefix) or REPORT.search(suffix)),
            bool(EXIT.search(suffix[:48])),
            bool(ARRIVE.search(suffix[:48])),
            len(left),
            len(right),
        )
        if identity not in state:
            state[identity] = list(values)
        else:
            markers = state[identity]
            for j, value in enumerate(values):
                markers[j] = max(value, markers[j]) if j < 7 else min(value, markers[j])
    return state


class Scene:
    """Bounded state. Silence ages a participant but need not mean they left."""

    def __init__(self):
        self.last = None
        self.turns = deque(maxlen=64)

    def step(self, row, mentions, exits):
        gap, lost = between(self.last, row)
        section = bool(BREAK.search(gap))
        drift = lost or len(gap) > 260
        if section:
            self.turns.clear()
        prior = row["previous"]
        if prior and (not self.turns or self.turns[-1][0] != prior) and not section:
            self.turns.append((prior, (), (), 0))
        # Keep passive participants distinct from people holding the floor.
        recent = []
        active = {}
        stale = 0
        last_mentions = {}
        dismissed = set()
        for _i, (person, heard, departed, cost) in enumerate(reversed(self.turns)):
            if person is not None:
                recent.append(person)
                active.setdefault(person, stale)
            for member in departed:
                if member not in active and member not in last_mentions:
                    dismissed.add(member)
            for member in heard:
                last_mentions.setdefault(member, stale)
            stale += 1 + cost
        self.last = row
        self.turns.append(
            (row["speaker"], mentions, exits, 6 if drift else min(5, len(gap) // 50))
        )
        return gap, drift, recent, active, last_mentions, dismissed


def scene_examples(rows, docs, history=True):
    prior_book = None
    for key, ids, base in examples(rows, docs, history):
        x = rows[key]
        doc = docs[key]
        book = key.split("/")[0]
        if book != prior_book:
            prior_book = book
            exact, tokens = roster(x["cast"])
            scene = Scene()
        speaker = x["speaker"]
        previous = x["previous"]
        before = x["before"]
        after = x["after"]
        middle = x["turn"].encode()
        spoken = " ".join(middle[a:b].decode() for a, b in x["spans"])
        cut = QUOTE.split(after)[0]
        prev = QUOTE.split(before)[-1]
        full = signal(spoken, tokens)
        frame = signal(prev + " " + cut, tokens)
        past = match(doc, "speaker", "prior", exact, tokens)
        following = match(doc, "speaker", "reply", exact, tokens)
        native = match(doc, "listener", "line", exact, tokens)
        heard = list(dict.fromkeys([*frame, *full]))
        left = {person for person, values in frame.items() if values[5]}
        if not history:
            scene = Scene()
        gap, drift, recent, times, previous_names, gone = scene.step(x, heard, left)
        count = Counter(recent)
        exchanges = Counter(itertools.pairwise(recent))
        distinct = [k for k in dict.fromkeys(recent) if k != speaker]
        old = sorted(
            (
                k
                for k, v in previous_names.items()
                if v <= 18 and k != speaker and k not in ids
            ),
            key=lambda k: previous_names[k],
        )[:8]
        extra = list(
            dict.fromkeys(
                [
                    p
                    for p in (past, following, *old)
                    if p is not None and p != speaker and p not in ids
                ]
            )
        )
        common = [
            speaker is None,
            previous is None,
            previous == past,
            previous == following,
            following == speaker,
            following is not None,
            past is not None,
            drift,
            len(gap),
            len(frame),
            len(full),
            bool(GROUP.search(spoken)),
            bool(MOVE.search(gap)),
            bool(ARRIVE.search(gap)),
            bool(EXIT.search(gap)),
            bool(re.search(r"\b(?:he|she|I)\b", gap, re.IGNORECASE)),
            bool(
                re.search(
                    r"\b(?:reply|replied|answer|answered|retort|returned)\b",
                    gap + cut,
                    re.IGNORECASE,
                )
            ),
            len(spoken.split()),
            len(x["spans"]),
            len(distinct),
            len(old),
        ]
        for n in (2, 5, 10, 24):
            common += [
                sum(t <= n for person, t in times.items() if person != speaker),
                sum(t <= n for t in previous_names.values()),
            ]
        for ind in range(4):
            common.append(times[distinct[ind]] if ind < len(distinct) else 200)
        features = []
        # Other speakers and listener identities inferred from the local window can be uncertain.
        for i, c in enumerate(ids + extra):
            cue = [
                c == past,
                c == following,
                c == native,
                c in gone,
                c in left,
                times.get(c, 200),
                previous_names.get(c, 200),
                count[c],
                exchanges[speaker, c],
                exchanges[c, speaker],
                distinct.index(c) if c in distinct else 100,
                c in extra,
            ]
            for signals in (frame, full):
                cue.extend(signals.get(c, [0] * 7 + [999, 999]))
            for run in (3, 6, 12):
                cue.extend(
                    [
                        c in recent[:run],
                        len(set(recent[:run]) - {speaker, c}),
                        times.get(c, 200) <= run,
                    ]
                )
            features.append(
                [
                    *(base[i] if i < len(ids) else [0] * (42 if history else 40)),
                    *common,
                    *cue,
                ]
            )
        yield key, ids + extra, features
