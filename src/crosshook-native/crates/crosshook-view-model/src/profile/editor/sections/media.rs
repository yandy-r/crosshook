//! Media section: custom art paths and the launcher icon
//! (`MediaSection.tsx`). Previews, import and SteamGridDB fetch are the media
//! slots' job (M2-08); this section edits the stored paths and shows each
//! slot's art source.

use super::super::fields::ProfileField;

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
