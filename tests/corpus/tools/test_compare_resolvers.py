import unittest

from compare_resolvers import Source, aliases, attach_shortlists, evaluate, interval, matches, paired_assignments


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
                {"speaker": "lina", "spoken_spans": [spans[0]], "candidates": ["lina", None]},
                {"speaker": None, "spoken_spans": [spans[1]], "candidates": [None]},
                {"speaker": None, "spoken_spans": [spans[3]], "candidates": ["lina"]},
            ]},
        }
        correct_groups = set()
        counts = evaluate(source, truth, output, correct_groups=correct_groups)
        self.assertEqual([counts[key] for key in (
            "eligible", "correct", "abstained", "missed_eligible", "false_detections")], [3, 1, 1, 1, 1])
        self.assertEqual(correct_groups, {0})
        self.assertEqual([counts[key] for key in (
            "candidate_covered", "abstained_without_candidate", "shortlists", "shortlisted_identities"
        )], [1, 1, 3, 2])

    def test_paired_assignments_stay_work_local_and_capture_replacements(self):
        before = [{0, 2}, {1}]
        after = [{0, 1}, {2}]
        self.assertEqual(paired_assignments(before, after), {"retained": 1, "lost": 2, "newly_correct": 2})

    def test_missing_trace_is_distinct_from_abstention_without_a_candidate(self):
        lines = [{"span": [0, 5]}]
        with self.assertRaisesRegex(ValueError, "missing speaker trace"):
            attach_shortlists(lines, {"quotes": []})
        attach_shortlists(lines, {"quotes": [{"span": [0, 5], "candidates": [[None, []]]}]})
        self.assertEqual(lines[0]["candidates"], [None])

    def test_an_unmapped_profile_does_not_mask_another_profiles_known_alias(self):
        unknown = {"id": "courier", "aliases": []}
        named = {"id": "character_1", "aliases": ["Courier", "Lina"]}
        for profiles in ([unknown, named], [named, unknown]):
            self.assertEqual(aliases(profiles, {"a": ["Lina"]}), {"character_1": "a"})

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
