"""Generate the native theme tokens (`theme/tokens.rs`) from Classic's `variables.css` (M1-14).

Run through `scripts/gen-theme-tokens.sh`; this module holds the CSS reading and Rust writing.

Every `--crosshook-*` custom property becomes a typed token of one kind (colour, length,
duration or shadow), or is listed in SKIP with the reason the native theme does not carry it.
A value the generator does not understand fails the run, so a new Classic token is either
handled on purpose or skipped on purpose.

The CSS blocks are emitted in cascade order: specificity first (`:root` is 0,1,0 and
`:root[data-…]` is 0,2,0), then source order, so the Rust resolver can apply them in turn and
get the browser's answer. `var()` and `color-mix()` stay expressions and are resolved at run time
after every matching block is applied, as custom properties are.
"""

from __future__ import annotations

import re
import sys
from decimal import Decimal
from dataclasses import dataclass, field
from pathlib import Path

PREFIX = "--crosshook-"

# Classic tokens the native theme does not carry, with the reason.
SKIP = {
    "font-body": "embedded Inter replaces the CSS font stack (theme/fonts.rs)",
    "font-mono": "embedded JetBrains Mono replaces the CSS font stack (theme/fonts.rs)",
    "color-accent-rgb": "channel triplet for CSS rgba(); native code uses ColorToken::Accent",
    "settings-grid-columns": "CSS grid template; the native Settings layout (M3-06) owns it",
    "community-toolbar-columns": "CSS grid template; the native Community layout (M4-01) owns it",
    "custom-env-fields-columns": "CSS grid template; the native environment editor (M3-01) owns it",
    "library-card-aspect": "CSS aspect-ratio; the native Library grid (M2-01) owns it",
}

# Media blocks the native theme does not mirror, with the reason.
SKIP_MEDIA = {
    "(forced-colors: active)": "CSS system colours; OS high-contrast detection is M1-46",
}

KINDS = ("color", "length", "duration", "shadow")
U32_MAX = 2**32 - 1
# `breakpoint_signature` in resolve.rs keeps one bit per block in a u64.
MAX_BLOCKS = 64
# Rust keywords a PascalCase variant could collide with.
RESERVED_VARIANTS = {"Self"}
SPACING_WORDS = ("padding", "gap", "margin", "offset")

NUM = r"-?\d+(?:\.\d+)?"


class GenError(Exception):
    """A problem in variables.css the generator refuses to guess about."""


@dataclass(frozen=True)
class Condition:
    high_contrast: bool = False
    controller_mode: bool = False
    max_width: int | None = None
    max_height: int | None = None


@dataclass
class Block:
    selector: str
    media: str | None
    condition: Condition
    specificity: int
    order: int
    decls: list[tuple[str, str]] = field(default_factory=list)

    def source(self) -> str:
        return f"@media {self.media} {{ {self.selector} }}" if self.media else self.selector


# ── CSS reading ──────────────────────────────────────────────────────────────


def strip_comments(css: str) -> str:
    return re.sub(r"/\*.*?\*/", "", css, flags=re.S)


def split_top(text: str, sep: str) -> list[str]:
    """Splits on `sep` outside parentheses."""
    parts, depth, cur = [], 0, []
    for ch in text:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        if ch == sep and depth == 0:
            parts.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    parts.append("".join(cur))
    return parts


def read_rules(text: str) -> list[tuple[str, str]]:
    """Top-level `prelude { body }` pairs; bodies keep their nested braces."""
    rules, i = [], 0
    while True:
        open_at = text.find("{", i)
        if open_at < 0:
            if text[i:].strip():
                raise GenError(f"unexpected text outside a rule: {text[i:].strip()[:40]!r}")
            return rules
        depth, j = 1, open_at + 1
        while depth:
            if j >= len(text):
                raise GenError("unbalanced braces")
            depth += {"{": 1, "}": -1}.get(text[j], 0)
            j += 1
        rules.append((text[i:open_at].strip(), text[open_at + 1 : j - 1]))
        i = j


