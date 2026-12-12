//! Media section: custom art paths, the launcher icon and the art kinds
//! behind import and fetch (`MediaSection.tsx`). Previews and the
//! SteamGridDB cache are runtime art the UI owns; this section edits the
//! stored paths and names each slot.

use super::super::fields::{FileFilter, PickerSpec, PickerTarget, ProfileField};

/// Media values as the inputs hold them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaDraft {
    /// `game.custom_cover_art_path`.
    pub cover_art_path: String,
    /// `game.custom_portrait_art_path`.
    pub portrait_art_path: String,
    /// `game.custom_background_art_path`.
    pub background_art_path: String,
    /// `steam.launcher.icon_path`.
    pub launcher_icon_path: String,
}

impl MediaDraft {
    /// Text of `field`, or `None` when it is not a media field.
    pub fn text(&self, field: ProfileField) -> Option<&str> {
        Some(match field {
            ProfileField::CoverArtPath => &self.cover_art_path,
            ProfileField::PortraitArtPath => &self.portrait_art_path,
            ProfileField::BackgroundArtPath => &self.background_art_path,
            ProfileField::LauncherIconPath => &self.launcher_icon_path,
            _ => return None,
        })
    }

    /// Mutable text of `field`, or `None` when it is not a media field.
    pub fn text_mut(&mut self, field: ProfileField) -> Option<&mut String> {
        Some(match field {
            ProfileField::CoverArtPath => &mut self.cover_art_path,
            ProfileField::PortraitArtPath => &mut self.portrait_art_path,
            ProfileField::BackgroundArtPath => &mut self.background_art_path,
            ProfileField::LauncherIconPath => &mut self.launcher_icon_path,
            _ => return None,
        })
    }
}

/// Which art slot a media field edits (Classic `ArtSlotType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArtKind {
    /// `game.custom_cover_art_path`.
    Cover,
    /// `game.custom_portrait_art_path`.
    Portrait,
    /// `game.custom_background_art_path`.
    Background,
}

/// Classic's chooser filter for art imports (`handleBrowse`).
const ART_IMAGES: FileFilter = FileFilter {
    name: "Images",
    extensions: &["png", "jpg", "jpeg", "webp"],
    mime_types: &["image/png", "image/jpeg", "image/webp"],
};

impl ProfileField {
    /// The art slot this field edits (the reverse of [`ArtKind::field`]);
    /// `None` for every other field.
    pub fn art_kind(self) -> Option<ArtKind> {
        ArtKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.field() == self)
    }
}

impl ArtKind {
    /// Every slot, in display order.
    pub const ALL: &'static [Self] = &[Self::Cover, Self::Portrait, Self::Background];

    /// The `import_custom_art` `artType` and art-cache value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Portrait => "portrait",
            Self::Background => "background",
        }
    }

    /// The draft field of this slot (the reverse of
    /// [`ProfileField::art_kind`]).
    pub const fn field(self) -> ProfileField {
        match self {
            Self::Cover => ProfileField::CoverArtPath,
            Self::Portrait => ProfileField::PortraitArtPath,
            Self::Background => ProfileField::BackgroundArtPath,
        }
    }

    /// Slot label (Classic `SLOT_CONFIG[..].label`).
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cover => "Cover",
            Self::Portrait => "Portrait",
            Self::Background => "Background",
        }
    }

    /// The art import chooser (Classic `handleBrowse`): `Select <Slot> Art`
    /// over the Images filter.
    pub const fn picker(self) -> PickerSpec {
        PickerSpec {
            title: match self {
                Self::Cover => "Select Cover Art",
                Self::Portrait => "Select Portrait Art",
                Self::Background => "Select Background Art",
            },
            target: PickerTarget::File {
                filter: Some(ART_IMAGES),
            },
            recent: None,
        }
    }
}

/// Where an art slot's image comes from (Classic `resolveSourceBadge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtSource {
    /// A custom path is set.
    Custom,
    /// No custom path, but a Steam App ID supplies downloaded art.
    Auto,
    /// Neither.
    NotSet,
}

impl ArtSource {
    /// Badge text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::Auto => "Auto",
            Self::NotSet => "Not Set",
        }
    }
}

/// The art source of a slot with `custom_path` when the profile's resolved
/// art app id is `app_id`.
pub fn art_source(custom_path: &str, app_id: &str) -> ArtSource {
    if !custom_path.trim().is_empty() {
        ArtSource::Custom
    } else if !app_id.trim().is_empty() {
        ArtSource::Auto
    } else {
        ArtSource::NotSet
    }
}
