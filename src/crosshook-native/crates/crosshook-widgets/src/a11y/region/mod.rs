use gpui::{App, Div, Role, SharedString, Stateful, StatefulInteractiveElement as _};

/// The semantic role of a visible message. Live announcements are managed by
/// the window's announcer.
#[derive(Clone, Copy, Debug)]
pub enum Region {
    Alert,
    Status,
}

impl Region {
    /// Names the region and records the same node for accessibility audits in test builds.
    /// Use the visible message as the name and give the element a unique ID among recorded nodes.
    pub fn named(
        self,
        element: Stateful<Div>,
        name: impl Into<SharedString>,
        cx: &App,
    ) -> Stateful<Div> {
        self.named_with_parent(element, name, None, cx)
    }

    /// Like [`Self::named`], with the key of a recorded parent when the region belongs to it.
    pub fn named_with_parent(
        self,
        element: Stateful<Div>,
        name: impl Into<SharedString>,
        _parent: Option<&str>,
        _cx: &App,
    ) -> Stateful<Div> {
        let role = match self {
            Self::Alert => Role::Alert,
            Self::Status => Role::Status,
        };
        let element = element.role(role).aria_label(name);
        #[cfg(any(test, feature = "test-support"))]
        {
            use gpui::Element as _;

            let id = element.id().expect("a named region has an element ID");
            super::snapshot::record_element(
                id.to_string(),
                _parent.map(str::to_owned),
                &element,
                false,
                _cx,
            );
        }
        element
    }
}
