# Embedded font assets

The native gpui theme embeds six static TrueType faces so Inter and JetBrains Mono render
consistently across Linux runtimes. `scripts/gen-theme-fonts.sh` downloads the pinned upstream
archives, verifies their SHA-256 hashes, subsets the faces with **fontTools 4.69.1**, installs the
files here and regenerates [`SHA256SUMS`](SHA256SUMS).

Do not edit the `.ttf` files by hand. A `theme::fonts` test hashes every embedded `FACES` byte
buffer against `SHA256SUMS`; review a font binary and its hash change together.

## Provenance

| Font           | Version | Upstream archive                                                                              | Archive SHA-256                                                    | Licence                                                                |
| -------------- | ------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ---------------------------------------------------------------------- |
| Inter          | 4.1     | <https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip>                          | `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e` | [OFL-1.1](../../../../../../packaging/licenses/Inter-OFL.txt)          |
| JetBrains Mono | 2.304   | <https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip> | `6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf` | [OFL-1.1](../../../../../../packaging/licenses/JetBrains-Mono-OFL.txt) |

Both licences are SIL Open Font License 1.1 without Reserved Font Names, so the subsets retain
their family names. The same licence texts are installed by the Flatpak under
`/app/share/licenses/dev.crosshook.CrossHook/`.

| Committed face              | Source member                         | OpenType weight |
| --------------------------- | ------------------------------------- | --------------- |
| `Inter-Regular.ttf`         | `extras/ttf/Inter-Regular.ttf`        | 400             |
| `Inter-Medium.ttf`          | `extras/ttf/Inter-Medium.ttf`         | 500             |
| `Inter-SemiBold.ttf`        | `extras/ttf/Inter-SemiBold.ttf`       | 600             |
| `Inter-Bold.ttf`            | `extras/ttf/Inter-Bold.ttf`           | 700             |
| `JetBrainsMono-Regular.ttf` | `fonts/ttf/JetBrainsMono-Regular.ttf` | 400             |
| `JetBrainsMono-Bold.ttf`    | `fonts/ttf/JetBrainsMono-Bold.ttf`    | 700             |

## Subset contract

The generator passes these inclusive Unicode ranges to `pyftsubset`:

| Range         | Blocks represented                    |
| ------------- | ------------------------------------- |
| `U+0000-00FF` | Basic Latin and Latin-1 Supplement    |
| `U+0100-024F` | Latin Extended-A and Latin Extended-B |
| `U+0300-036F` | Combining Diacritical Marks           |
| `U+0370-03FF` | Greek and Coptic                      |
| `U+0400-04FF` | Cyrillic                              |
| `U+1E00-1EFF` | Latin Extended Additional             |
| `U+2000-206F` | General Punctuation                   |
| `U+20A0-20CF` | Currency Symbols                      |
| `U+2100-214F` | Letterlike Symbols                    |
| `U+2190-21FF` | Arrows                                |
| `U+2200-22FF` | Mathematical Operators                |
| `U+2300-23FF` | Miscellaneous Technical               |
| `U+2500-259F` | Box Drawing and Block Elements        |
| `U+25A0-25FF` | Geometric Shapes                      |
| `U+2600-26FF` | Miscellaneous Symbols                 |
| `U+FFFD`      | Replacement Character                 |

CJK and emoji intentionally come from the system's fontconfig fallback. The generator retains all
name records, adds the `tnum` and `case` layout features, removes hinting and desubroutinizes the
fonts. Static faces are required because gpui's Linux text system loads variable fonts only at
their default instance.

## Reproduce and verify

Use a virtual environment so the script's isolated Python (`python3 -I`) sees the pinned package:

```sh
python3 -m venv /tmp/crosshook-fonts
/tmp/crosshook-fonts/bin/python -m pip install 'fonttools==4.69.1'
PATH="/tmp/crosshook-fonts/bin:$PATH" ./scripts/gen-theme-fonts.sh
git diff --exit-code -- \
  src/crosshook-native/crates/crosshook-widgets/assets/fonts/
```

Rerunning must leave all six faces and `SHA256SUMS` unchanged. The script rejects any other
fontTools version before downloading. Downloads allow HTTPS only (including redirects), have a
120-second timeout and a 50,000,000-byte cap, and must match the archive hashes above. Every new
face is installed before stale `.ttf` files are removed, so a failed installation cannot delete
the previous set.

From this directory, `sha256sum -c SHA256SUMS` checks the files directly. From the repository root,
the embedded-byte regression test is:

```sh
cargo test --manifest-path src/crosshook-native/Cargo.toml \
  -p crosshook-widgets theme::fonts
```

The measured startup and RSS cost of `fonts::register`, including the headless harness commands
and measurement limits, is recorded in
[`docs/internal/bench/headless-fonts-register.md`](../../../../../../docs/internal/bench/headless-fonts-register.md).
