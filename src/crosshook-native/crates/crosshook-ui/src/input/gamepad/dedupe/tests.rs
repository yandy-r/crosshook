use super::*;
use crosshook_widgets::focus::Dir;

const DECK: Id = Id(0);
const VIRTUAL: Id = Id(1);
const XBOX: Id = Id(2);
const SONY: Id = Id(3);

fn pad(id: Id) -> Device {
    let (vendor, product) = match id {
        DECK => (VALVE, 0x1205),
        VIRTUAL => (VALVE, 0x11ff),
        XBOX => (0x045e, 0x0b13),
        _ => (0x054c, 0x0ce6),
    };
    Device::classify(Some(vendor), Some(product), &[])
}

fn setup(ids: &[Id]) -> Dedupe {
    let mut policy = Dedupe::default();
    policy.inventory(ids.iter().map(|&id| (id, pad(id))).collect());
    policy
}

#[test]
fn valve_and_external_mirrors_coalesce_in_both_orders() {
    for action in [
        GamepadIntent::Confirm,
        GamepadIntent::Back,
        GamepadIntent::ZoneNext,
        GamepadIntent::ZonePrevious,
        GamepadIntent::Move(Dir::Down),
    ] {
        for (first, second, expected) in [
            (DECK, VIRTUAL, [false, true]),
            (VIRTUAL, DECK, [true, false]),
            (XBOX, VIRTUAL, [true, false]),
            (VIRTUAL, XBOX, [true, false]),
        ] {
            let mut policy = setup(&[first, second]);
            let start = Instant::now();
            for (id, ms, emit) in [(first, 0, expected[0]), (second, 10, expected[1])] {
                assert_eq!(
                    policy
                        .input(
                            id,
                            Some(action),
                            true,
                            false,
                            start + Duration::from_millis(ms)
                        )
                        .emit,
                    emit,
                    "{first:?}, {second:?}, {action:?}"
                );
            }
            let physical = if first == VIRTUAL { second } else { first };
            assert!(policy.suppressed(physical));
            assert_eq!(policy.active(), Some(VIRTUAL));
            policy.disconnect(VIRTUAL);
            assert!(!policy.suppressed(physical));
        }
    }
}

#[test]
fn takeover_requires_deliberate_input_and_idle_time() {
    let mut policy = setup(&[VIRTUAL, XBOX, SONY]);
    let start = Instant::now();
    for (id, ms, action, button, held, emit, active) in [
        (
            VIRTUAL,
            0,
            Some(GamepadIntent::Confirm),
            true,
            false,
            true,
            VIRTUAL,
        ),
        (
            XBOX,
            100,
            Some(GamepadIntent::Back),
            true,
            false,
            false,
            VIRTUAL,
        ),
        (
            XBOX,
            299,
            Some(GamepadIntent::Move(Dir::Down)),
            false,
            false,
            false,
            VIRTUAL,
        ),
        (XBOX, 300, None, false, false, false, VIRTUAL),
        (
            XBOX,
            300,
            Some(GamepadIntent::Move(Dir::Down)),
            false,
            false,
            true,
            XBOX,
        ),
        (
            SONY,
            1_000,
            Some(GamepadIntent::ZoneNext),
            true,
            true,
            false,
            XBOX,
        ),
        (
            SONY,
            1_000,
            Some(GamepadIntent::ZoneNext),
            true,
            false,
            true,
            SONY,
        ),
    ] {
        assert_eq!(
            policy
                .input(id, action, button, held, start + Duration::from_millis(ms))
                .emit,
            emit,
            "{ms}, {id:?}"
        );
        assert_eq!(policy.active(), Some(active));
        assert!(
            !policy.suppressed(XBOX),
            "an external pad with Steam Input disabled is independent"
        );
    }
}

#[test]
fn disconnect_releases_ownership_but_still_coalesces_the_last_action() {
    for (delay, duplicate) in [(10, true), (40, true), (41, false), (1_000, false)] {
        let mut policy = setup(&[XBOX, SONY]);
        let start = Instant::now();
        let action = Some(GamepadIntent::ZonePrevious);
        assert!(policy.input(XBOX, action, true, false, start).emit);
        policy.disconnect(SONY);
        assert_eq!(policy.active(), Some(XBOX));
        policy.disconnect(XBOX);
        assert_eq!(policy.active(), None);
        policy.inventory(vec![(SONY, pad(SONY))]);
        assert!(!policy.input(SONY, None, false, false, start).track);
        let decision = policy.input(
            SONY,
            action,
            true,
            false,
            start + Duration::from_millis(delay),
        );
        assert_eq!(
            decision,
            Decision {
                track: true,
                emit: !duplicate
            }
        );
        assert_eq!(policy.active(), Some(SONY));
    }
}

#[test]
fn a_rescan_replaces_removed_active_devices_and_drops_stale_mirror_evidence() {
    let mut policy = setup(&[XBOX, SONY, VIRTUAL]);
    let now = Instant::now();
    let action = Some(GamepadIntent::Confirm);
    assert!(policy.input(XBOX, action, true, false, now).emit);
    assert!(!policy.input(VIRTUAL, action, true, false, now).emit);
    assert!(policy.suppressed(XBOX));
    policy.inventory(vec![(XBOX, pad(XBOX)), (SONY, pad(SONY))]);
    assert!(!policy.suppressed(XBOX));
    assert_eq!(policy.active(), None);
    assert!(
        policy
            .input(SONY, Some(GamepadIntent::Back), true, false, now)
            .emit
    );
}

#[test]
fn a_virtual_button_edge_only_matches_one_physical_pad() {
    let mut policy = setup(&[XBOX, SONY, VIRTUAL]);
    let now = Instant::now();
    let action = Some(GamepadIntent::Confirm);
    policy.input(VIRTUAL, action, true, false, now);
    policy.input(XBOX, action, true, false, now);
    policy.input(SONY, action, true, false, now);
    assert!(policy.suppressed(XBOX));
    assert!(!policy.suppressed(SONY));
}

#[test]
fn physical_button_mirrored_to_a_virtual_axis_updates_the_prompt_family() {
    let mut policy = setup(&[SONY, VIRTUAL]);
    let start = Instant::now();
    let action = Some(GamepadIntent::Move(Dir::Down));
    assert!(policy.input(VIRTUAL, action, false, false, start).emit);
    assert!(
        !policy
            .input(SONY, action, true, true, start + Duration::from_millis(10))
            .emit
    );
    assert!(policy.suppressed(SONY));
    assert_eq!(policy.active(), Some(VIRTUAL));
    assert_eq!(policy.active_device(), Some(pad(SONY)));
}
