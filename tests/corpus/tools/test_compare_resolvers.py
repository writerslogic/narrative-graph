import unittest

from compare_resolvers import Source, aliases, evaluate, interval, matches


class Comparison(unittest.TestCase):
    def test_alignment_recovers_maximum_cardinality_after_iou_preference(self):
        self.assertEqual(matches([[(0, 10)], [(0, 5)]], [[(0, 9)], [(5, 10)]]), {0: 1, 1: 0})
        self.assertEqual(matches([[(0, 10)]], [[(0, 4)], [(0, 5)]]), {0: 1})

    def test_scoring_keeps_misses_abstentions_and_empty_false_predictions(self):
        text = '🦊 “Yes.” “No.” “Wait!” “”'
        source = Source(text.encode())
        spans = []
        for quote in ('“Yes.”', '“No.”', '“Wait!”', '“”'):
            start = len(text[:text.index(quote)].encode())
            spans.append([start, start + len(quote.encode())])
        truth = {"identities": {"expected": ["Lina"]}, "quotes": [
            {"spans": [span], "speakers": ["expected"]} for span in spans[:3]
        ]}
        output = {
            "characters": [{"id": "lina", "aliases": ["Lina"]}],
            "dialogue": {"lines": [
                {"speaker": "lina", "spoken_spans": [spans[0]]},
                {"speaker": None, "spoken_spans": [spans[1]]},
                {"speaker": None, "spoken_spans": [spans[3]]},
            ]},
        }
        counts = evaluate(source, truth, output)
        self.assertEqual([counts[key] for key in (
            "eligible", "correct", "abstained", "missed_eligible", "false_detections")], [3, 1, 1, 1, 1])

    def test_canonical_alignment_does_not_use_quote_answers_or_choose_conflicting_aliases(self):
        people = [{"id": "generic", "aliases": ["Captain", "Lina"]},
                  {"id": "mixed", "aliases": ["Lina", "Ila"]}]
        self.assertEqual(aliases(people, {"a": ["Lina", "Captain"], "b": ["Ila", "Captain"]}),
                         {"generic": "a"})

    def test_bootstrap_resamples_complete_work_pairs(self):
        before = [{"eligible": 4, "correct": 2}, {"eligible": 50, "correct": 30}]
        after = [{"eligible": 4, "correct": 3}, {"eligible": 50, "correct": 40}]
        result = interval(before, after)
        self.assertEqual(result["correct_delta"], 11)
        self.assertEqual(result["relative_error_reduction_ci95"], [0.5, 0.5])
        self.assertEqual(result["accuracy_delta_ci95"], [0.2, 0.25])


if __name__ == "__main__":
    unittest.main()
