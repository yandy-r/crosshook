# Native parity checklist for Community

- Classic route `community` in `src/components/pages/CommunityPage.tsx` and `src/components/CommunityBrowser.tsx`
- Native Browse route in `crosshook-ui/src/screens/community` and `crosshook-ui/src/shell/view/community.rs`
- Tracking [YAN-907](https://linear.app/itcn/issue/YAN-907) and [CrossHook #999](https://github.com/yandy-r/crosshook/issues/999)
- [Browse fixture](../../../src/crosshook-native/crates/crosshook-ui/src/screens/community/browse/tests.rs), [shell interaction tests](../../../src/crosshook-native/crates/crosshook-ui/src/shell/view/community/tests.rs), and [Classic twin](../../../src/crosshook-native/crates/crosshook-app/src/services/community/tests/wizard.rs)

## Behavior and services

| Classic behavior                | Native behavior                                                                                                                                                                                                                                                         | Headless evidence                                                                                                                                                               |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Add, remove, and sync taps      | CommunityService validates and normalizes subscriptions. The sync feed reports progress and cancels the started job.                                                                                                                                                    | App Community tap, cancellation, and sync tests. GPUI tap panel tests.                                                                                                          |
| Browse shared profiles          | The Community catalog starts from current subscriptions and filters, ranks, and pages profiles in the content zone.                                                                                                                                                     | App branch and pin tests, view-model request and paging tests, and GPUI 1,000-row fixture.                                                                                      |
| Browse offline or with no index | Offline Mode reads indexed results and labels them cached. The filesystem fallback keeps unpinned checkout entries and leaves tap settings usable.                                                                                                                      | App and GPUI Community catalog and tap tests.                                                                                                                                   |
| Review and adjust a profile     | The wizard reuses the editor sections. It presents Classic's persistent summary as step five.                                                                                                                                                                           | Wizard reducer steps and GPUI modal tests.                                                                                                                                      |
| Differs for advanced settings   | The native wizard starts from profile defaults and carries only the editable identity, active runner and trainer fields, and optional trainer digest. Details lists omitted settings. Advanced launch options are available in the regular profile editor after import. | App allow-list TOML test covers catalog and selected-file sources in all three runners, including a draft sent directly to save. GPUI checks the reset notice and digest field. |
| Validate and save               | App launch service uses the core request builder for preview and validation. Community rechecks catalog authorization and saves through ProfileWriter.                                                                                                                  | App containment and Classic twin byte-parity tests. GPUI covers the source error and saves a validated draft with an edited trainer digest from step five.                      |
| Export a Community JSON         | The existing portal path normalization and export-target service write the selected saved profile.                                                                                                                                                                      | App export-target tests and GPUI keyboard selection with a scripted save dialog.                                                                                                |

Tap subscriptions use the existing TOML settings. The SQLite catalog uses schema v29. Filters, sync progress, and wizard state live in memory.

The Classic twin is byte-identical when the manifest supplies only reviewed fields, the remaining settings have their defaults, and both imports make the same edits. This includes profiles with a metadata-only trainer digest. [Classic and shared-service follow-up](https://linear.app/itcn/issue/YAN-3033/require-field-review-before-classic-community-import-saves-launch).

## Focus and accessibility

- Browse uses Sidebar and Content. Its initial content control is search. The virtual list uses arrows and Enter for its cursor and activation.
- The wizard uses the ModalStack Overlay zone. Escape and B dismiss the modal, and its lack of modal sections keeps LB/RB from changing the step.
- Tap validation and invalid import sources display an alert at the associated field. Sync progress and cached results have status labels.

## Hardware checks

Run the three checks in the [M4 manual follow-up](https://linear.app/itcn/issue/YAN-3034/m4-01-follow-up-verify-native-community-with-a-controller-and-flatpak).

- Complete an import with A, B, and the D-pad and without a mouse.
- Export from the save portal in the Flatpak.
- Sync the default tap inside the Flatpak online, then verify cached browsing and disabled sync in Offline Mode.

The headless run uses GPUI element observations. Pixel baselines can be recorded on the Ubuntu 24.04 bless host if visual approval is required.
