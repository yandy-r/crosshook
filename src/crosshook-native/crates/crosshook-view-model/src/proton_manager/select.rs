//! Derived rows: installed-tool classification (Classic
//! `lib/protonup/classifyInstall.ts`), the available and installed lists, the
//! effective install root and the install guards.

use std::cmp::Ordering;
use std::collections::HashSet;

use super::{CatalogVersion, InstallRoot, InstalledTool, ProtonManagerViewModel, VersionKey};

/// The provider an installed directory most likely belongs to, or `None`
/// when no known prefix matches (shown only under All).
pub fn classify_install_provider(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("ge-proton") {
        Some("ge-proton")
    } else if lower.starts_with("protoncachyos") || lower.starts_with("proton-cachyos") {
        Some("proton-cachyos")
    } else if lower.starts_with("proton-em") {
        Some("proton-em")
    } else {
        None
    }
}

/// An installed directory name as the provider's release tag: strips the
/// `proton-` prefix and `-x86_64[_v3]` suffix CachyOS archives unpack to,
/// Proton-EM's `proton-` prefix, and GE-Proton 11-5+'s `-x86_64` suffix.
pub fn normalize_install_to_tag(name: &str, provider: Option<&str>) -> String {
    match provider {
        Some("proton-cachyos") => {
            let name = name.strip_prefix("proton-").unwrap_or(name);
            let name = name
                .strip_suffix("-x86_64_v3")
                .or_else(|| name.strip_suffix("-x86_64"))
                .unwrap_or(name);
            name.to_owned()
        }
        Some("proton-em") => name.strip_prefix("proton-").unwrap_or(name).to_owned(),
        Some("ge-proton") => {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with("-x86_64") {
                name[..name.len() - "-x86_64".len()].to_owned()
            } else {
                name.to_owned()
            }
        }
        _ => name.to_owned(),
    }
}

/// The catalog key an installed tool matches, when it is classified.
fn installed_key(tool: &InstalledTool) -> Option<VersionKey> {
    let provider = classify_install_provider(&tool.name)?;
    Some(VersionKey::new(
        provider,
        normalize_install_to_tag(&tool.name, Some(provider)),
    ))
}

/// Newest first by `published_at` (ISO-8601 sorts as text); undated last;
/// tag descending breaks ties.
pub(super) fn sort_by_published_desc(versions: &mut [CatalogVersion]) {
    versions.sort_by(|a, b| {
        published_desc(a.published_at.as_deref(), b.published_at.as_deref())
            .then_with(|| b.key.version.cmp(&a.key.version))
    });
}

fn published_desc(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (a.filter(|s| !s.is_empty()), b.filter(|s| !s.is_empty())) {
        (Some(a), Some(b)) => b.cmp(a),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Descending natural order of version labels (`GE-Proton10-9` after
/// `GE-Proton10-10`), Classic's `localeCompare(…, { numeric: true })`.
fn natural_desc(a: &str, b: &str) -> Ordering {
    natural(b, a)
}

fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let da = a.iter().take_while(|c| c.is_ascii_digit()).count();
                let db = b.iter().take_while(|c| c.is_ascii_digit()).count();
                let na = trim_zeros(&a[..da]);
                let nb = trim_zeros(&b[..db]);
                let order = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
                if order != Ordering::Equal {
                    return order;
                }
                a = &a[da..];
                b = &b[db..];
            }
            (Some(x), Some(y)) => {
                let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

fn trim_zeros(digits: &[u8]) -> &[u8] {
    let start = digits.iter().take_while(|d| **d == b'0').count();
    &digits[start.min(digits.len().saturating_sub(1))..]
}

/// An installed tool as the Installed section lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRow {
    /// The tool.
    pub tool: InstalledTool,
    /// Its provider id, `None` when unclassified.
    pub provider: Option<&'static str>,
    /// Release time of the matching catalog row.
    pub published_at: Option<String>,
    /// Archive size of the matching catalog row.
    pub asset_size: Option<u64>,
}

impl ProtonManagerViewModel {
    /// Every catalog row of the selected provider (or all providers), newest first.
    pub fn catalog(&self) -> &[CatalogVersion] {
        &self.catalog
    }

    /// Whether any install is starting or has a card that has not ended.
    pub fn any_installing(&self) -> bool {
        !self.starting.is_empty() || self.live_ops().next().is_some()
    }

    /// Catalog rows not installed yet, newest first.
    pub fn available(&self) -> Vec<&CatalogVersion> {
        let installed: HashSet<VersionKey> =
            self.installs.iter().filter_map(installed_key).collect();
        self.catalog
            .iter()
            .filter(|version| !installed.contains(&version.key))
            .collect()
    }

    /// Installed tools for the selected provider (all under All, where
    /// unclassified tools also show): official first, then newest release,
    /// then name descending.
    pub fn installed_rows(&self) -> Vec<InstalledRow> {
        let mut rows: Vec<InstalledRow> = self
            .installs
            .iter()
            .filter_map(|tool| {
                let provider = classify_install_provider(&tool.name);
                if let Some(selected) = self.selected_provider.as_deref() {
                    if provider != Some(selected) {
                        return None;
                    }
                }
                let matched = installed_key(tool)
                    .and_then(|key| self.catalog.iter().find(|version| version.key == key));
                Some(InstalledRow {
                    tool: tool.clone(),
                    provider,
                    published_at: matched.and_then(|v| v.published_at.clone()),
                    asset_size: matched.and_then(|v| v.asset_size),
                })
            })
            .collect();
        rows.sort_by(|a, b| {
            b.tool
                .is_official
                .cmp(&a.tool.is_official)
                .then_with(|| published_desc(a.published_at.as_deref(), b.published_at.as_deref()))
                .then_with(|| natural_desc(&a.tool.name, &b.tool.name))
                .then_with(|| a.tool.path.cmp(&b.tool.path))
        });
        rows
    }

    /// The root installs go to: the user's pick, else the stored default when
    /// it is writable, else the first writable root.
    pub fn effective_root(&self) -> Option<&InstallRoot> {
        let by_path = |path: &Option<String>| {
            path.as_deref()
                .and_then(|path| self.roots.iter().find(|root| root.path == path))
        };
        by_path(&self.selected_root)
            .or_else(|| by_path(&self.default_root).filter(|root| root.writable))
            .or_else(|| self.roots.iter().find(|root| root.writable))
    }

    /// The first writable root (Classic's "Default" tag).
    pub fn default_root(&self) -> Option<&InstallRoot> {
        self.roots.iter().find(|root| root.writable)
    }

    /// Whether any root accepts writes.
    pub fn has_writable_root(&self) -> bool {
        self.roots.iter().any(|root| root.writable)
    }

    /// Whether the Install buttons are enabled: a writable root and an
    /// online catalog.
    pub fn can_install(&self) -> bool {
        !self.offline && self.effective_root().is_some_and(|root| root.writable)
    }

    /// Whether `provider` can install (false: catalog-only or unknown).
    pub fn provider_installs(&self, provider: &str) -> bool {
        self.providers
            .iter()
            .any(|p| p.id == provider && p.supports_install)
    }

    /// Whether `key` is starting or has a card that has not ended.
    pub fn is_installing(&self, key: &VersionKey) -> bool {
        self.starting.contains(key)
            || self
                .active
                .iter()
                .any(|card| &card.key == key && !card.phase().is_terminal())
    }
}
