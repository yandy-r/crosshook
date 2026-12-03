//! YAN-819 and YAN-2690 simulator tests (`#[gpui::test]`): the real editor
//! on a headless window over a scripted port, art chooser and cover source.
//!
//! They cover the import, fetch and clear flows (the draft changes only
//! through the editor's own edit path and nothing saves on its own), the art
//! snapshot boundary (typing alone loads nothing; blur does), the committed
//! text/style snapshot of the tinted section tabs at the Deck and desk sizes,
//! and the advisory extras: the game metadata bar, the umu coverage note,
//! the runtime suggestion banner and the text suggestions, and the Trainer
//! gamescope panel (derived notice, hint, draft save, keyboard reach).
//! Headless evidence only: no real portal pick, display or on-screen contrast
//! is claimed here (those stay manual follow-ups in the plan).

mod covers;
mod flows;
mod hints;
mod snapshot;
mod support;
mod trainer_gamescope;