def selector_condition(selector: str) -> tuple[Condition, int]:
    attrs = {
        ":root": Condition(),
        ":root[data-crosshook-theme='high-contrast']": Condition(high_contrast=True),
        ":root[data-crosshook-controller-mode='true']": Condition(controller_mode=True),
    }
    if selector not in attrs:
        raise GenError(f"unsupported selector {selector!r}")
    return attrs[selector], 1 + selector.count("[")


def media_condition(media: str) -> Condition:
    m = re.fullmatch(r"\(\s*max-(width|height)\s*:\s*(\d+)px\s*\)", media)
    if not m:
        raise GenError(f"unsupported media query {media!r}")
    size = int(m.group(2))
    return Condition(max_width=size) if m.group(1) == "width" else Condition(max_height=size)


def merge(a: Condition, b: Condition) -> Condition:
    return Condition(
        high_contrast=a.high_contrast or b.high_contrast,
        controller_mode=a.controller_mode or b.controller_mode,
        max_width=a.max_width if b.max_width is None else b.max_width,
        max_height=a.max_height if b.max_height is None else b.max_height,
    )


def read_decls(body: str) -> list[tuple[str, str]]:
    decls = []
    for raw in split_top(body, ";"):
        raw = " ".join(raw.split())
        if not raw:
            continue
        name, sep, value = raw.partition(":")
        if not sep:
            raise GenError(f"not a declaration: {raw!r}")
        name, value = name.strip(), value.strip()
        if name.startswith("--"):
            if not name.startswith(PREFIX):
                raise GenError(f"custom property {name} lacks the {PREFIX} prefix")
            decls.append((name[len(PREFIX) :], value))
    return decls


def read_blocks(css: str) -> list[Block]:
    blocks: list[Block] = []
    for prelude, body in read_rules(strip_comments(css)):
        if prelude.startswith("@media"):
            media = " ".join(prelude[len("@media") :].split())
            media = re.sub(r"\s*:\s*", ": ", media)
            media = re.sub(r"\(\s*", "(", re.sub(r"\s*\)", ")", media))
            if media in SKIP_MEDIA:
                continue
            outer = media_condition(media)
            for selector, inner in read_rules(body):
                selector = " ".join(selector.split())
                cond, spec = selector_condition(selector)
                blocks.append(
                    Block(selector, media, merge(cond, outer), spec, len(blocks), read_decls(inner))
                )
        else:
            selector = " ".join(prelude.split())
            cond, spec = selector_condition(selector)
            blocks.append(Block(selector, None, cond, spec, len(blocks), read_decls(body)))
    if not blocks or blocks[0].selector != ":root" or blocks[0].media:
        raise GenError("variables.css must start with the :root defaults")
    return blocks


# ── Values ───────────────────────────────────────────────────────────────────


@dataclass(frozen=True)
class Rgba:
    r: int
    g: int
    b: int
    a: float
    #: `a` comes from an 8-bit hex alpha (`#rrggbbaa`), which four decimals cannot be exact
    #: about: `n / 255` is written rounded, as every 8-bit alpha in CSS is.
    alpha_from_u8: bool = False

    def rust(self) -> str:
        return (
            f"rgba8(0x{self.r:02x}, 0x{self.g:02x}, 0x{self.b:02x}, "
            f"{fmt_float(self.a, rounded=self.alpha_from_u8)})"
        )


def fmt_float(value: float, *, rounded: bool = False) -> str:
    """`value` with at most four decimals.

    Fails when four decimals would not be exact, so a value the generator cannot represent is
    never written silently rounded; `rounded` allows it (an 8-bit hex alpha).
    """
    if not rounded and round(value, 4) != value:
        raise GenError(f"{value!r} needs more than four decimals")
    text = f"{value:.4f}".rstrip("0")
    return text + "0" if text.endswith(".") else text


