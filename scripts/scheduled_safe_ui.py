#!/usr/bin/env python3
"""Select real, headless egui interaction tests for scheduled safe UAT.

The matrix is intentionally finite and deterministic.  It rotates test cases,
not fixture payloads: each case exercises a different rendered view or user
interaction sequence.  The tests are headless egui checks for this native
desktop app; they are not desktop-window or mobile E2E.
"""
from __future__ import annotations

import argparse
import json
from typing import Iterable

BASELINE = {
    "every_page_survives_extreme_resizes_with_empty_and_rich_data",
    "every_safe_control_on_every_page_responds",
    "toolbar_menu_help_palette_and_compact_toggle_work",
    "view_language_changes_navigation_in_both_layouts",
    "every_page_renders_at_compact_and_expanded_widths",
}

# Six groups make the rotation finite and auditable.  Every entry is an actual
# test selector with a distinct UI case/interaction path, not a payload alias.
GROUPS = (
    (
        "resize-layout",
        (
            "every_page_survives_extreme_resizes_with_empty_and_rich_data",
            "every_page_renders_at_compact_and_expanded_widths",
            "dense_overview_renders_without_id_collisions",
        ),
    ),
    (
        "safe-controls-navigation",
        (
            "every_safe_control_on_every_page_responds",
            "expanded_sidebar_navigates_to_every_page",
            "compact_subpage_ribbon_switches_hardware_pages_with_one_click",
        ),
    ),
    (
        "toolbar-localization",
        (
            "toolbar_menu_help_palette_and_compact_toggle_work",
            "view_language_changes_navigation_in_both_layouts",
            "quick_jump_matches_localized_navigation_and_english_aliases",
            "every_page_renders_in_all_three_locales_without_id_collisions",
        ),
    ),
    (
        "overview-and-settings",
        (
            "compact_overview_shows_system_readings_in_the_first_scroll_view",
            "overview_copies_the_rig_summary",
            "hostile_settings_are_sanitized_and_still_render",
            "hardware_components_stay_in_their_own_pages",
        ),
    ),
    (
        "thermal-and-keyboard",
        (
            "thermals_selects_and_clears_additional_comparison_sensors",
            "quick_jump_opens_a_temperature_sensor_with_the_keyboard",
            "quick_jump_ime_commit_does_not_open_the_highlighted_page",
            "dashboard_navigation_opens_settings_without_starting_a_check",
        ),
    ),
    (
        "page-model-integrity",
        (
            "every_page_label_roundtrips_through_from_label",
            "workspaces_cover_every_page_without_duplication",
            "run_mode_settings_roundtrip",
        ),
    ),
)


def slot_groups(suite: str, slot: int) -> tuple[int, ...]:
    if suite == "core":
        return (slot % len(GROUPS),)
    if suite == "full":
        # Two adjacent groups per hourly run; advancing by two means three
        # hourly slots cover all six groups without repeating a pair first.
        first = (slot * 2) % len(GROUPS)
        return (first, (first + 1) % len(GROUPS))
    raise ValueError(f"unknown suite: {suite}")


def selected_tests(suite: str, slot: int) -> list[str]:
    indexes = slot_groups(suite, slot)
    return list(dict.fromkeys(test for index in indexes for test in GROUPS[index][1]))


def verify_cycle() -> None:
    union = set().union(*(set(selected_tests("core", slot)) for slot in range(len(GROUPS))))
    missing = BASELINE - union
    if missing:
        raise AssertionError(f"rotation does not cover baseline safe checks: {sorted(missing)}")
    if len(union) < len(BASELINE):
        raise AssertionError("rotation must include more than the original fixed selector set")
    if any("stress" in test or "diskbench" in test or "smart" in test for test in union):
        raise AssertionError("unsafe workload selector accidentally entered safe rotation")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--suite", choices=("core", "full"), required=True)
    parser.add_argument("--slot", type=int, required=True)
    parser.add_argument("--verify-cycle", action="store_true")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    verify_cycle()
    tests = selected_tests(args.suite, args.slot)
    payload = {
        "suite": args.suite,
        "slot": args.slot,
        "cycle_length": len(GROUPS),
        "groups": [GROUPS[index][0] for index in slot_groups(args.suite, args.slot)],
        "tests": tests,
        "scope": "headless egui safe UI checks only; not desktop/mobile E2E",
    }
    if args.verify_cycle:
        payload["cycle_verified"] = True
    if args.json:
        print(json.dumps(payload, sort_keys=True))
    else:
        print("# " + json.dumps(payload, sort_keys=True))
        print("\n".join(tests))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
