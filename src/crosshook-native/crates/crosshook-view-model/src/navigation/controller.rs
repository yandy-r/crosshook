//! Runtime controller identity and legend selection, independent of the input backend.

use crate::ViewModel;

/// USB vendor ID used by Valve's physical and Steam Input devices.
pub const VALVE: u16 = 0x28de;

/// Which button glyphs the legend draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadLayout {
    /// Xbox letter and bumper labels.
    Xbox,
    /// PlayStation geometric face buttons and numbered shoulders.
    PlayStation,
    /// Steam Deck letter and numbered shoulder labels.
    SteamDeck,
    /// Neutral button positions for controllers with unknown labels.
    Generic,
}

impl PadLayout {
    /// Every supported glyph family.
    pub const ALL: [Self; 4] = [
        Self::Xbox,
        Self::PlayStation,
        Self::SteamDeck,
        Self::Generic,
    ];
}

/// Identity classes used to distinguish Steam Input mirrors from physical pads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceClass {
    /// Steam Input's virtual Xbox-compatible output.
    SteamVirtual,
    /// The Deck's integrated controller.
    SteamDeckBuiltin,
    /// A controller with a reported vendor ID.
    ExternalPhysical,
    /// A device without enough metadata to determine its origin.
    Unknown,
}

/// An owned, runtime-only summary. Raw device names are only used during classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    /// USB vendor ID, if reported.
    pub vendor: Option<u16>,
    /// USB product ID, if reported.
    pub product: Option<u16>,
    /// Device origin, when identifiable.
    pub class: DeviceClass,
    /// Glyph family before resolving a Steam Input mirror or a Deck session default.
    pub layout: PadLayout,
}

const VALVE_PRODUCTS: [(u16, DeviceClass, PadLayout); 2] = [
    (0x11ff, DeviceClass::SteamVirtual, PadLayout::Xbox),
    (0x1205, DeviceClass::SteamDeckBuiltin, PadLayout::SteamDeck),
];
const VALVE_NAMES: [(&str, DeviceClass, PadLayout); 2] = [
    (
        "steam virtual gamepad",
        DeviceClass::SteamVirtual,
        PadLayout::Xbox,
    ),
    (
        "steam deck",
        DeviceClass::SteamDeckBuiltin,
        PadLayout::SteamDeck,
    ),
];
const VENDORS: [(u16, PadLayout); 2] =
    [(0x045e, PadLayout::Xbox), (0x054c, PadLayout::PlayStation)];
const NAMES: [(&str, PadLayout); 5] = [
    ("xbox", PadLayout::Xbox),
    ("x-box", PadLayout::Xbox),
    ("dualsense", PadLayout::PlayStation),
    ("dualshock", PadLayout::PlayStation),
    ("playstation", PadLayout::PlayStation),
];

impl Device {
    /// An active pad for which the input backend has no identity.
    pub const UNIDENTIFIED: Self = Self {
        vendor: None,
        product: None,
        class: DeviceClass::Unknown,
        layout: PadLayout::Generic,
    };

    /// Prefer recognized IDs, then try device names in caller order (OS name first).
    /// Only Valve products and names can identify a Deck controller or Steam Input mirror.
    pub fn classify(vendor: Option<u16>, product: Option<u16>, names: &[&str]) -> Self {
        let mut class = if vendor.is_some() {
            DeviceClass::ExternalPhysical
        } else {
            DeviceClass::Unknown
        };
        let mut layout = PadLayout::Generic;
        if let Some((_, kind, glyphs)) = VALVE_PRODUCTS
            .iter()
            .find(|(id, _, _)| vendor == Some(VALVE) && product == Some(*id))
        {
            (class, layout) = (*kind, *glyphs);
        } else if let Some((_, glyphs)) = VENDORS.iter().find(|(id, _)| vendor == Some(*id)) {
            layout = *glyphs;
        } else {
            for name in names {
                let name = name.to_ascii_lowercase();
                if let Some((_, kind, glyphs)) = VALVE_NAMES.iter().find(|(pattern, _, _)| {
                    matches!(vendor, None | Some(VALVE)) && name.contains(pattern)
                }) {
                    (class, layout) = (*kind, *glyphs);
                    break;
                }
                if let Some((_, glyphs)) = NAMES.iter().find(|(pattern, _)| name.contains(pattern))
                {
                    layout = *glyphs;
                    break;
                }
            }
        }
        Self {
            vendor,
            product,
            class,
            layout,
        }
    }
}

/// Changes to the device driving controller navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendIntent {
    /// The input adapter resolved the active pad, preferring a physical mirror when known.
    /// An active pad with missing metadata should be supplied as a generic device.
    ActiveDeviceChanged(Option<Device>),
}

/// The latest active device for the controller legend.
#[derive(Debug, Default)]
pub struct ControllerLegend {
    active: Option<Device>,
}

impl ControllerLegend {
    /// Selects glyphs using the active device and the shell's startup default.
    /// Steam Input can hide the built-in controller's identity in a Deck session.
    pub fn layout(&self, session_default: PadLayout) -> PadLayout {
        match self.active {
            Some(device)
                if device.class == DeviceClass::SteamVirtual
                    && session_default == PadLayout::SteamDeck =>
            {
                session_default
            }
            Some(device) => device.layout,
            None => session_default,
        }
    }
}

impl ViewModel for ControllerLegend {
    type Intent = LegendIntent;
    type Effect = std::convert::Infallible;

    fn reduce(&mut self, intent: LegendIntent) -> Vec<Self::Effect> {
        let LegendIntent::ActiveDeviceChanged(device) = intent;
        self.active = device;
        Vec::new()
    }
}

#[cfg(test)]
mod tests;
