//! Privacy-safe gamepad attachment for the native diagnostic bundle.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GamepadClass {
    SteamVirtual,
    SteamDeckBuiltin,
    ExternalPhysical,
    Unknown,
}

/// Runtime snapshot. Excludes device names, paths and persistent identifiers.
#[derive(Debug, Clone, Serialize)]
pub struct GamepadDiagnostic {
    pub classification: GamepadClass,
    pub vendor_product: String,
    pub active: bool,
    pub suppressed: bool,
}

impl GamepadDiagnostic {
    pub fn new(
        classification: GamepadClass,
        vendor: Option<u16>,
        product: Option<u16>,
        active: bool,
        suppressed: bool,
    ) -> Self {
        let hex = |id: Option<u16>| id.map_or_else(|| "????".to_owned(), |id| format!("{id:04x}"));
        Self {
            classification,
            vendor_product: format!("{}:{}", hex(vendor), hex(product)),
            active,
            suppressed,
        }
    }
}

/// Serializes the connected devices for an additional diagnostics attachment.
pub fn gamepads_json(devices: &[GamepadDiagnostic]) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec_pretty(devices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_snapshot_contains_only_the_safe_controller_facts() {
        let devices = [
            GamepadDiagnostic::new(
                GamepadClass::SteamVirtual,
                Some(0x28de),
                Some(0x11ff),
                true,
                false,
            ),
            GamepadDiagnostic::new(GamepadClass::Unknown, None, None, false, true),
        ];
        let json: serde_json::Value =
            serde_json::from_slice(&gamepads_json(&devices).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!([
                {"classification": "steam_virtual", "vendor_product": "28de:11ff", "active": true, "suppressed": false},
                {"classification": "unknown", "vendor_product": "????:????", "active": false, "suppressed": true}
            ])
        );
    }
}
