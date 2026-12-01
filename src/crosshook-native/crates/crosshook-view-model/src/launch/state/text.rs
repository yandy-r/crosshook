//! Status and hint lines of the launch panel (`useLaunchState.ts`
//! `statusText` / `hintText`, word for word).

use super::LaunchState;
use crate::launch::{LaunchMethod, LaunchPhase};

impl LaunchState {
    /// The status line.
    #[must_use]
    pub fn status_text(&self) -> &'static str {
        let method = self.context.method;
        let native = method == LaunchMethod::Native;
        if !self.context.has_request {
            return match method {
                LaunchMethod::SteamApplaunch => {
                    "Select a game executable and Steam metadata to start the Steam launch flow."
                }
                LaunchMethod::ProtonRun => {
                    "Select a game executable and Proton runtime details to start the Proton launch flow."
                }
                LaunchMethod::Native => "Select a Linux-native game executable to enable launch.",
            };
        }
        let phase = self.phase();
        if self.is_game_running() && phase == LaunchPhase::Idle {
            return if native {
                "Native game detected. Trainer unavailable."
            } else {
                "Game process detected. Launch Trainer when ready."
            };
        }
        match phase {
            LaunchPhase::GameLaunching => match method {
                LaunchMethod::Native => "Launching the native game executable.",
                LaunchMethod::SteamApplaunch => "Launching the game through Steam.",
                LaunchMethod::ProtonRun => "Launching the game through Proton.",
            },
            LaunchPhase::WaitingForTrainer => match method {
                LaunchMethod::SteamApplaunch => {
                    "Game launch is ready. Start the trainer when the game reaches the menu."
                }
                _ => {
                    "Game launch is ready. Start the trainer when the game reaches the desired \
                     in-game state."
                }
            },
            LaunchPhase::TrainerLaunching => "Launching the trainer through Proton.",
            LaunchPhase::SessionActive if native => "Native game session is active.",
            LaunchPhase::SessionActive => "Session is active.",
            LaunchPhase::Idle if native => "Ready to launch the native game.",
            LaunchPhase::Idle => "Ready to launch the game.",
        }
    }

    /// The hint line under the status.
    #[must_use]
    pub fn hint_text(&self) -> &'static str {
        let method = self.context.method;
        let native = method == LaunchMethod::Native;
        if !self.context.has_request {
            return match method {
                LaunchMethod::SteamApplaunch => {
                    "Steam launch needs App ID, compatdata, Proton, and a game path before it can run."
                }
                LaunchMethod::ProtonRun => {
                    "Proton launch needs a game path, prefix path, Proton path, and trainer path for \
                     the second step."
                }
                LaunchMethod::Native => {
                    "Native launch only supports Linux executables and does not use the trainer \
                     runner flow."
                }
            };
        }
        let phase = self.phase();
        if self.is_game_running() && phase == LaunchPhase::Idle {
            return if native {
                "The game is already running. Native launch does not support the trainer flow."
            } else {
                "The game is already running. You can launch the trainer directly."
            };
        }
        match phase {
            LaunchPhase::WaitingForTrainer if method == LaunchMethod::SteamApplaunch => {
                "Wait for the game to reach the main menu, then click Launch Trainer."
            }
            LaunchPhase::WaitingForTrainer => {
                "Wait for the game to be ready, then click Launch Trainer to inject into the same \
                 prefix."
            }
            LaunchPhase::SessionActive if native => {
                "The native game process has been started. Keep this session open while you \
                 monitor logs."
            }
            LaunchPhase::SessionActive => {
                "The trainer is running. Keep this session open until you are done."
            }
            _ if native => "CrossHook will start the Linux-native executable directly.",
            _ => "The game starts first. The trainer is launched in the second step.",
        }
    }
}
