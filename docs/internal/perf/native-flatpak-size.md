# Native and Flatpak size breakdown — YAN-2796

- **Date:** 2026-12-02
- **Target release:** `crosshook v0.7.0-alpha.1`
- **A/B revision:** `42847e6190707ee3aa961f3799e7cb07a5f1aee0`

## Decision

Use `opt-level = "z"` for Classic in `scripts/build-release-binary.sh` and keep
the existing `z` setting in the GNOME SDK Native build. Keep fat LTO, one
codegen unit, stripping, and the existing unwind strategy. Host Native retains
Cargo's default speed optimization: the initial workspace-wide `z` experiment
reproducibly failed the headless warm-start regression gate.

The same-revision isolated Flatpak installation fell from **64.921 MiB** to
**53.681 MiB**. Its growth over v0.6.1 is therefore **+22.962 MiB**, inside the
alpha.1 **+30 MiB** absolute budget. The final post-rebase Flatpak measures
**53.896 MiB installed / +23.177 MiB growth**, also passing. The budget does not
need to change. The host Native binary is not a Flatpak payload, so restoring
its speed profile does not alter these installed-size results.

No font, icon, codec, dependency, manifest, or runtime behavior is removed.
There is no persisted-data change.

## Gate arithmetic

All MiB values below use 1 MiB = 1,048,576 bytes. The checkpoint baseline and
ceiling are exact integers from `scripts/bench/checkpoint_metrics.py`.

| Quantity                       |      Bytes |    MiB |
| ------------------------------ | ---------: | -----: |
| v0.6.1 installed baseline      | 32,210,944 | 30.720 |
| Absolute alpha.1 allowance     | 31,457,280 | 30.000 |
| Maximum passing installed size | 63,668,224 | 60.720 |
| Dry run at `a0cf25d1`          | 65,906,176 | 62.853 |
| Minimum dry-run reduction      |  2,237,952 |  2.134 |

The clean A/B revision contains more Native code than the dry run, so its
baseline is larger and needs a 4,406,784-byte reduction to pass. The final
post-rebase confirmation is recorded separately below.

## Method and environment

The investigation ran on the headless 32-thread Linux server with Rust/Cargo
1.95.0, `cargo-bloat` 0.12.1, GNOME Platform/SDK 50, and the
`org.freedesktop.Sdk.Extension.rust-stable//25.08` extension. No real-hardware
E1 result is claimed.

For the clean comparison, both sides used revision `42847e61`, fat LTO,
`codegen-units = 1`, and `strip = true`. Only the effective release
`opt-level` changed from Cargo's default `3` to `"z"`.

```sh
# Host release binaries; repeat without the environment override for baseline.
CARGO_PROFILE_RELEASE_OPT_LEVEL=z DIST_DIR="$OUT" \
  ./scripts/build-release-binary.sh

# Package the already-built Classic binary and build Native in the GNOME SDK.
DIST_DIR="$OUT" ./scripts/build-flatpak.sh --skip-build --strict

# Keep installation and measurements away from the normal user installation.
export FLATPAK_USER_DIR=/tmp/opencode/yan-2796/flatpak-user
flatpak --user install --no-deps --noninteractive --reinstall \
  "$OUT/CrossHook_amd64.flatpak"
flatpak --user info --show-size dev.crosshook.CrossHook//master
```

The host `crosshook-ui` and the deployed SDK `crosshook-ui` are separate
artifacts. G10 strips the host input for its `binary_mb` row, while the Flatpak
manifest installs the SDK artifact. They must not be mixed in installed-size
accounting.

Every reported deployed binary hash matched the corresponding staged build.
`objdump -h` supplied the ELF section sizes.

## Binary and installed-size A/B

### Stripped host binaries

| Binary                     |   Default `opt-level = 3` |         `opt-level = "z"` |                     Saved | Reduction |
| -------------------------- | ------------------------: | ------------------------: | ------------------------: | --------: |
| Classic `crosshook-native` | 32,024,048 B / 30.541 MiB | 20,237,808 B / 19.300 MiB | 11,786,240 B / 11.240 MiB |    36.8 % |
| Native `crosshook-ui`      | 61,084,800 B / 58.255 MiB | 38,178,176 B / 36.410 MiB | 22,906,624 B / 21.845 MiB |    37.5 % |

