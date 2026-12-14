use crate::profile::{GameProfile, AUTOMATIC_LAUNCHER_SUFFIX};

const FALLBACK_SLUG: &str = "crosshook-trainer";

/// Default launcher name for export, staleness checks and re-export by slug.
/// The explicit display name, else the game name, else the trainer file stem,
/// else `steam-<app id>-trainer`, else `crosshook-trainer`.
pub fn derive_launcher_name(profile: &GameProfile) -> String {
    let explicit = strip_trainer_suffix(&profile.steam.launcher.display_name);
    if !explicit.is_empty() {
        return explicit;
    }
    let game = profile.game.name.trim();
    if !game.is_empty() {
        return game.to_owned();
    }
    let file = profile
        .trainer
        .path
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    // Drop a final `.ext` only if a character follows the dot.
    let stem = match file.rfind('.') {
        Some(dot) if dot + 1 < file.len() => &file[..dot],
        _ => file,
    };
    trainer_fallback_name(stem, profile.steam.app_id.trim())
}

fn sanitize_display_name(value: String) -> String {
    value.replace(['\n', '\r', '\0'], " ")
}

pub(crate) fn resolve_display_name(
    preferred_name: &str,
    steam_app_id: &str,
    trainer_path: &str,
) -> String {
    let raw = if !preferred_name.trim().is_empty() {
        strip_trainer_suffix(preferred_name)
    } else {
        let trainer_name = std::path::Path::new(trainer_path)
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        trainer_fallback_name(trainer_name, steam_app_id)
    };

    sanitize_display_name(raw)
}

fn trainer_fallback_name(trainer_stem: &str, steam_app_id: &str) -> String {
    let stem = strip_trainer_suffix(trainer_stem);
    if !stem.is_empty() {
        stem
    } else if !steam_app_id.trim().is_empty() {
        format!("steam-{steam_app_id}-trainer")
    } else {
        FALLBACK_SLUG.to_owned()
    }
}

pub(crate) fn strip_trainer_suffix(value: &str) -> String {
    let trimmed = value.trim();
    trimmed
        .strip_suffix(AUTOMATIC_LAUNCHER_SUFFIX)
        .unwrap_or(trimmed)
        .trim_end()
        .to_string()
}

pub fn sanitize_launcher_slug(value: &str) -> String {
    if value.trim().is_empty() {
        return FALLBACK_SLUG.to_string();
    }

    let mut slug = String::with_capacity(value.len());
    let mut last_character_was_separator = false;

    for character in value.trim().chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            slug.push(character);
            last_character_was_separator = false;
            continue;
        }

        if last_character_was_separator {
            continue;
        }

        slug.push('-');
        last_character_was_separator = true;
    }

    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        FALLBACK_SLUG.to_string()
    } else {
        slug
    }
}
