use super::*;
use crate::testing::Script;

#[test]
fn identifies_glyph_families_from_ids_and_names() {
    use DeviceClass::*;
    use PadLayout::*;
    for (vendor, product, names, class, layout) in [
        (
            Some(VALVE),
            Some(0x1205),
            &[][..],
            SteamDeckBuiltin,
            SteamDeck,
        ),
        (
            Some(VALVE),
            Some(0x11ff),
            &["Steam Deck"][..],
            SteamVirtual,
            Xbox,
        ),
        (
            Some(VALVE),
            Some(0x1102),
            &["Steam Controller"][..],
            ExternalPhysical,
            Generic,
        ),
        (
            Some(0x045e),
            Some(0x0b13),
            &["DualSense"][..],
            ExternalPhysical,
            Xbox,
        ),
        (
            Some(0x054c),
            Some(0x0ce6),
            &["Wireless Controller"][..],
            ExternalPhysical,
            PlayStation,
        ),
        (
            Some(0x054c),
            Some(0x05c4),
            &[][..],
            ExternalPhysical,
            PlayStation,
        ),
        (
            None,
            None,
            &["STEAM DECK Controller"][..],
            SteamDeckBuiltin,
            SteamDeck,
        ),
        (
            None,
            None,
            &["Steam Virtual Gamepad"][..],
            SteamVirtual,
            Xbox,
        ),
        (
            None,
            None,
            &["Controller", "DualShock 4"][..],
            Unknown,
            PlayStation,
        ),
        (None, None, &["X-Box 360 Pad"][..], Unknown, Xbox),
        (
            None,
            None,
            &["PlayStation Controller"][..],
            Unknown,
            PlayStation,
        ),
        (
            Some(0x1234),
            Some(0x1205),
            &["Steam Deck"][..],
            ExternalPhysical,
            Generic,
        ),
        (None, None, &["Wireless Controller"][..], Unknown, Generic),
    ] {
        assert_eq!(
            Device::classify(vendor, product, names),
            Device {
                vendor,
                product,
                class,
                layout
            },
            "{names:?}",
        );
    }
    assert_eq!(Device::classify(None, None, &[]), Device::UNIDENTIFIED);
}

#[test]
fn the_active_device_wins_over_the_startup_default_until_it_is_lost() {
    use PadLayout::*;
    let device = |vendor, product| Some(Device::classify(Some(vendor), Some(product), &[]));
    let xbox = device(0x045e, 0x0b13);
    let sony = device(0x054c, 0x0ce6);
    let deck = device(VALVE, 0x1205);
    let steam = device(VALVE, 0x11ff);
    let check = |default, expected| {
        move |legend: &ControllerLegend| {
            assert_eq!(legend.layout(default), expected);
        }
    };
    use LegendIntent::ActiveDeviceChanged as Active;
    let _ = Script::new(ControllerLegend::default())
        .assert_state(check(SteamDeck, SteamDeck))
        .step(Active(xbox), [])
        .assert_state(check(SteamDeck, Xbox))
        .step(Active(sony), [])
        .assert_state(check(SteamDeck, PlayStation))
        .step(Active(deck), [])
        .assert_state(check(Xbox, SteamDeck))
        .step(Active(steam), [])
        .assert_state(check(Xbox, Xbox))
        .assert_state(check(SteamDeck, SteamDeck))
        .step(Active(Some(Device::UNIDENTIFIED)), [])
        .assert_state(check(SteamDeck, Generic))
        .step(Active(None), [])
        .assert_state(check(Xbox, Xbox));
}
