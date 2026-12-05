//! Live data the Settings page fetches but never stores: the Proton
//! Manager provider and install-root lists (Classic
//! `ProtonManagerDefaultsSection`), the winetricks/protontricks
//! detection line (Classic `PrefixDependenciesSection`), and the recent
//! files list formatting (Classic `RecentFilesSection` / `format.ts`).
//!
//! Everything here is runtime-only: the bridge answers
//! [`PageEffect::LoadLiveData`](super::PageEffect::LoadLiveData) with
//! [`LiveData`], and the selectors turn it plus the saved setting into
//! what the selects and caption draw.

/// One Proton provider from the live catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderEntry {
    /// Stable id saved as `protonup_default_provider`.
    pub id: String,
    /// Label shown in the select.
    pub display_name: String,
    /// Only installable providers are offered as defaults.
    pub supports_install: bool,
}

/// One trusted Proton install root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootEntry {
    /// Absolute path saved as `protonup_default_install_root`.
    pub path: String,
    /// Read-only roots are listed but cannot be picked.
    pub writable: bool,
}

/// Result of winetricks/protontricks detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolDetection {
    /// A binary was found.
    Found {
        /// Binary name (`protontricks`, `winetricks`).
        binary_name: String,
        /// Where it was found (`settings`, `path`, `host_path`, ...).
        source: String,
    },
    /// No binary was found.
    NotFound,
}

/// One answer of the live-data load. `None` marks a call that failed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveData {
    /// Provider catalog, or `None` when listing failed.
    pub providers: Option<Vec<ProviderEntry>>,
    /// Install roots, or `None` when resolving failed.
    pub roots: Option<Vec<RootEntry>>,
    /// Detection result, or `None` when detection failed (hidden, as in
    /// Classic).
    pub protontricks: Option<ToolDetection>,
}

/// Live-list requests and answers of the page. Each request gets a
/// sequence number; an answer older than the newest one applied is
/// dropped, so overlapping fetches never resurrect stale lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveState {
    data: Option<LiveData>,
    requested: u64,
    applied: u64,
}

impl LiveState {
    /// Latest applied answer; `None` before the first one.
    pub fn data(&self) -> Option<&LiveData> {
        self.data.as_ref()
    }

    /// Starts a request and returns its sequence number.
    pub fn request(&mut self) -> u64 {
        self.requested += 1;
        self.requested
    }

    /// Applies answer `seq` unless a newer answer already landed.
    pub fn accept(&mut self, seq: u64, data: LiveData) {
        if seq > self.applied {
            self.applied = seq;
            self.data = Some(data);
        }
    }
}

/// One select option produced by a selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// Value saved when picked (`""` is the Auto entry).
    pub value: String,
    /// Label drawn in the list.
    pub label: String,
    /// Drawn but not pickable.
    pub disabled: bool,
}

impl Choice {
    fn new(value: &str, label: impl Into<String>, disabled: bool) -> Self {
        Self {
            value: value.to_owned(),
            label: label.into(),
            disabled,
        }
    }
}

/// What a live select draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceList {
    /// Options in order, Auto first.
    pub options: Vec<Choice>,
    /// The whole select is disabled.
    pub disabled: bool,
    /// Note shown under the select when the saved value is unavailable.
    pub note: Option<&'static str>,
}

impl ChoiceList {
    /// Index of the option whose value is `saved`, if listed.
    pub fn selected(&self, saved: &str) -> Option<usize> {
        self.options.iter().position(|c| c.value == saved)
    }
}

/// Auto entry of the provider select.
pub const PROVIDER_AUTO_LABEL: &str = "Auto (first available)";
/// Auto entry of the install-root select.
pub const ROOT_AUTO_LABEL: &str = "Auto-pick (first writable)";
/// Note when the saved provider cannot be listed.
pub const PROVIDER_UNAVAILABLE_NOTE: &str = "Saved default provider is currently unavailable. You can clear this setting once providers are reachable.";
/// Note when the saved install root cannot be listed.
pub const ROOT_UNAVAILABLE_NOTE: &str = "Saved default install root is currently unavailable. You can clear this setting once install roots are reachable.";

