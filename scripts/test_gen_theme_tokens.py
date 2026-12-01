"""Unit tests for the theme token generator (scripts/lib/gen_theme_tokens.py)."""

import sys
from pathlib import Path
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent / "lib"))

import gen_theme_tokens as gen  # noqa: E402

ROOT_DEFAULTS = "".join(f"  --crosshook-{name}: 1px;\n" for name in gen.SKIP)


def model(body: str, extra: str = ""):
    """Builds a model from a :root body (SKIP tokens are pre-declared so the stale check passes)."""
    return gen.build_model(f":root {{\n{ROOT_DEFAULTS}{body}}}\n{extra}")


class GeneratorTest(unittest.TestCase):
    def test_var_chain_in_any_order_gets_its_kind(self):
        m = model(
            "  --crosshook-a: var(--crosshook-b);\n"
            "  --crosshook-b: var(--crosshook-c);\n"
            "  --crosshook-c: #fff;\n"
        )
        self.assertEqual({m.kinds[n] for n in ("a", "b", "c")}, {"color"})

    def test_fractional_seconds_become_whole_milliseconds(self):
        m = model("  --crosshook-t: 1.1s;\n")
        self.assertEqual(m.values[(0, "t")].expr, ("ms", 1100))

    def test_sub_millisecond_durations_fail(self):
        with self.assertRaises(gen.GenError):
            model("  --crosshook-t: 1.5ms;\n")

    def test_multi_line_selectors_are_normalised(self):
        m = model(
            "  --crosshook-x: 1px;\n",
            ":root[data-crosshook-theme='high-contrast']\n{\n  --crosshook-x: 2px;\n}\n",
        )
        rust = gen.write_rust(m, "variables.css")
        self.assertIn("    // :root[data-crosshook-theme='high-contrast']\n", rust)

    def test_specificity_orders_attribute_blocks_after_media_blocks(self):
        m = model(
            "  --crosshook-x: 1px;\n",
            ":root[data-crosshook-controller-mode='true'] { --crosshook-x: 3px; }\n"
            "@media (max-height: 820px) { :root { --crosshook-x: 2px; } }\n",
        )
        rust = gen.write_rust(m, "variables.css")
        self.assertLess(rust.index("// @media (max-height: 820px)"),
                        rust.index("// :root[data-crosshook-controller-mode='true']"))

    def test_color_mix_records_both_dependencies(self):
        m = model(
            "  --crosshook-a: #000;\n  --crosshook-b: #fff;\n"
            "  --crosshook-m: color-mix(in srgb, var(--crosshook-a) 25%, var(--crosshook-b));\n"
        )
        self.assertEqual(m.values[(0, "m")].deps, ("a", "b"))

    def test_rejects_what_it_cannot_represent(self):
        for body in (
            "  --crosshook-x: 1rem;\n",
            "  --crosshook-x: 0 1px 2px red, 0 2px 4px blue;\n",
            "  --crosshook-x: var(--crosshook-missing);\n",
            "  --crosshook-a: var(--crosshook-b);\n  --crosshook-b: var(--crosshook-a);\n",
            "  --crosshook-a: #fff;\n  --crosshook-b: 1px;\n"
            "  --crosshook-m: color-mix(in srgb, var(--crosshook-a) 50%, var(--crosshook-b));\n",
        ):
            with self.subTest(body=body), self.assertRaises(gen.GenError):
                model(body)

    def test_forced_colors_is_skipped_however_it_is_spaced(self):
        for media in ("(forced-colors: active)", "(forced-colors:active)", "( forced-colors : active )"):
            with self.subTest(media=media):
                m = model("  --crosshook-x: 1px;\n", f"@media {media} {{ :root {{ --crosshook-x: red; }} }}\n")
                self.assertEqual(len(m.blocks), 1)

    def test_color_mix_percentages_must_be_in_range(self):
        for mix in ("#000 120%, #fff", "#000 120%, #fff -20%", "#000 -5%, #fff"):
            with self.subTest(mix=mix), self.assertRaises(gen.GenError):
                model(f"  --crosshook-m: color-mix(in srgb, {mix});\n")
        model("  --crosshook-m: color-mix(in srgb, #000 35%, #fff);\n")

    def test_durations_must_fit_in_u32(self):
        with self.assertRaises(gen.GenError):
            model("  --crosshook-t: 4294967296ms;\n")
        model("  --crosshook-t: 4294967295ms;\n")

    def test_reserved_variant_names_fail(self):
        m = model("  --crosshook-color-self: #fff;\n")
        with self.assertRaises(gen.GenError):
            gen.write_rust(m, "variables.css")

    def test_no_spacing_tokens_still_writes_valid_rust(self):
        m = model("  --crosshook-x: 1px;\n")
        rust = gen.write_rust(m, "variables.css")
        self.assertNotIn("matches!(\n            self,\n        )", rust)
        self.assertIn("        false\n", rust)

    def test_more_blocks_than_the_resolver_supports_fail(self):
        extra = "".join(
            f"@media (max-width: {1000 + i}px) {{ :root {{ --crosshook-x: {i}px; }} }}\n"
            for i in range(gen.MAX_BLOCKS)
        )
        m = model("  --crosshook-x: 1px;\n", extra)
        with self.assertRaises(gen.GenError):
            gen.write_rust(m, "variables.css")

    def test_override_of_a_token_without_a_root_default_fails(self):
        with self.assertRaises(gen.GenError):
            model("", "@media (max-width: 900px) { :root { --crosshook-x: 1px; } }\n")


if __name__ == "__main__":
    unittest.main()
