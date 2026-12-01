//! Reusable native widgets for the CrossHook gpui UI (ADR-0006).
//!
//! Widgets never call `crosshook-app` or `crosshook-core` and never do blocking I/O; only
//! `crosshook-ui/src/bridge/` does (`scripts/check-app-deps.sh` enforces the dependency side).
//! They take plain data and report user intent through callbacks.

pub mod a11y;
pub mod focus;
pub mod form;
pub mod icons;
pub mod motion;
pub mod multiline;
pub mod overlay;
pub mod selectable;
pub mod skeleton;
pub mod split;
pub mod text;
pub mod theme;
/// `virtual` is a reserved word, so the module is `r#virtual`.
pub mod r#virtual;

#[cfg(test)]
mod test_support;
