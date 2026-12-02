//! CSV refresh, coverage and GAMEID cache controls.

use crate::screens::umu_coverage::badge;
use crosshook_view_model::settings::runtime_services::{
    CacheCounts, Coverage, CoverageRows, Intent,
};
use crosshook_view_model::settings::SettingsEdit;
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Select, SelectOption};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::{ConfirmSpec, Tooltip};
use crosshook_widgets::theme::styles::{self, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, Context, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{caption, SettingsScreen};

const COVERAGE_PROFILE: &str = "settings.advanced.coverage-profile";
const LOOKUP_INFO: &str = "When enabled, CrossHook can look up an umu GAMEID online from a game's store and codename. Results are cached locally. This setting is opt-in.";

impl SettingsScreen {
    pub(super) fn umu_rows(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut rows = vec![
            self.lookup_toggle(theme, focus, window, cx),
            self.refresh_controls(theme, focus, window, cx),
            self.cache_controls(theme, focus, window, cx),
            self.coverage_controls(theme, focus, window, cx),
        ];
        if let Some(error) = &self.runtime_services.load_error {
            rows.push(caption(theme, error.to_string()));
        }
        rows
    }

    fn lookup_toggle(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggle = self.checkbox_row(
            "settings.advanced.umu-lookup",
            "umu GAMEID lookup",
            "Allow online lookup for umu launches.",
            self.vm.draft().umu_lookup_enabled,
            SettingsEdit::UmuLookup,
            theme,
            focus,
            window,
            cx,
        );
        let info = Focusable::new(
            FocusId::from("settings.advanced.umu-help"),
            Zone::Content,
            A11y::new(Role::Button, "About umu GAMEID lookup"),
            div().child(styles::icon(
                theme,
                Icon::Info,
                IconSize::Sm,
                ColorToken::Info,
            )),
        );
        let info = Tooltip::new("settings.advanced.umu-help", LOOKUP_INFO).wrap_focusable(
            &self.overlays,
            info,
            focus,
            window,
            cx,
        );
        div()
            .flex()
            .items_start()
            .gap(theme.spacing(8.0))
            .child(toggle)
            .child(info)
            .into_any_element()
    }

    fn refresh_controls(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let runtime = &self.runtime_services;
        let enabled = runtime.can_refresh();
        let mut group = group(theme, "Database refresh");
        if let Some(snapshot) = &runtime.snapshot {
            group = match &snapshot.database {
                Some(database) => {
                    let source = if database.downloaded {
                        "umu-database on GitHub"
                    } else {
                        "Locally installed database"
                    };
                    group
                        .child(Self::readonly_row(theme, "Source", source.to_owned()))
                        .child(Self::readonly_row(
                            theme,
                            "Database updated",
                            database.updated_at.clone(),
                        ))
                        .child(Self::readonly_row(
                            theme,
                            "Database entries",
                            database.entries.to_string(),
                        ))
                }
                None => group.child(caption(theme, "No readable umu database is available.")),
            };
            let checked_at = runtime
                .refresh_result
                .as_ref()
                .and_then(|result| result.as_ref().ok().map(|result| &result.checked_at))
                .or(snapshot.startup_checked_at.as_ref());
            if let Some(checked_at) = checked_at {
                group = group.child(Self::readonly_row(
                    theme,
                    "Last refresh check",
                    checked_at.clone(),
                ));
            }
            if runtime.refresh_result.is_none() {
                if let Some(error) = &snapshot.startup_refresh_error {
                    group = group.child(caption(theme, error.clone()));
                }
            }
        }
        let busy = runtime.refreshing
            || runtime
                .snapshot
                .as_ref()
                .is_some_and(|state| state.startup_refreshing);
        if busy {
            group = group.child(
                div()
                    .id("settings.advanced.refresh-progress")
                    .role(gpui::Role::ProgressIndicator)
                    .aria_label("Refreshing umu database")
                    .flex()
                    .items_center()
                    .gap(theme.spacing(8.0))
                    .when(theme.animates(), |row| {
                        row.child(
                            gpui_component::spinner::Spinner::new()
                                .color(theme.color(ColorToken::Accent)),
                        )
                    })
                    .child("Refreshing umu database…"),
            );
        } else if let Some(result) = &runtime.refresh_result {
            let message = match result {
                Ok(result) if result.refreshed => "Database refreshed.".to_owned(),
                Ok(_) => "Database is up to date.".to_owned(),
                Err(error) => error.to_string(),
            };
            group = group.child(caption(theme, message));
        }
        group
            .child(div().child(self.command_button(
                "settings.advanced.umu-refresh",
                "Refresh now",
                enabled,
                |view, cx| view.runtime_intent(Intent::Refresh, cx),
                focus,
                window,
                cx,
            )))
            .into_any_element()
    }

    fn cache_controls(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let runtime = &self.runtime_services;
        let mut group = group(theme, "GAMEID lookup cache");
        let enabled = runtime.clearable_counts().is_some();
        let size = match &runtime.snapshot {
            Some(snapshot) => snapshot.cache.map_or_else(
                || {
                    "Metadata storage is unavailable. The GAMEID cache cannot be cleared."
                        .to_owned()
                },
                cache_summary,
            ),
            None => "Reading GAMEID cache size…".to_owned(),
        };
        group = group.child(caption(theme, size));
        if runtime.clearing {
            group = group.child(caption(theme, "Clearing the GAMEID cache…"));
        } else if let Some(result) = &runtime.clear_result {
            group = group.child(caption(
                theme,
                match result {
                    Ok(count) => format!("Removed {count} cached lookups."),
                    Err(error) => error.to_string(),
                },
            ));
        }
        group
            .child(div().child(self.command_button(
                "settings.advanced.umu-clear",
                "Clear GAMEID cache",
                enabled,
                Self::confirm_clear_cache,
                focus,
                window,
                cx,
            )))
            .into_any_element()
    }

    fn confirm_clear_cache(&mut self, cx: &mut Context<Self>) {
        let Some(counts) = self.runtime_services.clearable_counts() else {
            return;
        };
        let answer = self.overlays.confirm(clear_confirmation(counts), cx);
        crate::bridge::call(cx, answer, move |view, accepted, cx| {
            if accepted {
                view.runtime_intent(Intent::ClearConfirmed(counts), cx);
            }
        })
        .detach();
    }

    fn coverage_controls(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let runtime = &self.runtime_services;
        let enabled = runtime.can_check();
        let mut group = group(theme, "Profile coverage");
        if let Some(snapshot) = &runtime.snapshot {
            if let Some(error) = &snapshot.profile_error {
                group = group.child(caption(theme, error.clone()));
            } else if snapshot.profiles.is_empty() {
                group = group.child(caption(theme, "Save a profile to check its coverage."));
            }
        }
        let target = cx.weak_entity();
        let mut profiles = vec![SelectOption::new(None, "All profiles")];
        if let Some(snapshot) = &runtime.snapshot {
            profiles.extend(
                snapshot
                    .profiles
                    .iter()
                    .map(|name| SelectOption::new(Some(name.clone()), name.clone())),
            );
        }
        let scope = Select::new(
            COVERAGE_PROFILE,
            &self.selects[COVERAGE_PROFILE],
            profiles,
            Some(&runtime.selected),
        )
        .label("Profiles to check")
        .disabled(!enabled)
        .on_change(move |profile, _, cx| {
            target
                .update(cx, |view, cx| {
                    view.runtime_intent(Intent::Select(profile.clone()), cx);
                })
                .ok();
        })
        .build(focus, window, cx);
        group = group.child(scope);
        if runtime.checking {
            group = group.child(caption(theme, "Checking coverage…"));
        } else if let Some(result) = &runtime.coverage_result {
            group = group.child(match result {
                Ok(rows) => coverage_result(theme, rows),
                Err(error) => caption(theme, error.to_string()),
            });
        }
        group
            .child(div().child(self.command_button(
                "settings.advanced.umu-check",
                "Check coverage",
                enabled,
                |view, cx| view.runtime_intent(Intent::Check, cx),
                focus,
                window,
                cx,
            )))
            .into_any_element()
    }
}

fn cache_summary(counts: CacheCounts) -> String {
    format!(
        "{} hits, {} misses, {} errors",
        counts.hits, counts.misses, counts.errors
    )
}

pub(super) fn clear_confirmation(counts: CacheCounts) -> ConfirmSpec {
    ConfirmSpec::destructive(
        "Clear the GAMEID lookup cache?",
        &format!("This will remove {}.", cache_summary(counts)),
        "Clear cache",
    )
}

fn group(theme: &Theme, title: &'static str) -> gpui::Div {
    div().flex().flex_col().gap(theme.spacing(8.0)).child(
        styles::text(theme, TextRole::Body)
            .apply(div())
            .child(title),
    )
}

fn coverage_result(theme: &Theme, rows: &CoverageRows) -> AnyElement {
    let mut covered = 0;
    let mut missing = 0;
    let mut unknown = 0;
    let mut missing_games = div().flex().flex_col().gap(theme.spacing(4.0));
    for (name, status) in rows {
        match status {
            Coverage::Found => covered += 1,
            Coverage::Missing => {
                missing += 1;
                missing_games = missing_games.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.spacing(8.0))
                        .child(name.clone())
                        .child(badge(theme, *status)),
                );
            }
            Coverage::Unknown => unknown += 1,
        }
    }
    let mut result = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(format!(
            "{covered} covered, {missing} missing, {unknown} unknown"
        ));
    if missing > 0 {
        result = result
            .child(caption(theme, "Missing from the umu database"))
            .child(missing_games);
    }
    result.child(caption(theme, "The database only lists games that need protonfixes. Other games can still work with umu.")).into_any_element()
}
