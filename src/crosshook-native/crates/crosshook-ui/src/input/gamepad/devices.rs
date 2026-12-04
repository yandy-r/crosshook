//! Gamepad identity and prompt layout. Device names are used only for classification.

use crosshook_widgets::icons::PadLayout;

pub const VALVE: u16 = 0x28de;
const SONY: u16 = 0x054c;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceClass {
    SteamVirtual,
    SteamDeckBuiltin,
    ExternalPhysical,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    pub vendor: Option<u16>,
    pub product: Option<u16>,
    pub class: DeviceClass,
    pub layout: PadLayout,
}

impl Device {
    pub fn classify(vendor: Option<u16>, product: Option<u16>, name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let class = match (vendor, product) {
            (Some(VALVE), Some(0x11ff)) => DeviceClass::SteamVirtual,
            (Some(VALVE), Some(0x1205)) => DeviceClass::SteamDeckBuiltin,
            (None | Some(VALVE), _) if name.contains("steam virtual gamepad") => {
                DeviceClass::SteamVirtual
            }
            (None | Some(VALVE), _) if name.contains("steam deck") => DeviceClass::SteamDeckBuiltin,
            (Some(_), _) => DeviceClass::ExternalPhysical,
            _ => DeviceClass::Unknown,
        };
        let layout = match class {
            DeviceClass::SteamDeckBuiltin => PadLayout::SteamDeck,
            DeviceClass::SteamVirtual => PadLayout::Xbox,
            _ if vendor == Some(SONY)
                || ["dualsense", "dualshock", "playstation"]
                    .iter()
                    .any(|family| name.contains(family)) =>
            {
                PadLayout::PlayStation
            }
            _ => PadLayout::Xbox,
        };
        Self {
            vendor,
            product,
            class,
            layout,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_names_classify_devices_and_glyphs() {
        use DeviceClass::*;
        use PadLayout::*;
        for (vendor, product, name, class, layout) in [
            (Some(VALVE), Some(0x11ff), "", SteamVirtual, Xbox),
            (
                Some(VALVE),
                Some(0x1205),
                "Controller",
                SteamDeckBuiltin,
                SteamDeck,
            ),
            (None, None, "Steam Virtual Gamepad", SteamVirtual, Xbox),
            (
                None,
                None,
                "Steam Deck Controller",
                SteamDeckBuiltin,
                SteamDeck,
            ),
            (
                Some(VALVE),
                Some(0x1102),
                "Steam Controller",
                ExternalPhysical,
                Xbox,
            ),
            (
                Some(SONY),
                Some(0x0ce6),
                "Wireless Controller",
                ExternalPhysical,
                PlayStation,
            ),
            (
                Some(0x045e),
                Some(0x0b13),
                "Xbox Wireless Controller",
                ExternalPhysical,
                Xbox,
            ),
            (
                None,
                None,
                "DualSense Wireless Controller",
                Unknown,
                PlayStation,
            ),
            (None, None, "Controller", Unknown, Xbox),
        ] {
            assert_eq!(
                Device::classify(vendor, product, name),
                Device {
                    vendor,
                    product,
                    class,
                    layout
                }
            );
        }
    }
}
