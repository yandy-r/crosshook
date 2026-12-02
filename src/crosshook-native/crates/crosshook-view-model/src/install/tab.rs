//! The Install & Run page's tabs (Classic `InstallPageTab` in
//! `InstallPage.tsx`), in display order.
//!
//! The selected tab is runtime-only; the shell records it in its back and
//! forward history ([`crate::navigation::history::RouteState::install_tab`]).

/// One tab of the Install & Run page, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum InstallTab {
    /// Install a game from its installer (Classic's initial tab).
    #[default]
    Install,
    /// Apply an update executable to an existing `proton_run` profile.
    Update,
    /// Run an ad-hoc EXE or MSI without saving a profile.
    RunExecutable,
}

impl InstallTab {
    /// Every tab, in display order.
    pub const ALL: [InstallTab; 3] = [
        InstallTab::Install,
        InstallTab::Update,
        InstallTab::RunExecutable,
    ];

    /// Stable id (`run-executable`, ...).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            InstallTab::Install => "install",
            InstallTab::Update => "update",
            InstallTab::RunExecutable => "run-executable",
        }
    }

    /// Tab label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            InstallTab::Install => "Install",
            InstallTab::Update => "Update",
            InstallTab::RunExecutable => "Run executable",
        }
    }

    /// The tab a history entry names by [`InstallTab::id`], or `None`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }

    /// The tab's position in the strip, which is also its focus id suffix.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            InstallTab::Install => 0,
            InstallTab::Update => 1,
            InstallTab::RunExecutable => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_are_ordered_labelled_and_defaulted_like_the_page() {
        assert_eq!(InstallTab::default(), InstallTab::Install);
        let labels: Vec<_> = InstallTab::ALL.iter().map(|tab| tab.label()).collect();
        assert_eq!(labels, ["Install", "Update", "Run executable"]);
        for (index, tab) in InstallTab::ALL.into_iter().enumerate() {
            assert_eq!(tab.index(), index);
            assert_eq!(InstallTab::from_id(tab.id()), Some(tab));
        }
        assert_eq!(InstallTab::from_id("run"), None);
    }
}
