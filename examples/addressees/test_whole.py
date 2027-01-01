from unittest import TestCase

import numpy as np

from rank import encode
from read import propose, turns
from speakers import inferred_rows
from whole import project


def fixture():
    data = "“Why?” “Wait!”".encode()
    lines = [
        {
            "speaker": actor,
            "listener": None,
            "tag_span": None,
            "confidence": 0.9,
            "supplied": False,
            "span": span,
            "spoken_spans": [span],
        }
        for actor, span in [("Nora", [0, 10]), ("Dave", [11, len(data)])]
    ]
    doc = {
        "characters": [
            {"id": name, "aliases": [name]} for name in ("Nora", "Dave", "Lee")
        ],
        "dialogue": {"lines": lines},
    }
    return data, {
        "read": {"document": doc, "gaps": []},
        "turns": [
            {"line": line, "addressees": ["Lee"] if i else []}
            for i, line in enumerate(lines)
        ],
    }


class ManuscriptTest(TestCase):
    def test_future_group_is_available_without_future_labels(self):
        data, doc = fixture()
        queries = list(turns(data, doc))
        evidence = {d["id"]: d for d in project(data, doc, queries)}
        inputs = {r["id"]: r for r, spans in queries}

        def encode_auto():
            return encode(dict(inferred_rows(inputs, evidence)), evidence, True, False)

        X, options, group = encode_auto()
        self.assertEqual(set(options[0][1]), {"Dave", "Lee"})
        self.assertEqual(evidence[options[1][0]]["left"][0][0], "Nora")
        for row in inputs.values():
            row.update(speaker="Lee", previous="Lee")
        Y, same, summary = encode_auto()
        self.assertEqual(options, same)
        np.testing.assert_array_equal(X, Y)
        np.testing.assert_array_equal(group, summary)

    def test_missing_dialogue_only_abstains_on_a_complete_read(self):
        data, scene = fixture()
        scene["turns"] = []
        scene["read"]["document"]["dialogue"]["lines"] = []
        self.assertEqual(list(propose(None, data, scene)), [])
        scene["read"]["gaps"] = [{"span": [0, len(data)]}]
        with self.assertRaises(ValueError):
            list(propose(None, data, scene))

    def test_no_characters_preserves_turns_and_reports_empty_proposals(self):
        data, scene = fixture()
        doc = scene["read"]["document"]
        doc["characters"] = []
        for turn in scene["turns"]:
            turn["line"]["speaker"] = None
            turn["addressees"] = []
        results = list(propose(None, data, scene))
        self.assertEqual(
            [item["span"] for item in results],
            [line["span"] for line in doc["dialogue"]["lines"]],
        )
        self.assertTrue(all(item["proposed_addressees"] == [] for item in results))

    def test_reject_incomplete_or_hinted_document(self):
        data, doc = fixture()
        queries = list(turns(data, doc))
        doc["read"]["gaps"] = [{"span": [3, 6]}]
        with self.assertRaises(ValueError):
            list(project(data, doc, queries))
        doc["read"]["gaps"] = []
        doc["turns"][1]["line"]["supplied"] = True
        with self.assertRaises(ValueError):
            list(project(data, doc, queries))

    def test_neighborhood_only_candidate_with_uncertain_speaker(self):
        data, doc = fixture()
        row, spans = next(turns(data, doc))
        row.update(speaker=None, previous=None, choices={})
        evidence = next(project(data, doc, [(row, spans)]))
        evidence["line"] = {}
        evidence["reply"] = {}
        evidence["current"] = []
        for uncertain in (True, False):
            query = encode({row["id"]: row}, {row["id"]: evidence}, True, uncertain)
            self.assertEqual(set(query[1][0][1]), {"Dave", "Lee"})
            self.assertEqual(len(query[0]), 2)
