//! The ordered custom argv tokens of the Command Arguments tab, with Classic's
//! per-row validation (`customArgRowError`) and its rule that an invalid table
//! reports nothing (`applyCustomRows`).

use super::super::environment::classic_trim;

/// Longest custom token (`MAX_COMMAND_ARGUMENT_TOKEN_LEN`).
pub const MAX_TOKEN_LEN: usize = 512;

/// Help under the custom tokens heading.
pub const HELP: &str = "Ordered argv tokens appended after curated arguments. Use one token per row; paths with spaces stay in a single row.";
/// Shown when there are no rows.
pub const EMPTY: &str = "No custom tokens configured for this profile.";

/// One custom token row, with an id that survives reordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomTokenRow {
    /// Stable row id.
    pub id: u64,
    /// The token as typed.
    pub value: String,
}

/// Classic's message for an invalid token; `None` for a valid or empty one.
///
/// Classic's checks come first, with its text. Two more refuse what core's
/// save would refuse anyway, so an autosave never fails on them: any
/// `char::is_control` character (C1 controls too), and a token over
/// [`MAX_TOKEN_LEN`] UTF-8 bytes once trimmed (core counts bytes, Classic
/// UTF-16 units).
#[must_use]
pub fn custom_token_error(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    let trimmed = classic_trim(value);
    if trimmed.is_empty() {
        return Some("Custom argument tokens cannot be empty or whitespace-only.".to_owned());
    }
    if value.chars().any(|c| (c as u32) < 32 || c as u32 == 127) {
        return Some(CONTROL_MESSAGE.to_owned());
    }
    // JavaScript counts UTF-16 code units.
    if value.encode_utf16().count() > MAX_TOKEN_LEN {
        return Some(format!(
            "Custom argument tokens must be {MAX_TOKEN_LEN} characters or fewer."
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Some(CONTROL_MESSAGE.to_owned());
    }
    if trimmed.len() > MAX_TOKEN_LEN {
        return Some(format!(
            "Custom argument tokens must be {MAX_TOKEN_LEN} bytes or fewer."
        ));
    }
    None
}

const CONTROL_MESSAGE: &str = "Custom argument tokens cannot contain control characters.";

/// An edit of the custom token rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomTokensIntent {
    /// "Add token": an empty row at the end ([`CustomTokensEffect::Added`]).
    Add,
    /// The user typed into row `id`.
    Set {
        /// Row id.
        id: u64,
        /// The token as typed.
        value: String,
    },
    /// "Remove" on row `id`.
    Remove {
        /// Row id.
        id: u64,
    },
    /// "Up" (`up`) or "Down" on row `id`; past either end nothing moves
    /// ([`CustomTokensEffect::Moved`] when it did).
    Move {
        /// Row id.
        id: u64,
        /// Up rather than down.
        up: bool,
    },
    /// The saved tokens: the rows are replaced unless they already hold
    /// exactly these values (Classic keeps its rows, and their ids, then).
    Reseed(Vec<String>),
}

/// What an edit of the rows reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomTokensEffect {
    /// A row was added with this id.
    Added {
        /// Its id.
        id: u64,
    },
    /// The order changed.
    Moved,
}

/// The custom token rows being edited.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CustomTokensDraft {
    rows: Vec<CustomTokenRow>,
    next_id: u64,
}

impl CustomTokensDraft {
    /// Rows for the saved `args`.
    #[must_use]
    pub fn from_args(args: &[String]) -> Self {
        let mut draft = Self::default();
        draft.reseed(args);
        draft
    }

    /// The rows, in order.
    #[must_use]
    pub fn rows(&self) -> &[CustomTokenRow] {
        &self.rows
    }

    /// The tokens as typed, blank rows included (`rowsToCustomArgs`).
    #[must_use]
    pub fn values(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.value.clone()).collect()
    }

    /// The tokens to report, or `None` while any row is invalid.
    #[must_use]
    pub fn pending(&self) -> Option<Vec<String>> {
        self.rows
            .iter()
            .all(|row| custom_token_error(&row.value).is_none())
            .then(|| self.values())
    }

    /// Non-blank tokens, as the summary chip counts them.
    #[must_use]
    pub fn filled(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| !classic_trim(&row.value).is_empty())
            .count()
    }

    /// Whether the rows stand for the saved `args`: trimmed, blank rows
    /// dropped (what a save of them writes). The tab's own commit keeps the
    /// rows, and their ids, when this holds.
    #[must_use]
    pub fn stands_for(&self, args: &[String]) -> bool {
        normalize_custom_args(&self.values()) == args
    }

    fn reseed(&mut self, args: &[String]) {
        if self.values() == args {
            return;
        }
        self.rows = args
            .iter()
            .map(|value| {
                self.next_id += 1;
                CustomTokenRow {
                    id: self.next_id,
                    value: value.clone(),
                }
            })
            .collect();
    }

    fn add(&mut self) -> u64 {
        self.next_id += 1;
        self.rows.push(CustomTokenRow {
            id: self.next_id,
            value: String::new(),
        });
        self.next_id
    }

    fn move_row(&mut self, id: u64, up: bool) -> bool {
        let Some(index) = self.rows.iter().position(|row| row.id == id) else {
            return false;
        };
        let target = if up {
            index.checked_sub(1)
        } else {
            (index + 1 < self.rows.len()).then_some(index + 1)
        };
        let Some(target) = target else {
            return false;
        };
        self.rows.swap(index, target);
        true
    }
}

impl crate::ViewModel for CustomTokensDraft {
    type Intent = CustomTokensIntent;
    type Effect = CustomTokensEffect;

    fn reduce(&mut self, intent: CustomTokensIntent) -> Vec<CustomTokensEffect> {
        match intent {
            CustomTokensIntent::Add => {
                return vec![CustomTokensEffect::Added { id: self.add() }];
            }
            CustomTokensIntent::Set { id, value } => {
                if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
                    row.value = value;
                }
            }
            CustomTokensIntent::Remove { id } => self.rows.retain(|row| row.id != id),
            CustomTokensIntent::Move { id, up } => {
                if self.move_row(id, up) {
                    return vec![CustomTokensEffect::Moved];
                }
            }
            CustomTokensIntent::Reseed(args) => self.reseed(&args),
        }
        Vec::new()
    }
}

/// Classic's `normalizeCommandArgumentsForSave` for the custom tokens: each
/// trimmed, blank ones dropped.
#[must_use]
pub fn normalize_custom_args(args: &[String]) -> Vec<String> {
    args.iter()
        .map(|arg| classic_trim(arg))
        .filter(|arg| !arg.is_empty())
        .map(str::to_owned)
        .collect()
}