def parse_color_literal(value: str) -> Rgba | None:
    v = value.lower()
    if v == "transparent":
        return Rgba(0, 0, 0, 0.0)
    m = re.fullmatch(r"#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})", v)
    if m:
        h = m.group(1)
        if len(h) == 3:
            h = "".join(c * 2 for c in h)
        if len(h) == 8:
            return Rgba(int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), int(h[6:8], 16) / 255,
                        alpha_from_u8=True)
        return Rgba(int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), 1.0)
    m = re.fullmatch(rf"rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*({NUM})\s*)?\)", v)
    if m:
        channels = [int(m.group(i)) for i in (1, 2, 3)]
        if any(c > 255 for c in channels):
            raise GenError(f"colour channel out of range in {value!r}")
        alpha = float(m.group(4)) if m.group(4) is not None else 1.0
        if not 0.0 <= alpha <= 1.0:
            raise GenError(f"alpha out of range in {value!r}")
        return Rgba(*channels, alpha)
    return None


def var_ref(value: str) -> str | None:
    m = re.fullmatch(r"var\(\s*--crosshook-([a-z0-9-]+)\s*\)", value)
    return m.group(1) if m else None


def px(text: str) -> float | None:
    m = re.fullmatch(rf"({NUM})(px)?", text)
    if not m or (m.group(2) is None and float(m.group(1)) != 0):
        return None
    return float(m.group(1))


@dataclass(frozen=True)
class Value:
    """A parsed declaration: its kind, the tokens it reads (`deps`), and `expr`.

    `expr` is a tagged tuple (the first item names the kind of value); `rust_expr` turns it
    into the Rust expression `tokens.rs` holds.
    """

    kind: str | None  # None: a bare var() whose kind comes from its target
    deps: tuple[str, ...]
    expr: tuple


def parse_color_operand(text: str) -> tuple:
    text = text.strip()
    ref = var_ref(text)
    if ref:
        return ("var", ref)
    lit = parse_color_literal(text)
    if lit:
        return ("lit", lit)
    raise GenError(f"unsupported color-mix operand {text!r}")


def parse_value(name: str, value: str) -> Value:
    ref = var_ref(value)
    if ref:
        return Value(None, (ref,), ("var", ref))
    lit = parse_color_literal(value)
    if lit:
        return Value("color", (), ("lit", lit))
    m = re.fullmatch(r"color-mix\(\s*in\s+srgb\s*,(.*)\)", value)
    if m:
        args = split_top(m.group(1), ",")
        if len(args) != 2:
            raise GenError(f"--crosshook-{name}: color-mix needs two colours")
        first = re.fullmatch(rf"(.*?)\s+({NUM})%", args[0].strip())
        if not first:
            raise GenError(f"--crosshook-{name}: color-mix needs a percentage on the first colour")
        second = re.fullmatch(rf"(.*?)(?:\s+({NUM})%)?", args[1].strip())
        # Through `Decimal`, so a weight that is exact in decimal (`0.07%` = 0.0007) is not
        # rejected by `fmt_float` for the binary error of a float division.
        pct = float(Decimal(first.group(2)) / 100)
        supplied = [pct] + (
            [float(Decimal(second.group(2)) / 100)] if second.group(2) is not None else []
        )
        if any(not 0.0 <= p <= 1.0 for p in supplied):
            raise GenError(f"--crosshook-{name}: color-mix percentages must be within 0%..100%")
        if second.group(2) is not None and abs(float(second.group(2)) / 100 - (1 - pct)) > 1e-9:
            raise GenError(f"--crosshook-{name}: color-mix percentages must add up to 100%")
        a, b = parse_color_operand(first.group(1)), parse_color_operand(second.group(1))
        deps = tuple(op[1] for op in (a, b) if op[0] == "var")
        return Value("color", deps, ("mix", a, pct, b))
    length = px(value)
    if length is not None:
        return Value("length", (), ("px", length))
    m = re.fullmatch(rf"({NUM})(ms|s)", value)
    if m:
        ms = Decimal(m.group(1)) * (1000 if m.group(2) == "s" else 1)
        if ms < 0 or ms != ms.to_integral_value():
            raise GenError(f"--crosshook-{name}: durations must be whole milliseconds")
        if ms > U32_MAX:
            raise GenError(f"--crosshook-{name}: duration does not fit in u32 milliseconds")
        return Value("duration", (), ("ms", int(ms)))
    parts = value.split(" ", 4)
    if len(parts) >= 4:
        nums = []
        rest = parts
        while rest and px(rest[0]) is not None and len(nums) < 4:
            nums.append(px(rest[0]))
            rest = rest[1:]
        color = parse_color_literal(" ".join(rest)) if rest else None
        if color and len(nums) in (3, 4):
            x, y, blur = nums[:3]
            spread = nums[3] if len(nums) == 4 else 0.0
            if blur < 0:
                raise GenError(f"--crosshook-{name}: negative shadow blur")
            return Value("shadow", (), ("shadow", x, y, blur, spread, color))
    raise GenError(
        f"--crosshook-{name}: unsupported value {value!r}; teach "
        "scripts/lib/gen_theme_tokens.py its kind or add it to SKIP with a reason"
    )


