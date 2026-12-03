//! The trainer gamescope config the panel shows, from core's resolver
//! (`app` feature): `LaunchSection::resolved_trainer_gamescope`, the one
//! launches and exports use, over the draft's trainer and game configs.
//! Classic's `resolveTrainerGamescopeForDisplay` mirrors it; the matrix test
//! pins both.

use crosshook_core::profile::LaunchSection;

use super::super::sections::{TrainerDraft, TrainerGamescopeDisplay};
use crate::launch::options::GamescopeRecord;

/// The trainer gamescope config `trainer` shows and whether it is generated
/// from the game config.
pub fn trainer_gamescope_display(trainer: &TrainerDraft) -> TrainerGamescopeDisplay {
    let mut launch = LaunchSection::default();
    trainer.gamescope.apply_to(&mut launch.trainer_gamescope);
    trainer.game_gamescope.apply_to(&mut launch.gamescope);
    TrainerGamescopeDisplay {
        config: GamescopeRecord::from(&launch.resolved_trainer_gamescope()),
        from_game: trainer.gamescope_from_game(),
    }
}

#[cfg(test)]
mod tests {
    use crosshook_core::profile::{GameProfile, GamescopeConfig, GamescopeFilter};

    use super::*;
    use crate::launch::options::GamescopeFilter as Filter;
    use crate::profile::editor::ProfileDraft;

    /// Which config Classic `resolveTrainerGamescopeForDisplay` shows.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Shown {
        /// The trainer's own config (`isGeneratedFromGame: false`).
        Trainer,
        /// The game config with fullscreen and borderless off
        /// (`isGeneratedFromGame: true`).
        GameWindowed,
        /// `DEFAULT_GAMESCOPE_CONFIG` (`isGeneratedFromGame: false`).
        Default,
    }

    /// Every case of the matrix as Classic answers it: trainer enabled ×
    /// game enabled × trainer fields set × game fields set.
    const CLASSIC: [(bool, bool, bool, bool, Shown); 16] = [
        (true, true, true, true, Shown::Trainer),
        (true, true, true, false, Shown::Trainer),
        (true, true, false, true, Shown::Trainer),
        (true, true, false, false, Shown::Trainer),
        (true, false, true, true, Shown::Trainer),
        (true, false, true, false, Shown::Trainer),
        (true, false, false, true, Shown::Trainer),
        (true, false, false, false, Shown::Trainer),
        (false, true, true, true, Shown::GameWindowed),
        (false, true, true, false, Shown::GameWindowed),
        (false, true, false, true, Shown::GameWindowed),
        (false, true, false, false, Shown::GameWindowed),
        (false, false, true, true, Shown::Default),
        (false, false, true, false, Shown::Default),
        (false, false, false, true, Shown::Default),
        (false, false, false, false, Shown::Default),
    ];

    /// A config with every field away from its default when `set`.
    fn config(enabled: bool, set: bool, base: u32) -> GamescopeConfig {
        if !set {
            return GamescopeConfig {
                enabled,
                ..GamescopeConfig::default()
            };
        }
        GamescopeConfig {
            enabled,
            internal_width: Some(base),
            internal_height: Some(base / 2),
            output_width: Some(base * 2),
            output_height: Some(base),
            frame_rate_limit: Some(base / 10),
            fsr_sharpness: Some(5),
            upscale_filter: Some(GamescopeFilter::Fsr),
            fullscreen: true,
            borderless: false,
            grab_cursor: true,
            force_grab_cursor: true,
            hdr_enabled: true,
            allow_nested: true,
            extra_args: vec![format!("--base={base}")],
            ..GamescopeConfig::default()
        }
    }

    /// Classic's expected display of the case, as plain values.
    fn classic(shown: Shown, trainer: &GamescopeConfig, game: &GamescopeConfig) -> GamescopeRecord {
        match shown {
            Shown::Trainer => GamescopeRecord {
                enabled: true,
                ..GamescopeRecord::from(trainer)
            },
            Shown::GameWindowed => GamescopeRecord {
                enabled: true,
                fullscreen: false,
                borderless: false,
                ..GamescopeRecord::from(game)
            },
            Shown::Default => GamescopeRecord::default(),
        }
    }

    #[test]
    fn the_display_matches_core_and_classic_in_every_case() {
        for (trainer_on, game_on, trainer_set, game_set, shown) in CLASSIC {
            let mut profile = GameProfile::default();
            profile.launch.method = "proton_run".to_owned();
            profile.launch.trainer_gamescope = config(trainer_on, trainer_set, 1280);
            profile.launch.gamescope = config(game_on, game_set, 2560);
            let case = format!("trainer {trainer_on}/{trainer_set}, game {game_on}/{game_set}");

            let draft = ProfileDraft::from_profile(&profile, "Case");
            let display = trainer_gamescope_display(&draft.trainer);

            assert_eq!(
                display.config,
                GamescopeRecord::from(&profile.launch.resolved_trainer_gamescope()),
                "core: {case}"
            );
            assert_eq!(
                display.config,
                classic(
                    shown,
                    &profile.launch.trainer_gamescope,
                    &profile.launch.gamescope
                ),
                "Classic config: {case}"
            );
            assert_eq!(
                display.from_game,
                shown == Shown::GameWindowed,
                "Classic isGeneratedFromGame: {case}"
            );
        }
    }

    #[test]
    fn a_derived_display_drops_only_the_game_window_mode() {
        let mut profile = GameProfile::default();
        profile.launch.gamescope = GamescopeConfig {
            borderless: true,
            fullscreen: false,
            ..config(true, true, 1920)
        };
        let display = trainer_gamescope_display(&ProfileDraft::from_profile(&profile, "P").trainer);
        assert!(display.from_game && display.config.enabled);
        assert!(!display.config.fullscreen && !display.config.borderless);
        assert_eq!(display.config.upscale_filter, Some(Filter::Fsr));
        assert_eq!(display.config.extra_args, ["--base=1920"]);
    }
}
