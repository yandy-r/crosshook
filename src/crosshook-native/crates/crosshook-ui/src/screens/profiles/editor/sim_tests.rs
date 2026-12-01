//! YAN-819 simulator tests (`#[gpui::test]`): the real editor on a headless
//! window over a scripted port, art chooser and cover source.
//!
//! They cover the import, fetch and clear flows (the draft changes only
//! through the editor's own edit path and nothing saves on its own), the art
//! snapshot boundary (typing alone loads nothing; blur does) and the committed
//! text/style snapshot of the tinted section tabs at the Deck and desk sizes.
//! Headless evidence only: no real portal pick, display or on-screen contrast
//! is claimed here (those stay manual follow-ups in the plan).

mod covers;
mod flows;
mod snapshot;
mod support;
