//! AccessKit renamed the test tree's node type in the host toolkit.

#[cfg(crosshook_gpui_legacy)]
pub(crate) use accesskit_consumer::Node;
#[cfg(not(crosshook_gpui_legacy))]
pub(crate) use accesskit_consumer::NodeRef as Node;
