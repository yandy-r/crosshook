//! A collection's launch defaults editor (Classic
//! `CollectionLaunchDefaultsEditor.tsx`): the draft, its validation, and the
//! effective values of a member with where each comes from.
//!
//! Pure data. The values in [`EffectiveLaunch`] come from the real defaults
//! merge (`apply_collection_defaults`) through the bridge; nothing here merges.

/// The launch methods the editor offers: `(value, label)`, inherit first.
pub const LAUNCH_METHODS: [(&str, &str); 4] = [
    ("", "(inherit)"),
    ("native", "native"),
    ("proton_run", "proton_run"),
    ("steam_applaunch", "steam_applaunch"),
];

/// Shown when an env var row has no name (Classic wording).
pub const MISSING_ENV_NAME: &str =
    "Each env var row needs a name. Fill in the key column or remove the row before saving.";
/// Shown when an env var name is not a shell name (Classic wording).
pub const INVALID_ENV_NAME: &str = "Env var names should look like shell variables: letters, numbers, and underscores only, starting with a letter or underscore. Do not use = in the name.";

/// A collection's stored launch defaults, as the editor reads them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchDefaults {
    /// Launch method override; `None` inherits.
    pub method: Option<String>,
    /// Network isolation override; `None` inherits.
    pub network_isolation: Option<bool>,
    /// Additive environment variables, sorted by name.
    pub env: Vec<(String, String)>,
    /// Other overrides the collection sets that this editor does not edit
    /// (for example `gamescope`); a save keeps them.
    pub other_overrides: Vec<String>,
}

impl LaunchDefaults {
    /// Whether the collection sets anything (Classic's "Active" badge).
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.method
            .as_deref()
            .is_some_and(|method| !method.trim().is_empty())
            || self.network_isolation.is_some()
            || !self.env.is_empty()
            || !self.other_overrides.is_empty()
    }
}

/// One env var row of the draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvRow {
    /// The name as typed.
    pub key: String,
    /// The value as typed.
    pub value: String,
}

/// The editor's unsaved state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefaultsDraft {
    /// Selected method; `None` inherits.
    pub method: Option<String>,
    /// Selected network isolation; `None` inherits.
    pub network_isolation: Option<bool>,
    /// Env var rows in the order shown.
    pub env: Vec<EnvRow>,
}

/// What a save writes: the editor's three fields (the store keeps the rest).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefaultsEdit {
    /// Method override; `None` inherits.
    pub method: Option<String>,
    /// Network isolation override; `None` inherits.
    pub network_isolation: Option<bool>,
    /// Env vars by trimmed name; a later row wins over an earlier one.
    pub env: Vec<(String, String)>,
}

impl DefaultsDraft {
    /// The draft of the stored defaults (Classic re-anchors on each load).
    #[must_use]
    pub fn from_saved(saved: &LaunchDefaults) -> Self {
        Self {
            method: saved
                .method
                .clone()
                .filter(|method| !method.trim().is_empty()),
            network_isolation: saved.network_isolation,
            env: saved
                .env
                .iter()
                .map(|(key, value)| EnvRow {
                    key: key.clone(),
                    value: value.clone(),
                })
                .collect(),
        }
    }

    /// Adds a row named `NEW_VAR_<n>` with the first free `n` (Classic).
    pub fn add_env_row(&mut self) {
        let taken = |key: &str| self.env.iter().any(|row| row.key.trim() == key);
        let key = (1..)
            .map(|n| format!("NEW_VAR_{n}"))
            .find(|key| !taken(key))
            .unwrap_or_default();
        self.env.push(EnvRow {
            key,
            value: String::new(),
        });
    }

    /// Why the draft cannot be saved, or `None` when it can.
    #[must_use]
    pub fn blocked(&self) -> Option<&'static str> {
        if self.env.iter().any(|row| row.key.trim().is_empty()) {
            return Some(MISSING_ENV_NAME);
        }
        if self.env.iter().any(|row| !is_env_name(row.key.trim())) {
            return Some(INVALID_ENV_NAME);
        }
        None
    }

    /// The fields a save writes; rows without a name are left out.
    #[must_use]
    pub fn edit(&self) -> DefaultsEdit {
        let mut env: Vec<(String, String)> = Vec::new();
        for row in &self.env {
            let key = row.key.trim();
            if key.is_empty() {
                continue;
            }
            env.retain(|(existing, _)| existing != key);
            env.push((key.to_owned(), row.value.clone()));
        }
        env.sort_by(|a, b| a.0.cmp(&b.0));
        DefaultsEdit {
            method: self
                .method
                .clone()
                .filter(|method| !method.trim().is_empty()),
            network_isolation: self.network_isolation,
            env,
        }
    }
}

/// A shell variable name: `[A-Za-z_][A-Za-z0-9_]*` (Classic `isValidEnvVarName`).
#[must_use]
pub fn is_env_name(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A member's launch settings after the collection's saved defaults merge.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectiveLaunch {
    /// The launch method the game starts with.
    pub method: String,
    /// Whether network isolation is on.
    pub network_isolation: bool,
    /// Every environment variable, sorted by name.
    pub env: Vec<(String, String)>,
}

/// Where an effective value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The collection's default sets it.
    Collection,
    /// The profile's own value (inherited).
    Inherited,
}

impl Source {
    /// The tag the editor shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::Inherited => "inherited",
        }
    }
}

/// One effective value with its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveRow {
    /// What it is (`Method`, `Network isolation`, `env NAME`).
    pub label: String,
    /// Its value as shown.
    pub value: String,
    /// Where it comes from.
    pub source: Source,
}

/// The rows of `effective`, each tagged with whether `saved` sets it.
#[must_use]
pub fn effective_rows(effective: &EffectiveLaunch, saved: &LaunchDefaults) -> Vec<EffectiveRow> {
    let tag = |set: bool| {
        if set {
            Source::Collection
        } else {
            Source::Inherited
        }
    };
    let method_set = saved
        .method
        .as_deref()
        .is_some_and(|method| !method.trim().is_empty());
    let mut rows = vec![
        EffectiveRow {
            label: "Method".to_owned(),
            value: if effective.method.trim().is_empty() {
                "(not set)".to_owned()
            } else {
                effective.method.clone()
            },
            source: tag(method_set),
        },
        EffectiveRow {
            label: "Network isolation".to_owned(),
            value: if effective.network_isolation {
                "on"
            } else {
                "off"
            }
            .to_owned(),
            source: tag(saved.network_isolation.is_some()),
        },
    ];
    rows.extend(effective.env.iter().map(|(key, value)| EffectiveRow {
        label: format!("env {key}"),
        value: value.clone(),
        source: tag(saved.env.iter().any(|(saved_key, _)| saved_key == key)),
    }));
    rows
}

#[cfg(test)]
mod tests;
