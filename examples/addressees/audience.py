"""Predict fictional addressee sets. History mode is a separate online, given-speakers track."""

import itertools
import re
from collections import defaultdict, deque

import numpy as np

from graph import normalized


def roster(cast):
    exact = defaultdict(set)
    parts = defaultdict(set)
    for who, name in cast.items():
        tokens = normalized(name).split()
        exact[" ".join(tokens)].add(who)
        for part in tokens:
            if len(part) > 2 and part not in {
                "mrs",
                "the",
                "sir",
                "miss",
                "her",
                "his",
                "mr",
                "lady",
                "lord",
                "captain",
            }:
                parts[part].add(who)
    unique = {
        piece: next(iter(value)) for piece, value in parts.items() if len(value) == 1
    }
    return exact, unique


def resolve(doc, alias, token):
    line = doc["line"]
    raw = line.get("listener")
    forms = {normalized(raw)} if raw else set()
    for person in doc["cast"]:
        if person["id"] == raw:
            forms.update(map(normalized, person["aliases"]))
    hits = {s for form in forms for s in alias.get(form, ())}
    if len(hits) != 1:
        hits = {
            token[piece] for form in forms for piece in form.split() if piece in token
        }
    guess = next(iter(hits)) if len(hits) == 1 else None
    return guess, line.get("listener_confidence") or 0


def examples(rows, details, history):
    current_book = None
    for key, row in rows.items():
        doc = details[key]
        book = key.split("/")[0]
        if current_book != book:
            active = deque(maxlen=64)
            current_book = book
            alias, token = roster(row["cast"])
        speaker = row["speaker"]
        previous = row["previous"]
        line = doc["line"]
        guess, confidence = resolve(doc, alias, token)
        before, utterance, after = row["before"], row["turn"], row["after"]
        # A filtered-out turn may still supply the previous speaker.
        if previous is not None and (not active or active[-1] != previous):
            active.append(previous)
        recent = list(reversed(active)) if history else [previous]
        partners = [
            recipient
            for recipient in recent
            if recipient != speaker and recipient is not None
        ]
        positions = {}
        mentions = {}
        for side, passage in enumerate([before, utterance, after]):
            found = [token[w] for w in normalized(passage).split() if w in token]
            if not side:
                found = found[::-1]
            for j, recipient in enumerate(found):
                mentions.setdefault(recipient, [0, 0, 0])[side] += 1
                dist = positions.setdefault(recipient, [100, 100, 100])
                dist[side] = min(dist[side], j)
        candidates = list(dict.fromkeys([previous, guess, *partners, *mentions.keys()]))
        candidates = [
            person_id
            for person_id in candidates
            if person_id is not None and person_id != speaker
        ]
        if not candidates:
            active.append(speaker)
            yield key, [], []
            continue
        text = utterance.lower()
        gap = before.rsplit("”", 1)[-1].rsplit('"', 1)[-1]
        common = [
            previous == speaker,
            guess is not None,
            bool(line.get("supplied")),
            confidence,
            len(re.findall(r'[“”"]', before)),
            len(re.findall(r'[“”"]', after)),
            len(gap),
            len(text),
            "?" in text,
            "!" in text,
            bool(re.search(r"\b(?:both|all|everyone|anyone|each|everybody)\b", text)),
            bool(re.search(r"\b(?:sir|madam|miss|dear)\b", text)),
            len(mentions),
            len(row["cast"]),
            len(candidates),
        ]
        for n in [3, 6, 12, 32]:
            common.extend(
                [len(set(recent[:n]) - {speaker, None}), recent[:n].count(speaker)]
            )
        features = []
        for candidate in candidates:
            cue = [
                candidate == previous,
                candidate == guess,
                (confidence if candidate == guess else 0),
                candidate in mentions,
                *mentions.get(candidate, [0, 0, 0]),
                *positions.get(candidate, [100, 100, 100]),
                recent.index(candidate) if candidate in recent else 100,
                partners.index(candidate) if candidate in partners else 100,
            ]
            for n in [3, 6, 12, 32, 64]:
                cue.append(recent[:n].count(candidate))
            if history:
                cue.extend(
                    [
                        sum(
                            value == candidate and person_id == speaker
                            for person_id, value in itertools.pairwise(recent)
                        ),
                        sum(
                            value == speaker and person_id == candidate
                            for person_id, value in itertools.pairwise(recent)
                        ),
                    ]
                )
            features.append([*common, *cue])
        active.append(speaker)
        yield key, candidates, features


def predict_set(candidates, confidences):
    if not candidates:
        return []
    # A plug-in approximation to expected set F1 uses the total expected number of recipients.
    order = np.argsort(-confidences, kind="stable")
    value = confidences[order].cumsum() / (
        np.arange(1, len(order) + 1) + sum(confidences)
    )
    return [candidates[idx] for idx in order[: 1 + int(value.argmax())]]