/// Provider select model. `live` is `None` until the first answer lands
/// (empty list, select disabled). An empty or failed catalog with a
/// saved provider falls back to that provider alone, labelled
/// "(saved but unavailable)", with the select disabled and the note.
pub fn provider_choices(live: Option<&LiveData>, saved: &str) -> ChoiceList {
    let saved = saved.trim();
    let (entries, fallback) = match live.map(|l| l.providers.as_ref()) {
        None => (Vec::new(), false),
        Some(Some(list)) if !list.is_empty() => (list.clone(), false),
        // Empty catalog: fall back only when a provider is saved.
        Some(Some(_)) if saved.is_empty() => (Vec::new(), false),
        // Failed, or empty with a saved value.
        Some(_) => (
            if saved.is_empty() {
                Vec::new()
            } else {
                vec![ProviderEntry {
                    id: saved.to_owned(),
                    display_name: saved.to_owned(),
                    supports_install: true,
                }]
            },
            true,
        ),
    };
    let installable: Vec<&ProviderEntry> = entries.iter().filter(|p| p.supports_install).collect();
    let mut options = vec![Choice::new("", PROVIDER_AUTO_LABEL, false)];
    options.extend(installable.iter().map(|p| {
        let label = if fallback {
            format!("{} (saved but unavailable)", p.display_name)
        } else {
            p.display_name.clone()
        };
        Choice::new(&p.id, label, false)
    }));
    ChoiceList {
        disabled: fallback || installable.is_empty(),
        note: (fallback && !saved.is_empty()).then_some(PROVIDER_UNAVAILABLE_NOTE),
        options,
    }
}

/// Install-root select model. Read-only roots are listed with
/// " (read-only)" and cannot be picked. An empty or failed list with a
/// saved root falls back to that root alone (read-only), with the
/// select disabled and the note.
pub fn install_root_choices(live: Option<&LiveData>, saved: &str) -> ChoiceList {
    let saved = saved.trim();
    let (entries, fallback) = match live.map(|l| l.roots.as_ref()) {
        None => (Vec::new(), false),
        Some(Some(list)) if !list.is_empty() => (list.clone(), false),
        Some(Some(_)) if saved.is_empty() => (Vec::new(), false),
        Some(_) => (
            if saved.is_empty() {
                Vec::new()
            } else {
                vec![RootEntry {
                    path: saved.to_owned(),
                    writable: false,
                }]
            },
            true,
        ),
    };
    let mut options = vec![Choice::new("", ROOT_AUTO_LABEL, false)];
    options.extend(entries.iter().map(|r| {
        let label = if r.writable {
            r.path.clone()
        } else {
            format!("{} (read-only)", r.path)
        };
        Choice::new(&r.path, label, !r.writable)
    }));
    ChoiceList {
        disabled: fallback || entries.is_empty(),
        note: (fallback && !saved.is_empty()).then_some(ROOT_UNAVAILABLE_NOTE),
        options,
    }
}

/// Detection caption: `(found, text)`, or `None` before the answer or
/// when detection failed.
pub fn protontricks_status(live: Option<&LiveData>) -> Option<(bool, String)> {
    match live?.protontricks.as_ref()? {
        ToolDetection::Found {
            binary_name,
            source,
        } => Some((
            true,
            format!("Binary found: {binary_name} (source: {source})"),
        )),
        ToolDetection::NotFound => Some((
            false,
            "No winetricks or protontricks binary found".to_owned(),
        )),
    }
}

/// Recent list header meta: `No entries yet`, `Recent paths (N)` or
/// `Recent paths showing L of N` when the limit hides some.
pub fn recent_meta(total: usize, limit: u32) -> String {
    let limit = limit as usize;
    if total == 0 {
        "No entries yet".to_owned()
    } else if limit > 0 && total > limit {
        format!("Recent paths showing {limit} of {total}")
    } else {
        format!("Recent paths ({total})")
    }
}

/// Empty-list help for a recent list labelled `label` (`Games`, ...).
pub fn recent_empty_help(label: &str) -> String {
    format!(
        "CrossHook will remember recently used {} here once they are saved or loaded.",
        label.to_lowercase()
    )
}

/// Classic `truncatePath`: trims, and cuts paths over 96 characters to
/// the first 40 + `...` + the last 48 (counted in characters).
pub fn truncate_path(path: &str) -> String {
    let normalized = path.trim();
    let chars: Vec<char> = normalized.chars().collect();
    if chars.len() <= 96 {
        return normalized.to_owned();
    }
    let head: String = chars[..40].iter().collect();
    let tail: String = chars[chars.len() - 48..].iter().collect();
    format!("{head}...{tail}")
}

#[cfg(test)]
mod tests;