# ── Model ────────────────────────────────────────────────────────────────────


@dataclass
class Model:
    blocks: list[Block]
    values: dict[tuple[int, str], Value]
    kinds: dict[str, str]
    order: list[str]  # token names in first-declaration order


def build_model(css: str) -> Model:
    blocks = read_blocks(css)
    declared = {name for block in blocks for name, _ in block.decls}
    stale = sorted(set(SKIP) - declared)
    if stale:
        raise GenError(f"SKIP lists tokens variables.css no longer declares: {', '.join(stale)}")
    root_names = [name for name, _ in blocks[0].decls]
    for block in blocks[1:]:
        for name, _ in block.decls:
            if name not in root_names and name not in SKIP:
                raise GenError(
                    f"--crosshook-{name} is declared only under {block.source()}; "
                    "give it a :root default"
                )
    values: dict[tuple[int, str], Value] = {}
    for block in blocks:
        seen = set()
        for name, raw in block.decls:
            if name in seen:
                raise GenError(f"--crosshook-{name} is declared twice in {block.source()}")
            seen.add(name)
            if name in SKIP:
                continue
            value = parse_value(name, raw)
            for dep in value.deps:
                if dep in SKIP:
                    raise GenError(f"--crosshook-{name} reads skipped token --crosshook-{dep}")
                if dep not in declared:
                    raise GenError(f"--crosshook-{name} reads undeclared --crosshook-{dep}")
            values[(block.order, name)] = value
    kinds = infer_kinds(values)
    check_cycles(values)
    order = [name for name in root_names if name not in SKIP]
    return Model(blocks, values, kinds, order)


def infer_kinds(values: dict[tuple[int, str], Value]) -> dict[str, str]:
    kinds: dict[str, str] = {}
    refs: dict[str, set[str]] = {}
    for (_, name), value in values.items():
        if value.kind:
            if kinds.setdefault(name, value.kind) != value.kind:
                raise GenError(f"--crosshook-{name} is both {kinds[name]} and {value.kind}")
            if value.expr[0] == "mix":
                for dep in value.deps:
                    refs.setdefault(dep, set()).add("color")
        else:
            refs.setdefault(name, set()).add(f"var:{value.deps[0]}")
    while True:
        known = len(kinds)
        for name, wants in refs.items():
            for want in wants:
                if want.startswith("var:"):
                    target = kinds.get(want[4:])
                    if target and kinds.setdefault(name, target) != target:
                        raise GenError(f"--crosshook-{name} mixes {kinds[name]} and {target}")
                elif kinds.setdefault(name, want) != want:
                    raise GenError(f"--crosshook-{name} is used as {want} but is {kinds[name]}")
        if len(kinds) == known:
            break
    for (_, name), value in values.items():
        if name not in kinds:
            raise GenError(f"--crosshook-{name}: cannot tell its kind")
        for dep in value.deps:
            if kinds.get(dep) != kinds[name]:
                raise GenError(f"--crosshook-{name} ({kinds[name]}) reads --crosshook-{dep}")
    return kinds