The Native `z` row is a measured option, not the final host policy. At PR #923
head `703ba21`, both `native-headless` attempts failed `warm_ready_ms`: medians
411.933 ms and 408.427 ms against a 370.786 ms baseline and 407.865 ms
regression limit. The final change scopes `z` to Classic instead of raising the
baseline or tolerance. Exact CI values are retained in
[`size/native-headless-warm-start.txt`](size/native-headless-warm-start.txt).

The observed baseline wall times were 16m36.50s for Native and 4m49.38s for
Classic (21m25.88s total). The global-`z` experiment built in 11m02.09s, and
the final scoped pair built in 9m42.53s. These runs shared the server with other
work and are not a controlled CI benchmark, but there was no observed build-time
regression. The commands and timing fields are retained in
[`size/build-times.txt`](size/build-times.txt).

### Actual Flatpak payload

The SDK Native binary is 35,874,936 bytes on both sides because it already used
`opt-level = "z"` and packed relative relocations. The installed reduction is
therefore attributable to Classic, not to removing Native functionality.

| Measurement                           |                  Baseline |         `opt-level = "z"` |                      Change |
| ------------------------------------- | ------------------------: | ------------------------: | --------------------------: |
| Deployed Classic                      |              32,024,048 B |              20,237,808 B |               -11,786,240 B |
| Deployed SDK Native                   |              35,874,936 B |              35,874,936 B |                         0 B |
| Other installed paths and metadata    |                 176,024 B |                 176,024 B |                         0 B |
| `flatpak info --show-size`            | 68,075,008 B / 64.921 MiB | 56,288,768 B / 53.681 MiB | -11,786,240 B / -11.240 MiB |
| Delta over v0.6.1                     |               +34.203 MiB |               +22.962 MiB |                 -11.240 MiB |
| Margin below the 63,668,224 B ceiling |              -4,406,784 B |              +7,379,456 B |                      passes |
| Bundle file                           | 20,312,864 B / 19.372 MiB | 17,475,784 B / 16.666 MiB |   -2,837,080 B / -2.706 MiB |

The two executables account for all but 176,024 installed bytes. Packaging
metadata, licences, helper scripts, desktop entries, and icons cannot provide a
multi-MiB saving.

### Post-rebase confirmation

After rebasing onto `7d63c4e3` (including the incoming Run Executable and
onboarding UI work and its test fix), the final scoped-profile build and strict
Flatpak packaging both passed. The final isolated deployment measured:

| Artifact or gate         |              Final result |
| ------------------------ | ------------------------: |
| Stripped host Classic    | 20,237,808 B / 19.300 MiB |
| Stripped host Native     | 61,507,072 B / 58.658 MiB |
| Deployed SDK Native      | 36,100,600 B / 34.428 MiB |
| Bundle                   | 17,547,688 B / 16.735 MiB |
| Installed                | 56,514,048 B / 53.896 MiB |
| Delta over v0.6.1        |               +23.177 MiB |
| Margin below the ceiling |   7,154,176 B / 6.823 MiB |

The deployed Classic and SDK Native SHA-256 hashes match their staged inputs.
Exact commands, byte counts, and hashes are retained in
[`size/final-measurements.txt`](size/final-measurements.txt).

## ELF sections and unwinding

The release binaries were already stripped. There are no retained `.debug*` or
ordinary symbol-table sections to remove. The dominant Native sections are
code, read-only data, and unwind information.

| Native host section |                  Baseline |         `opt-level = "z"` |
| ------------------- | ------------------------: | ------------------------: |
| `.text`             | 46,315,616 B / 44.170 MiB | 23,835,362 B / 22.731 MiB |
| `.eh_frame`         |               3,336,052 B |               3,823,352 B |
| `.eh_frame_hdr`     |                 415,876 B |                 516,604 B |
| `.gcc_except_table` |               1,939,892 B |               1,367,488 B |

Classic `.text` falls from 23,861,224 to 12,511,640 bytes. Its `.rela.dyn` is
only 858,408 bytes at baseline, so packed relocations alone could not meet the
4.203 MiB A/B shortfall. The SDK Native artifact already uses `.relr.dyn`.

