xim-ctext COMPOUND_TEXT decoder
===============================

This is the crates.io release xim-ctext 0.3.0, licensed MIT (`LICENSE`, from
upstream). gpui's X11 backend uses it through zed-xim to decode the
preedit and commit strings that XIM servers send.

Upstream: https://github.com/Riey/xim-rs
Tracking issue: https://github.com/yandy-r/crosshook/issues/1073 (YAN-876)

Upstream decodes only one leading UTF-8 or JIS X 0208 segment. For any
other COMPOUND_TEXT it returns an error, and zed-xim turns that error
into a panic. ibus-x11 encodes through libX11, which emits:

- KS C 5601 for Korean
- GB 2312 for simplified Chinese characters that are not in JIS X 0208
- ISO 8859 right halves for accented Latin and Cyrillic
- mixed segments

So an ibus preedit in Korean or Chinese crashed the native UI on X11.
`compound_text_to_utf8` now decodes all of these with encoding_rs:

- ASCII and the ISO 8859 right halves
- GB 2312, JIS X 0208 and KS C 5601 in GL or GR
- UTF-8 extended segments

Only `src/lib.rs` changes, and the encoder is unchanged. The manifest omits the
upstream `main.rs` demo binary.

Remove this workspace patch once upstream decodes multi-segment
COMPOUND_TEXT or zed-xim stops panicking on decode errors.