def check_cycles(values: dict[tuple[int, str], Value]) -> None:
    graph: dict[str, set[str]] = {}
    for (_, name), value in values.items():
        graph.setdefault(name, set()).update(value.deps)
    state: dict[str, int] = {}

    def visit(node: str, path: list[str]) -> None:
        if state.get(node) == 2:
            return
        if state.get(node) == 1:
            raise GenError("var() cycle: " + " -> ".join(path + [node]))
        state[node] = 1
        for dep in sorted(graph.get(node, ())):
            visit(dep, path + [node])
        state[node] = 2

    for node in sorted(graph):
        visit(node, [])


# ── Rust writing ─────────────────────────────────────────────────────────────

ENUMS = {
    "color": ("ColorToken", "color-", "Colour tokens."),
    "length": ("LengthToken", "", "Length tokens, in logical pixels before UI scale and density."),
    "duration": ("DurationToken", "", "Transition and animation durations."),
    "shadow": ("ShadowToken", "shadow-", "Static container shadows (no blur filters)."),
}


def variant(name: str, kind: str) -> str:
    prefix = ENUMS[kind][1]
    if prefix and name.startswith(prefix):
        name = name[len(prefix) :]
    return "".join(part[:1].upper() + part[1:] for part in name.split("-"))


def rust_color_operand(op: tuple) -> str:
    if op[0] == "var":
        return f"&ColorExpr::Var(ColorToken::{variant(op[1], 'color')})"
    return f"&ColorExpr::Lit({op[1].rust()})"


def rust_expr(value: Value, kind: str) -> str:
    tag = value.expr[0]
    if tag == "var":
        enum = ENUMS[kind][0]
        wrapper = {"color": "ColorExpr", "length": "LengthExpr", "duration": "DurationExpr",
                   "shadow": "ShadowExpr"}[kind]
        return f"{wrapper}::Var({enum}::{variant(value.expr[1], kind)})"
    if tag == "lit":
        return f"ColorExpr::Lit({value.expr[1].rust()})"
    if tag == "mix":
        _, a, pct, b = value.expr
        return (f"ColorExpr::Mix({rust_color_operand(a)}, {fmt_float(pct)}, "
                f"{rust_color_operand(b)})")
    if tag == "px":
        return f"LengthExpr::Px({fmt_float(value.expr[1])})"
    if tag == "ms":
        return f"DurationExpr::Ms({value.expr[1]})"
    if tag == "shadow":
        _, x, y, blur, spread, color = value.expr
        return (f"ShadowExpr::Lit(ShadowLit {{ x: {fmt_float(x)}, y: {fmt_float(y)}, "
                f"blur: {fmt_float(blur)}, spread: {fmt_float(spread)}, color: {color.rust()} }})")
    raise AssertionError(tag)


def rust_condition(cond: Condition) -> str:
    def opt(v: int | None) -> str:
        return "None" if v is None else f"Some({v})"

    return (f"Condition {{ high_contrast: {str(cond.high_contrast).lower()}, "
            f"controller_mode: {str(cond.controller_mode).lower()}, "
            f"max_width: {opt(cond.max_width)}, max_height: {opt(cond.max_height)} }}")


