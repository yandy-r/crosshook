//! `org.freedesktop.portal.Settings` appearance integration.
//!
//! The initial snapshot uses `ReadAll`, available since portal interface v1. Live updates are
//! event-driven through `SettingChanged`; there is no retry or idle polling loop. Missing or
//! malformed values have the portal-specified no-preference behavior.

use std::collections::HashMap;
use std::fmt;

use zbus::OwnedVariant;

const PORTAL_DESKTOP_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS_INTERFACE: &str = "org.freedesktop.portal.Settings";
const APPEARANCE_NAMESPACE: &str = "org.freedesktop.appearance";
const CONTRAST_KEY: &str = "contrast";
const REDUCED_MOTION_KEY: &str = "reduced-motion";
const COLOR_SCHEME_KEY: &str = "color-scheme";

/// The OS contrast preference. Unknown values mean no preference, as required by the portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortalContrast {
    #[default]
    NoPreference,
    High,
}

/// The OS reduced-motion preference. Unknown values mean no preference, as required by the portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortalReducedMotion {
    #[default]
    NoPreference,
    Reduced,
}

/// The OS color-scheme preference. CrossHook currently renders its dark theme in either case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortalColorScheme {
    #[default]
    NoPreference,
    PreferDark,
    PreferLight,
}

/// Runtime-only desktop appearance state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Appearance {
    pub contrast: PortalContrast,
    pub reduced_motion: PortalReducedMotion,
    pub color_scheme: PortalColorScheme,
}

impl Appearance {
    pub fn apply(&mut self, change: AppearanceChange) {
        match change {
            AppearanceChange::Contrast(value) => self.contrast = value,
            AppearanceChange::ReducedMotion(value) => self.reduced_motion = value,
            AppearanceChange::ColorScheme(value) => self.color_scheme = value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppearanceChange {
    Contrast(PortalContrast),
    ReducedMotion(PortalReducedMotion),
    ColorScheme(PortalColorScheme),
}

/// A connected Settings portal. Cloning is unnecessary; one UI bridge task owns it.
#[derive(Debug)]
pub struct SettingsPortal {
    connection: zbus::Connection,
}

impl SettingsPortal {
    pub async fn connect() -> Result<Self, SettingsPortalError> {
        Ok(Self {
            connection: zbus::Connection::session().await?,
        })
    }

    async fn proxy(&self) -> Result<zbus::Proxy<'_>, SettingsPortalError> {
        Ok(zbus::Proxy::new(
            &self.connection,
            PORTAL_DESKTOP_BUS,
            PORTAL_DESKTOP_PATH,
            SETTINGS_INTERFACE,
        )
        .await?)
    }

    /// Reads every appearance key in one version-stable round trip.
    pub async fn read_appearance(&self) -> Result<Appearance, SettingsPortalError> {
        let values: HashMap<String, HashMap<String, OwnedVariant>> = self
            .proxy()
            .await?
            .call("ReadAll", &(vec![APPEARANCE_NAMESPACE],))
            .await?;
        Ok(parse_appearance(&values))
    }

    /// Subscribes before the initial read so a concurrent change cannot be lost.
    pub async fn receive_setting_changed(
        &self,
    ) -> Result<zbus::proxy::SignalStream<'static>, SettingsPortalError> {
        Ok(self.proxy().await?.receive_signal("SettingChanged").await?)
    }
}

/// Parses a `ReadAll` response. Missing keys and wrong types are normal/no-preference.
pub fn parse_appearance(values: &HashMap<String, HashMap<String, OwnedVariant>>) -> Appearance {
    let Some(appearance) = values.get(APPEARANCE_NAMESPACE) else {
        return Appearance::default();
    };
    Appearance {
        contrast: appearance
            .get(CONTRAST_KEY)
            .and_then(unsigned)
            .map(portal_contrast)
            .unwrap_or_default(),
        reduced_motion: appearance
            .get(REDUCED_MOTION_KEY)
            .and_then(unsigned)
            .map(portal_reduced_motion)
            .unwrap_or_default(),
        color_scheme: appearance
            .get(COLOR_SCHEME_KEY)
            .and_then(unsigned)
            .map(portal_color_scheme)
            .unwrap_or_default(),
    }
}

/// Parses a `SettingChanged` D-Bus message, ignoring unrelated settings.
pub fn parse_setting_changed_message(
    message: &zbus::Message,
) -> Result<Option<AppearanceChange>, zbus::Error> {
    let (namespace, key, value): (String, String, OwnedVariant) = message.body().deserialize()?;
    Ok(parse_setting_changed(&namespace, &key, &value))
}

pub fn parse_setting_changed(
    namespace: &str,
    key: &str,
    value: &OwnedVariant,
) -> Option<AppearanceChange> {
    if namespace != APPEARANCE_NAMESPACE {
        return None;
    }
    match key {
        CONTRAST_KEY => {
            unsigned(value).map(|value| AppearanceChange::Contrast(portal_contrast(value)))
        }
        REDUCED_MOTION_KEY => unsigned(value)
            .map(|value| AppearanceChange::ReducedMotion(portal_reduced_motion(value))),
        COLOR_SCHEME_KEY => {
            unsigned(value).map(|value| AppearanceChange::ColorScheme(portal_color_scheme(value)))
        }
        _ => None,
    }
}

fn unsigned(value: &OwnedVariant) -> Option<u32> {
    u32::try_from(value.clone()).ok()
}

fn portal_contrast(value: u32) -> PortalContrast {
    match value {
        1 => PortalContrast::High,
        _ => PortalContrast::NoPreference,
    }
}

fn portal_reduced_motion(value: u32) -> PortalReducedMotion {
    match value {
        1 => PortalReducedMotion::Reduced,
        _ => PortalReducedMotion::NoPreference,
    }
}

fn portal_color_scheme(value: u32) -> PortalColorScheme {
    match value {
        1 => PortalColorScheme::PreferDark,
        2 => PortalColorScheme::PreferLight,
        _ => PortalColorScheme::NoPreference,
    }
}

#[derive(Debug)]
pub enum SettingsPortalError {
    DBusProtocol(zbus::Error),
}

impl fmt::Display for SettingsPortalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DBusProtocol(error) => write!(f, "Settings portal D-Bus error: {error}"),
        }
    }
}

