# gpui_tokio (vendored)

Source: <https://github.com/zed-industries/zed/tree/f126950f9d3b62666f97437ae5d4ccac2272c4db/crates/gpui_tokio>
(`crates/gpui_tokio/src/gpui_tokio.rs` at zed@f126950, the commit `gpui-pre 0.3.14` snapshots).

Copyright Zed Industries, Inc. Licensed under the Apache License, Version 2.0 (`LICENSE-APACHE`
in this directory, copied from the Zed repository root at the same commit, which the crate's own
`LICENSE-APACHE` symlinks to).

Changes for CrossHook:

- Compiled as a module of `crosshook-ui` (`#[path]` include from `src/bridge/gpui_tokio.rs`) instead
  of a separate crate, so `gpui`/`gpui_util` resolve to the workspace's `gpui-pre`/`gpui-pre-util`
  `=0.3.14` renames.
- A three-line header (source commit, licence pointer, `#![allow(dead_code)]`). No functional
  change to `init`, `init_from_handle`, `Tokio::spawn`, `Tokio::spawn_result` or `Tokio::handle`.
  CrossHook only calls `init_from_handle` with the runtime `crosshook-ui` builds after Phase A.

Re-sync this file on every gpui pin bump (ADR-0006 § Upgrade policy).
