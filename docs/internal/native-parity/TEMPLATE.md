# Native parity checklist

- Classic screen and route
- Native screen and route
- Tracking issue
- Fixture and test paths

## Behavior

- [ ] Inventory Classic actions, keyboard shortcuts and navigation outcomes.
- [ ] Exercise the main flow, loading, empty, error and recovery states.
- [ ] Confirm persisted edits, offline behavior and startup with an unavailable store where applicable.
- [ ] Record approved differences and link the decision.

## IPC and application services

| Classic command or event | Payload or observable result | Native service, effect or event | Test |
| ------------------------ | ---------------------------- | ------------------------------- | ---- |
|                          |                              |                                 |      |

- [ ] Compare success, failure, cancellation and event ordering where applicable.
- [ ] Verify writes through the application service and reload the result from the fixture store.

## Focus and zones

- [ ] Record the initial focus and the Sidebar, Content, Inspector, and Overlay controls that exist on this screen.
- [ ] Cover Tab and Shift+Tab, arrows, F6 and Shift+F6, and route focus restoration.
- [ ] Cover disabled, hidden and removed controls, keyboard activation, and modal entry, containment and return.

## Accessibility

- [ ] Assert accessible role, name, value and state for important controls.
- [ ] Record the expected announcement for validation, loading, or modal changes.
- [ ] Record real display, screen-reader, GPU or controller results when the port requires hardware testing. Link any follow-up.

## Snapshots

| Scenario | Fixture state and viewport | Approved hash | CI evidence |
| -------- | -------------------------- | ------------- | ----------- |
|          |                            |               |             |

- [ ] Review the current image and the diff for each changed baseline.