impl std::error::Error for SettingsPortalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DBusProtocol(error) => Some(error),
        }
    }
}

impl From<zbus::Error> for SettingsPortalError {
    fn from(value: zbus::Error) -> Self {
        Self::DBusProtocol(value)
    }
}

impl From<zbus::fdo::Error> for SettingsPortalError {
    fn from(value: zbus::fdo::Error) -> Self {
        Self::DBusProtocol(zbus::Error::FDO(Box::new(value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt as _;
    use std::time::Duration;
    use zbus::Variant;

    fn owned(value: u32) -> OwnedVariant {
        Variant::from(value).try_into().unwrap()
    }

    fn appearance_map(
        contrast: u32,
        reduced_motion: u32,
        color_scheme: u32,
    ) -> HashMap<String, HashMap<String, OwnedVariant>> {
        HashMap::from([(
            APPEARANCE_NAMESPACE.to_owned(),
            HashMap::from([
                (CONTRAST_KEY.to_owned(), owned(contrast)),
                (REDUCED_MOTION_KEY.to_owned(), owned(reduced_motion)),
                (COLOR_SCHEME_KEY.to_owned(), owned(color_scheme)),
            ]),
        )])
    }

    #[test]
    fn appearance_parser_handles_known_unknown_missing_and_wrong_types() {
        assert_eq!(
            parse_appearance(&appearance_map(1, 1, 2)),
            Appearance {
                contrast: PortalContrast::High,
                reduced_motion: PortalReducedMotion::Reduced,
                color_scheme: PortalColorScheme::PreferLight,
            }
        );
        assert_eq!(
            parse_appearance(&appearance_map(0, 0, 1)),
            Appearance {
                contrast: PortalContrast::NoPreference,
                reduced_motion: PortalReducedMotion::NoPreference,
                color_scheme: PortalColorScheme::PreferDark,
            }
        );
        assert_eq!(
            parse_appearance(&appearance_map(7, 5, 9)),
            Appearance::default()
        );
        assert_eq!(parse_appearance(&HashMap::new()), Appearance::default());

        let wrong = HashMap::from([(
            APPEARANCE_NAMESPACE.to_owned(),
            HashMap::from([(
                CONTRAST_KEY.to_owned(),
                Variant::from("high").try_into().unwrap(),
            )]),
        )]);
        assert_eq!(parse_appearance(&wrong), Appearance::default());

        let wrong_motion = HashMap::from([(
            APPEARANCE_NAMESPACE.to_owned(),
            HashMap::from([(
                REDUCED_MOTION_KEY.to_owned(),
                Variant::from("reduced").try_into().unwrap(),
            )]),
        )]);
        assert_eq!(parse_appearance(&wrong_motion), Appearance::default());
    }

    #[test]
    fn setting_changed_parser_filters_and_applies_changes() {
        assert_eq!(
            parse_setting_changed(APPEARANCE_NAMESPACE, CONTRAST_KEY, &owned(1)),
            Some(AppearanceChange::Contrast(PortalContrast::High))
        );
        assert_eq!(
            parse_setting_changed(APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY, &owned(1)),
            Some(AppearanceChange::ColorScheme(PortalColorScheme::PreferDark))
        );
        assert_eq!(
            parse_setting_changed(APPEARANCE_NAMESPACE, REDUCED_MOTION_KEY, &owned(1)),
            Some(AppearanceChange::ReducedMotion(
                PortalReducedMotion::Reduced
            ))
        );
        assert_eq!(
            parse_setting_changed(APPEARANCE_NAMESPACE, REDUCED_MOTION_KEY, &owned(0)),
            Some(AppearanceChange::ReducedMotion(
                PortalReducedMotion::NoPreference
            ))
        );
        assert_eq!(
            parse_setting_changed(APPEARANCE_NAMESPACE, REDUCED_MOTION_KEY, &owned(4)),
            Some(AppearanceChange::ReducedMotion(
                PortalReducedMotion::NoPreference
            ))
        );
        assert_eq!(
            parse_setting_changed("org.example", REDUCED_MOTION_KEY, &owned(1)),
            None
        );
        assert_eq!(
            parse_setting_changed(APPEARANCE_NAMESPACE, CONTRAST_KEY, &owned(8)),
            Some(AppearanceChange::Contrast(PortalContrast::NoPreference))
        );
        assert_eq!(
            parse_setting_changed("org.example", CONTRAST_KEY, &owned(1)),
            None
        );
        assert_eq!(
            parse_setting_changed(APPEARANCE_NAMESPACE, "other", &owned(1)),
            None
        );

        let mut appearance = Appearance::default();
        appearance.apply(AppearanceChange::Contrast(PortalContrast::High));
        appearance.apply(AppearanceChange::ReducedMotion(
            PortalReducedMotion::Reduced,
        ));
        appearance.apply(AppearanceChange::ColorScheme(
            PortalColorScheme::PreferLight,
        ));
        assert_eq!(appearance.contrast, PortalContrast::High);
        assert_eq!(appearance.reduced_motion, PortalReducedMotion::Reduced);
        assert_eq!(appearance.color_scheme, PortalColorScheme::PreferLight);
    }

    struct MockSettings;

    #[zbus::interface(name = "org.freedesktop.portal.Settings")]
    impl MockSettings {
        fn read_all(
            &self,
            _namespaces: Vec<&str>,
        ) -> HashMap<String, HashMap<String, OwnedVariant>> {
            appearance_map(0, 1, 1)
        }
    }

    /// Real zbus round trip against an in-process mock. Run under `dbus-run-session` in headless
    /// environments. A real desktop's already-owned portal name is never claimed or replaced.
    #[tokio::test(flavor = "multi_thread")]
    async fn read_all_and_setting_changed_round_trip_over_the_session_bus() {
        let server =
            match tokio::time::timeout(Duration::from_secs(2), zbus::Connection::session()).await {
                Ok(Ok(connection)) => connection,
                Ok(Err(error)) => {
                    eprintln!("skip: no session bus: {error}");
                    return;
                }
                Err(_) => {
                    eprintln!("skip: session bus connection timed out");
                    return;
                }
            };
        let dbus = match zbus::fdo::DBusProxy::new(&server).await {
            Ok(proxy) => proxy,
            Err(error) => {
                eprintln!("skip: no D-Bus daemon proxy: {error}");
                return;
            }
        };
        let portal_bus_name = zbus::names::BusName::try_from(PORTAL_DESKTOP_BUS).unwrap();
        match dbus.name_has_owner(portal_bus_name).await {
            Ok(false) => {}
            Ok(true) => {
                eprintln!("skip: the real desktop portal owns its bus name");
                return;
            }
            Err(error) => {
                eprintln!("skip: portal ownership could not be checked: {error}");
                return;
            }
        }
        if let Err(error) = server.request_name(PORTAL_DESKTOP_BUS).await {
            eprintln!("skip: mock portal name could not be claimed: {error}");
            return;
        }
        server
            .object_server()
            .at(PORTAL_DESKTOP_PATH, MockSettings)
            .await
            .expect("register the mock Settings portal");

        let portal = SettingsPortal::connect()
            .await
            .expect("connect mock client");
        let mut changes = portal
            .receive_setting_changed()
            .await
            .expect("subscribe to mock SettingChanged");
        assert_eq!(
            portal
                .read_appearance()
                .await
                .expect("ReadAll mock response"),
            Appearance {
                contrast: PortalContrast::NoPreference,
                reduced_motion: PortalReducedMotion::Reduced,
                color_scheme: PortalColorScheme::PreferDark,
            }
        );

        server
            .emit_signal(
                None::<&str>,
                PORTAL_DESKTOP_PATH,
                SETTINGS_INTERFACE,
                "SettingChanged",
                &(APPEARANCE_NAMESPACE, CONTRAST_KEY, Variant::from(1u32)),
            )
            .await
            .expect("emit mock SettingChanged");
        let message = tokio::time::timeout(Duration::from_secs(2), changes.next())
            .await
            .expect("SettingChanged timed out")
            .expect("signal stream closed");
        assert_eq!(
            parse_setting_changed_message(&message).expect("parse mock SettingChanged"),
            Some(AppearanceChange::Contrast(PortalContrast::High))
        );
    }
}
