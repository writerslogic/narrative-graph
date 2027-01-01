"""Learn separate singleton and multi-recipient membership probabilities."""

import numpy as np
from sklearn.ensemble import (
    HistGradientBoostingClassifier,
    HistGradientBoostingRegressor,
)

from audience import predict_set
from context import surround
from scene import scene_examples
from uncertainty import soft_examples

# The group head reads the same leading features as the prototype: exchange
# cues, the first candidate’s features and the first scene-level cues.
SUMMARY_WIDTH = 52


def candidates(rows, docs, history, uncertain):
    source = soft_examples if uncertain else scene_examples
    for key, ids, values in source(rows, docs, history):
        extra = []
        if "left" in docs[key]:
            ids, values, extra = surround(
                docs[key], rows[key]["speaker"], ids, values, 153 if uncertain else 114
            )
        yield key, ids, values, extra


def encode(rows, docs, history, uncertain):
    features = []
    turns = []
    summary = []
    for key, ids, values, extra in candidates(rows, docs, history, uncertain):
        turns.append((key, ids))
        features.extend(values)
        summary.append(
            (values[0][:SUMMARY_WIDTH] if ids else [0] * SUMMARY_WIDTH) + extra
        )
    return np.asarray(features, np.float32), turns, np.asarray(summary, np.float32)


def fit_model(learner, X, Y):
    return learner(
        max_iter=100,
        max_leaf_nodes=15,
        min_samples_leaf=48,
        learning_rate=0.1,
        l2_regularization=2,
        early_stopping=False,
        random_state=11,
    ).fit(X, Y)


def group_cut(candidates, ps, pg, person, amount):
    # Average the conditional F1 approximations given one and multiple recipients.
    if not candidates:
        return []
    if not sum(ps):
        ps = np.ones(len(ps))
    solo = (1 - person) * ps / sum(ps)
    multi = person * pg
    best = -1
    chosen = None
    for k in range(1, len(candidates) + 1):
        utility = solo / (1 + k) + multi / (k + amount)
        order = np.argsort(-utility, kind="stable")[:k]
        value = utility[order].sum()
        if value > best:
            chosen = [candidates[z] for z in order]
            best = value
    return chosen


def infer(training, evaluation, training_labels, decoder):
    X, keys, train = training
    Q, turns, query = evaluation
    if {k for k, _ in keys} != training_labels.keys():
        raise ValueError("Training labels and inputs differ")
    y = np.asarray(
        [
            int(person in training_labels[k]["targets"])
            for k, ids in keys
            for person in ids
        ]
    )
    if not len(X) or not len(Q):
        raise ValueError("No candidates in the partition")
    if decoder == "group":
        sizes = np.asarray([len(training_labels[k]["targets"]) for k, _ in keys])
        group = sizes >= 2
        mask = np.repeat(group, [len(ids) for _, ids in keys])
        mix = fit_model(HistGradientBoostingClassifier, train, group).predict_proba(
            query
        )[:, 1]
        counts = (
            fit_model(HistGradientBoostingRegressor, train[group], sizes[group])
            .predict(query)
            .clip(2)
        )
        single = fit_model(
            HistGradientBoostingClassifier, X[~mask], y[~mask]
        ).predict_proba(Q)[:, 1]
        multiple = fit_model(
            HistGradientBoostingClassifier, X[mask], y[mask]
        ).predict_proba(Q)[:, 1]
    else:
        confidence = fit_model(HistGradientBoostingClassifier, X, y).predict_proba(Q)[
            :, 1
        ]
    start = 0
    for i, (key, ids) in enumerate(turns):
        sel = slice(start, start + len(ids))
        start += len(ids)
        if decoder == "group":
            result = group_cut(ids, single[sel], multiple[sel], mix[i], counts[i])
        else:
            result = predict_set(ids, confidence[sel])
        yield {"id": key, "predicted": result}
