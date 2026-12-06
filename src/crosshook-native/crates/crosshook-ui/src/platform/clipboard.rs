//! The clipboard seam exposed to native views. The bridge owns the desktop adapter.

pub use crate::bridge::clipboard::{Clipboard, CopyOutcome, MemoryClipboard, SystemClipboard};

pub(crate) const COPY_RETRY: &str =
    "Could not confirm the copy. If pasting fails, press Enter or click Copy again.";
