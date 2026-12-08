//! Reusable native widgets for the CrossHook gpui UI (ADR-0006).
//!
//! Widgets never call `crosshook-app` or `crosshook-core` and never do blocking I/O; only
//! `crosshook-ui/src/bridge/` does (`scripts/check-app-deps.sh` enforces the dependency side).
//! They take plain data and report user intent through callbacks.
//!
//! Module dependencies run one way from the base up: `icons` and `text` use no other module,
//! `theme` uses only `icons`, and `focus` uses `theme` (and `a11y`), so anything that uses
//! `focus`, such as the feature-gated `gallery` at the crate root, stays out of `theme`. `parts`
//! (the shared lines, pills, banners and buttons) and the cards built on them, such as `protondb`,
//! sit above `focus`.

#[cfg(feature = "gallery")]
pub mod gallery;

pub mod a11y;
pub mod collapsible;
pub mod focus;
pub mod form;
pub mod icons;
pub mod ime;
pub mod motion;
pub mod multiline;
pub mod overlay;
pub mod parts;
pub mod prompts;
pub mod protondb;
pub mod selectable;
mod side_scroll;
pub mod skeleton;
pub mod split;
pub mod text;
pub mod theme;
/// `virtual` is a reserved word, so the module is `r#virtual`.
pub mod r#virtual;

#[cfg(test)]
mod test_support;

#[cfg(test)]
#[path = "../../../gpui-test-node.rs"]
mod gpui_test_node;
