import unittest

import scheduled_safe_ui


class ScheduledSafeUiTests(unittest.TestCase):
    def test_core_cycle_covers_baseline_and_additional_cases(self):
        scheduled_safe_ui.verify_cycle()
        union = set().union(
            *(set(scheduled_safe_ui.selected_tests("core", slot)) for slot in range(len(scheduled_safe_ui.GROUPS)))
        )
        self.assertTrue(scheduled_safe_ui.BASELINE <= union)
        self.assertGreater(len(union), len(scheduled_safe_ui.BASELINE))

    def test_full_uses_adjacent_groups_and_three_hour_cycle_covers_all_groups(self):
        selected = set().union(
            *(set(scheduled_safe_ui.selected_tests("full", slot)) for slot in range(3))
        )
        expected = set().union(*(set(group) for _, group in scheduled_safe_ui.GROUPS))
        self.assertEqual(selected, expected)
        self.assertEqual(scheduled_safe_ui.slot_groups("full", 0), (0, 1))
        self.assertEqual(scheduled_safe_ui.slot_groups("full", 2), (4, 5))

    def test_no_unsafe_workload_selectors(self):
        all_tests = set().union(
            *(set(scheduled_safe_ui.selected_tests("core", slot)) for slot in range(len(scheduled_safe_ui.GROUPS)))
        )
        self.assertFalse(any("stress" in test or "diskbench" in test or "smart" in test for test in all_tests))


if __name__ == "__main__":
    unittest.main()
