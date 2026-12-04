# cosmic-text script-fallback weight

This is the crates.io release cosmic-text 0.19.0, licensed MIT or Apache-2.0
(`LICENSE-MIT`, `LICENSE-APACHE`, from upstream). gpui draws Linux text with it.

Upstream: https://github.com/pop-os/cosmic-text
Tracking issue: https://github.com/yandy-r/crosshook/issues/1120 (YAN-3085)

Upstream accepts a face from a script-fallback family (`Noto Sans CJK JP`, …)
only at the exact requested weight or as a variable font. Static Noto Sans CJK
has no 600 face, so CJK in a SemiBold (600) title fell through to the "any
font" pass, which picks whichever family has the exact weight: Noto Serif CJK
SemiBold.

`FontFallbackIter` now takes the nearest weight of a script-fallback family
before moving on to the next family (`nearest_weight_in_family`). An exact
weight still wins, a face in the requested style beats a nearer weight in
another style, and ties go to the lighter face. Only
`src/font/fallback/mod.rs` changes. The manifest omits the upstream tests,
benches and their dev-dependencies, which are not vendored.

The regression test is
`src/crosshook-native/crates/crosshook-widgets/tests/script_fallback_weight.rs`.

Remove this workspace patch once upstream matches the nearest weight inside a
script-fallback family and gpui-pre ships that release.