Unwind tables remain present after the change. `panic = "abort"` was rejected,
not traded silently for size: production profile writes, launch finalization,
Tokio worker error conversion, prefix recovery, cover decoding, and Classic's
fatal fallback use `catch_unwind`; the Native crash hook also calls
`Backtrace::force_capture()`.

## `cargo bloat` breakdown

Commands:

```sh
cargo bloat --release --locked -p crosshook-ui \
  --target x86_64-unknown-linux-gnu --crates -n 40 --wide
cargo bloat --release --locked -p crosshook-ui \
  --target x86_64-unknown-linux-gnu -n 60 --wide
```

`cargo bloat` disables stripping to retain symbols, so its analysis file is
69.3 MiB rather than the 58.255 MiB stripped host artifact. It attributes
44.2 MiB to `.text`. Crate attribution is approximate, as the tool itself
notes.

| Crate            | Attributed size |
| ---------------- | --------------: |
| `std`            |         5.6 MiB |
| `gpui`           |         3.2 MiB |
| `zvariant`       |         2.8 MiB |
| `crosshook_ui`   |         2.6 MiB |
| `[Unknown]`      |         2.0 MiB |
| `crosshook_core` |         2.0 MiB |
| `gpui_base`      |         2.0 MiB |
| `zbus`           |         1.9 MiB |
| `tokio`          |         1.8 MiB |
| `crosshook_app`  |         1.4 MiB |
| `naga`           |         1.3 MiB |
| `aws_lc_sys`     |         1.3 MiB |
| `gpui_component` |         1.1 MiB |
| `gpui_linux`     |       689.4 KiB |
| `wgpu_core`      |       637.7 KiB |

The largest individual methods are two 332.0 KiB AWS-LC AVX-512 AES-GCM
routines. The largest CrossHook-owned method is the 157.4 KiB Native shell
render method. The full captured top-40 crate and top-60 method tables are in
[`size/cargo-bloat-crates.txt`](size/cargo-bloat-crates.txt) and
[`size/cargo-bloat-functions.txt`](size/cargo-bloat-functions.txt).

## Assets, duplicates, and Classic/Native sharing

- Six embedded TTFs total **915,112 bytes**.
- CrossHook's 69 SVGs total **34,246 bytes**.
- GPUI Kit's 106 registered default icons total **46,936 bytes**. Its complete
  1,830-icon source directory is 749,008 bytes, but that complete directory is
  not the registered default payload.
- Duplicate versions include `png` 0.17/0.18, `skrifa` 0.40/0.44, `sha2`
  0.10/0.11, and several GPUI transitive support crates. They are forced by
  different pinned toolkit/upstream requirements; no low-risk multi-MiB
  deduplication follows from `cargo tree -d`.
- Classic and Native are separate statically linked executables. Sharing
  `crosshook-app`, `crosshook-core`, or generic dependencies through a new
  dynamic-library ABI would be a large redesign, not an alpha.1 size fix.
- OSTree already deduplicates identical physical content, while
  `flatpak info --show-size` accounts for logical installed paths. Hardlinks do
  not reduce this gate, and distinct executable code is not file-level
  duplicate content.

GPUI enables image codecs beyond CrossHook's JPEG/PNG/WebP use. Pruning them
would require a toolkit patch and change generic GPUI image loading. The bloat
capture attributes only 233.9 KiB to `exr` and 509.5 KiB to `image`, so this is
not a justified substitute for the measured release-profile fix.

## Persistence and usability

No TOML settings, SQLite schema/data, runtime file format, or IPC payload
changes. Offline behavior and user editability are unchanged. The only user
visible effect is smaller installed and download sizes, subject to the normal
performance trade-off of size optimization. Native already shipped with this
optimization level in the Flatpak; the next hardware checkpoint should also
check Classic context metrics.

## Remaining hardware step

The headless server produced the binary, bundle, and isolated installed-size
measurements above. The real E1 checkpoint must still be recaptured by Yandy on
hardware. No E1 performance, display, controller, or crash-dialog result is
inferred from this build-only investigation.
