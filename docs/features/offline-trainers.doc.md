# Offline Trainers

CrossHook scores how ready each profile is to launch its trainer without a network connection. The score appears on the Health dashboard, where a profile's offline badge opens a dialog that explains the trainer type, what limits offline use and how to verify the trainer file.

## Table of Contents

- [Offline readiness score](#offline-readiness-score)
- [Trainer types](#trainer-types)
- [Trainer hash verification](#trainer-hash-verification)
- [Aurora offline keys](#aurora-offline-keys)
- [WeMod](#wemod)
- [The offline trainer dialog](#the-offline-trainer-dialog)
- [Troubleshooting](#troubleshooting)

## Offline readiness score

Each profile gets a score from 0 to 100, made of these checks:

| Check                                      | Points |
| ------------------------------------------ | ------ |
| The trainer executable is present          | 30     |
| The trainer file hash is verified          | 15     |
| The game executable is present             | 20     |
| A Proton path is configured                | 15     |
| The Wine prefix exists                     | 10     |
| The trainer type does not need the network | 10     |

A profile without a trainer keeps the 15 hash points, since there is no file to verify, and shows as **Unknown** (state `unconfigured`).

The trainer type also caps the score (see below). The badge reads:

- **Offline Ready**: 80 or more.
- **Partial**: 50 to 79.
- **Not Ready**: below 50.
- **Unknown**: no score yet, or no trainer configured.

A missing trainer, a hash that could not be verified, a missing game executable or a missing Proton is listed as a **blocking** reason.

## Trainer types

| Trainer type             | Offline support                                                            | Score cap |
| ------------------------ | -------------------------------------------------------------------------- | --------- |
| Standalone / FLiNG-style | Works fully offline.                                                       | 100       |
| Cheat Engine             | Works fully offline.                                                       | 100       |
| Aurora                   | Works offline after offline keys are activated.                            | 90        |
| WeMod                    | Works offline only within a recently signed-in session. Needs the network. | 90        |
| PLITCH                   | Works offline after offline keys are activated.                            | 80        |
| Unknown                  | Offline support is unknown.                                                | 90        |

## Trainer hash verification

CrossHook records the SHA-256 of the trainer file so it can tell when the file changed. **Verify trainer hash** in the offline trainer dialog checks the file's size and modified time, and hashes it again when either changed. The result shows the hash, the file size and whether the file is unchanged since the last check. A successful check then re-checks the profile, so its readiness score and badge follow. Verify again after you update a trainer, so offline checks stay green.

Verification fails when the profile has no trainer path or the file is missing or unreadable. Without a usable metadata store (its database could not be opened, is read-only or is busy), readiness checks, verification and the launch-time readiness warning still run: the trainer is hashed from the file each time, no baseline is stored, and the report says the hash was not cached. **Update stored hash** then reports that the new baseline was not saved, and the hash mismatch warning stays.

## Aurora offline keys

On desktop Linux, Aurora can work offline after you activate offline keys from Aurora on Windows (or a Windows VM) for the same trainer build. Then copy the license bundle into your Wine prefix if Aurora expects it there.

1. Open Aurora on Windows with the same trainer version and sign in if required.
2. Use Aurora's offline / export key flow to generate device-bound keys.
3. Copy any exported license or config files into the prefix path configured in the profile.
4. Launch from CrossHook; hash verification helps confirm the trainer binary matches.

**On Steam Deck, Aurora is online only.** Its offline license keys are tied to Windows hardware IDs. Expect to run Aurora online on the Deck, or use a desktop Windows PC for offline key activation.

## WeMod

WeMod may require periodic online checks for some titles. For the best offline results, prefer trainers marked as fully offline-capable, and keep the trainer binary unchanged so hash checks stay green.

## The offline trainer dialog

Select a profile on the Health dashboard to show its details, then activate its offline badge. The dialog shows:

- the profile and its offline readiness;
- the trainer type and what it means offline;
- what limits this profile's offline use;
- the Aurora or WeMod setup, when it applies;
- the offline requirements;
- the trainer hash, with **Verify trainer hash**.

**Copy details** places a plain-text summary on the clipboard, for a bug report or a forum post. **Offline trainer guide** opens this page. Escape, the controller's B button or **Close** closes the dialog.

## Troubleshooting

- **The badge says Unknown.** The profile has no trainer path. Set the trainer path in the profile, then use **Re-check All**.
- **The Offline column shows —.** Readiness has not been checked for the profile yet. It fills in after the startup readiness scan or **Re-check All**.
- **The hash is not verified.** Make sure the trainer file exists and is readable, then use **Verify trainer hash**.
- **The score stops at 90 or 80.** The trainer type caps it; see [Trainer types](#trainer-types).