def write_rust(model: Model, source_rel: str) -> str:
    out = [
        f"// @generated by scripts/gen-theme-tokens.sh from {source_rel} — do not edit;",
        "// rerun the script instead. Skipped Classic tokens and why:",
    ]
    for name in sorted(SKIP):
        out.append(f"//   --crosshook-{name}: {SKIP[name]}")
    for media in sorted(SKIP_MEDIA):
        out.append(f"//   @media {media}: {SKIP_MEDIA[media]}")
    out += [
        "",
        "use super::value::{rgba8, Block, ColorExpr, Condition, DurationExpr, LengthExpr, "
        "ShadowExpr, ShadowLit};",
    ]
    by_kind = {kind: [n for n in model.order if model.kinds[n] == kind] for kind in KINDS}
    for kind in KINDS:
        enum, _, doc = ENUMS[kind]
        names = by_kind[kind]
        variants = [variant(n, kind) for n in names]
        for name, var in zip(names, variants):
            if var in RESERVED_VARIANTS or not re.fullmatch(r"[A-Z][A-Za-z0-9]*", var):
                raise GenError(f"--crosshook-{name}: variant name {var!r} is not a valid Rust identifier")
        dupes = sorted({v for v in variants if variants.count(v) > 1})
        if dupes:
            raise GenError(f"{enum} variant names collide: {', '.join(dupes)}")
        out += ["", f"/// {doc}", "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]",
                f"pub enum {enum} {{"]
        for name, var in zip(names, variants):
            out += [f"    /// `--crosshook-{name}`", f"    {var},"]
        out += ["}", "", f"impl {enum} {{", f"    /// Every {enum}, in declaration order.",
                f"    pub const ALL: [{enum}; {len(names)}] = ["]
        out += [f"        {enum}::{var}," for var in variants]
        out += ["    ];", "", "    /// The Classic CSS custom property this token mirrors.",
                "    pub const fn css_name(self) -> &'static str {", "        match self {"]
        out += [f"            {enum}::{var} => \"--crosshook-{name}\"," for name, var in zip(names, variants)]
        out += ["        }", "    }"]
        if kind == "length":
            spacing = [var for name, var in zip(names, variants)
                       if any(word in name.split("-") for word in SPACING_WORDS)]
            out += ["", "    /// Whether density scales this token (paddings, gaps, margins and offsets).",
                    "    pub const fn is_spacing(self) -> bool {"]
            if spacing:
                out += ["        matches!(", "            self,"]
                out += [f"            {'| ' if i else ''}{enum}::{var}" for i, var in enumerate(spacing)]
                out += ["        )"]
            else:
                out += ["        let _ = self;", "        false"]
            out += ["    }"]
        out += ["}"]
    if len(model.blocks) > MAX_BLOCKS:
        raise GenError(f"{len(model.blocks)} CSS blocks; the resolver supports at most {MAX_BLOCKS}")
    blocks = sorted(model.blocks, key=lambda b: (b.specificity, b.order))
    out += ["", "/// Classic's CSS blocks in cascade order (specificity, then source order).",
            "pub(super) const BLOCKS: &[Block] = &["]
    for block in blocks:
        out += ["    // " + block.source(), "    Block {", f"        when: {rust_condition(block.condition)},"]
        for kind, field_name in (("color", "colors"), ("length", "lengths"),
                                 ("duration", "durations"), ("shadow", "shadows")):
            entries = []
            for name, _ in block.decls:
                if name in SKIP or model.kinds[name] != kind:
                    continue
                value = model.values[(block.order, name)]
                entries.append(f"            ({ENUMS[kind][0]}::{variant(name, kind)}, "
                               f"{rust_expr(value, kind)}),")
            out += [f"        {field_name}: &[", *entries, "        ],"] if entries else [f"        {field_name}: &[],"]
        out += ["    },"]
    out += ["];", ""]
    return "\n".join(out)


def main(argv: list[str]) -> int:
    if len(argv) != 4:
        print("usage: gen_theme_tokens.py <variables.css> <output.rs> <source label>", file=sys.stderr)
        return 2
    css_path, out_path, label = Path(argv[1]), Path(argv[2]), argv[3]
    try:
        model = build_model(css_path.read_text(encoding="utf-8"))
        rust = write_rust(model, label)
    except GenError as error:
        print(f"gen-theme-tokens: {css_path.name}: {error}", file=sys.stderr)
        return 1
    out_path.write_text(rust, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
