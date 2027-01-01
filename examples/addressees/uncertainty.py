"""Marginal evidence for alternative speakers; missing a name should not eliminate a listener."""

from collections import deque

from audience import roster
from scene import BREAK, between, match, scene_examples


def soft_examples(prompts, docs, history):
    book = None
    for key, ids, features in scene_examples(prompts, docs, history):
        row = prompts[key]
        now = key.split("/")[0]
        if now != book:
            book = now
            alias, tokens = roster(row["cast"])
            memory = deque(maxlen=64)
            last = None
        gap, lost = between(last, row)
        if not history or BREAK.search(gap):
            memory.clear()
        recent = list(reversed(memory))
        current = row["choices"]
        doc = docs[key]
        native = match(doc, "speaker", "line", alias, tokens)
        next_guess = match(doc, "speaker", "reply", alias, tokens)
        prior = match(doc, "speaker", "prior", alias, tokens)
        proposals = {}
        # Expand the scene pool without assuming a proposed speaker must be right.
        for dist, probs in enumerate([current, *recent]):
            for key_id, likelihood in probs.items():
                if likelihood >= 0.08 or dist < 4:
                    proposals.setdefault(key_id, dist)
        candidates = list(dict.fromkeys([*ids, *proposals]))
        confidence = max(current.values(), default=0)
        general = [
            confidence,
            sum(current.values()),
            len(current),
            len(candidates),
            len(ids),
            len(proposals),
            lost,
        ]
        for n in [2, 5, 12, 24]:
            general.extend(
                [
                    len(
                        {a for vals in recent[:n] for a, v in vals.items() if v >= 0.25}
                    ),
                    sum(max(vals.values(), default=0) for vals in recent[:n]),
                ]
            )
        voices = []
        empty = [0] * (114 if history else 112)
        for i, person in enumerate(candidates):
            prob = current.get(person, 0)
            past = [p.get(person, 0) for p in recent]
            cues = [
                person == native,
                person == next_guess,
                person == prior,
                prob,
                prob == confidence,
                confidence - prob,
                person == row["speaker"],
                i >= len(ids),
                proposals.get(person, 100),
                *past[:3],
                *([0] * (3 - len(past))),
            ]
            for n in [2, 4, 8, 16, 32, 64]:
                cues.extend([sum(past[:n]), max(past[:n], default=0)])
            voices.append([*(features[i] if i < len(ids) else empty), *general, *cues])
        memory.append(current)
        last = row
        yield key, candidates, voices
