# Icon map: Classic → native UI

Every icon the Classic React UI draws today, and the `crosshook_widgets::icons::Icon` that replaces it in the native UI (M1-47, YAN-862). Paths are relative to `src/crosshook-native/`.

`icons::tests::icon_map_matches_the_enum` reads this file: every `Icon` variant must appear as a backticked `Icon::Name` in a table row, and every icon named there must exist. Add a row before adding an icon; remove the row with the icon.

## Decision

**Lucide SVGs, embedded per icon, drawn with gpui's `svg()` element.** Not an icon font.

| Option                                      | Size                                                                                                                                    | Licence                                                                                                          | Fit                                                                                                                                                            |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Lucide SVGs (chosen)**                    | Only used icons are embedded: 60 SVGs, 31 KB of source. Lucide icons are 0.2–0.6 KB each.                                               | ISC, and MIT for Feather-derived Lucide icons (both texts in one file); CC0 (Kenney glyphs); custom art is ours. | gpui already ships an SVG rasterizer (`resvg`) and caches the masks. GPUI Kit pins the same Lucide 1.43.0, so there is no new dependency and no network fetch. |
| Lucide icon font (`lucide.ttf`) or a subset | The full font is about 340 KB; a subset needs a font-subsetting toolchain (`fonttools`) in the build and a regenerated codepoint table. | ISC                                                                                                              | Monochrome glyphs only. The multi-opacity route illustrations and controller glyphs cannot be font glyphs, so a second SVG path would be needed anyway.        |

Icons are single-colour: gpui draws an `svg()` as an alpha mask tinted with the element's `text_color`, which keeps opacity layers (route art) and cut-outs (controller glyphs). Filled variants are separate SVGs.

## Sidebar and command-palette icons (`src/components/icons/SidebarIcons.tsx`)

| Classic component   | Used by                                               | Native icon               |
| ------------------- | ----------------------------------------------------- | ------------------------- |
| `LibraryIcon`       | Sidebar, command palette                              | `Icon::LayoutGrid`        |
| `ProfilesIcon`      | Command palette                                       | `Icon::User`              |
| `LaunchIcon`        | Command palette                                       | `Icon::Play`              |
| `PlayIcon`          | Sidebar "Currently Playing" filter                    | `Icon::Play`              |
| `InstallIcon`       | Sidebar, command palette                              | `Icon::Download`          |
| `BrowseIcon`        | Sidebar (Community), command palette                  | `Icon::Globe`             |
| `CompatibilityIcon` | Sidebar, command palette                              | `Icon::ShieldCheck`       |
| `SettingsIcon`      | Sidebar footer, command palette, hook list panels     | `Icon::Settings`          |
| `InfoCircleIcon`    | `InfoTooltip`, `PinnedProfilesStrip`, command palette | `Icon::Info`              |
| `DiscoverIcon`      | Sidebar, command palette                              | `Icon::Compass`           |
| `HealthIcon`        | Sidebar, command palette                              | `Icon::HeartPulse`        |
| `HeartIcon`         | Sidebar "Favorites" filter                            | `Icon::Heart`             |
| `HostToolsIcon`     | Sidebar, command palette                              | `Icon::Wrench`            |
| `ProtonManagerIcon` | Sidebar, command palette                              | `Icon::HardDriveDownload` |

## Route banner illustrations (`src/components/layout/PageBanner.tsx`) and brand mark

These stay custom. Each is exported verbatim from Classic as a standalone 64×64 SVG under `crates/crosshook-widgets/assets/icons/art/`.

| Classic component                   | Native icon                |
| ----------------------------------- | -------------------------- |
| `LibraryArt`                        | `Icon::ArtLibrary`         |
| `InstallArt`                        | `Icon::ArtInstall`         |
| `CommunityArt`                      | `Icon::ArtCommunity`       |
| `DiscoverArt`                       | `Icon::ArtDiscover`        |
| `CompatibilityArt`                  | `Icon::ArtCompatibility`   |
| `SettingsArt`                       | `Icon::ArtSettings`        |
| `HealthDashboardArt`                | `Icon::ArtHealthDashboard` |
| `HostToolsArt`                      | `Icon::ArtHostTools`       |
| `ProtonManagerArt`                  | `Icon::ArtProtonManager`   |
| Sidebar brand crosshair (`Sidebar`) | `Icon::ArtBrandCrosshair`  |

## Inline SVGs in components

| Where                                     | Classic drawing          | Native icon                            |
| ----------------------------------------- | ------------------------ | -------------------------------------- |
| `LibraryCard`, `LibraryListRow` favourite | Heart, outline or filled | `Icon::Heart`, `Icon::HeartFilled`     |
| `LibraryListRow` favourite badge          | Filled heart             | `Icon::HeartFilled`                    |
| `LibraryCard`, `LibraryListRow` details   | Small info circle        | `Icon::Info`                           |
| `LibraryCard`, `LibraryListRow` edit      | Pencil                   | `Icon::Pencil`                         |
| `LibraryToolbar` grid view                | 2×2 filled squares       | `Icon::LayoutGrid`                     |
| `LibraryToolbar` list view                | Three bars               | `Icon::List`                           |
| `ThemedSelect` closed / open              | Chevron down / up        | `Icon::ChevronDown`, `Icon::ChevronUp` |
| `ThemedSelect` selected option            | Check                    | `Icon::Check`                          |

## Navigation shell controls (native-only, M1-19)

Classic draws these with browser chrome or text; the native shell (`crates/crosshook-ui/src/shell/`) uses Lucide icons.

| Where                                   | Classic                               | Native icon                                   |
| --------------------------------------- | ------------------------------------- | --------------------------------------------- |
| Header back / forward buttons           | None (no in-app history)              | `Icon::ArrowLeft`, `Icon::ArrowRight`         |
| Sidebar collapse / expand toggle        | None (the variant follows the window) | `Icon::PanelLeftClose`, `Icon::PanelLeftOpen` |
| Console drawer and status bar title     | `ConsoleDrawer` text label            | `Icon::Terminal`                              |
| "Open in Classic UI" on unported routes | None                                  | `Icon::ExternalLink`                          |

## Text glyphs used as icons

| Where                                                                                       | Glyph                  | Native icon                                                 |
| ------------------------------------------------------------------------------------------- | ---------------------- | ----------------------------------------------------------- |
| `AppShell` dismiss buttons, `PrefixDependencyEditor`                                        | `×`                    | `Icon::X`                                                   |
| `ReadinessChecklist` status, `HostToolCard` status                                          | `✓`, `✕`, `⚠`          | `Icon::CircleCheck`, `Icon::CircleX`, `Icon::TriangleAlert` |
| `HealthDashboardPage` favourite column and sort header, `IssueBreakdownPanel` favourite tag | `★`                    | `Icon::StarFilled`                                          |
| `ProfileSelectorField` pin toggle                                                           | `★`, `☆`               | `Icon::StarFilled`, `Icon::Star`                            |
| `TableControls` re-check                                                                    | `↻`                    | `Icon::RefreshCw`                                           |
| `TableControls` sort direction                                                              | `↑`, `↓`               | `Icon::ArrowUp`, `Icon::ArrowDown`                          |
| `.crosshook-optional-section__summary` disclosure (CSS)                                     | `▶`, rotated when open | `Icon::ChevronRight`                                        |
| `DiscoveryResultCard` expand / collapse                                                     | `▼`, `▲`               | `Icon::ChevronDown`, `Icon::ChevronUp`                      |
| `HeroProfileCardList` selected profile                                                      | `✓`                    | `Icon::Check`                                               |
| `LaunchPipeline` node status (`STATUS_ICON`)                                                | `✓`, `✗`, `●`, `—`     | `Icon::Check`, `Icon::X`, `Icon::Dot`, `Icon::Minus`        |

Not icons, so not mapped: `…` (truncation), `→` inside prose ("Properties → General"), `×` in dimensions ("460×215"), `—` list prefixes.

## Controller glyphs

The Classic `ControllerPrompts` legend draws the text "A", "B" and "LB / RB". The native legend (YAN-813, `crosshook_widgets::prompts`) picks glyphs by pad type through `PadButton::glyph(PadLayout)`. The controller driving navigation selects the glyphs. Unidentified pads use neutral positional marks drawn in the widget. The generic D-pad reuses the existing cross-shaped icon. When no device drives navigation, the session default uses Steam Deck glyphs on Deck and Xbox glyphs on desktop.

The north-face glyphs (`xbox/y.svg`, `playstation/triangle.svg`, `steam-deck/y.svg`) are CrossHook-drawn in the Kenney style (same 64×64 circle, even-odd cut-out), because the Kenney download was not reachable when they were added; they are MIT like the route art.

| Button role   | Xbox             | PlayStation                 | Steam Deck            | Generic       |
| ------------- | ---------------- | --------------------------- | --------------------- | ------------- |
| Confirm       | `Icon::XboxA`    | `Icon::PlaystationCross`    | `Icon::SteamDeckA`    | South face    |
| Back          | `Icon::XboxB`    | `Icon::PlaystationCircle`   | `Icon::SteamDeckB`    | East face     |
| Context menu  | `Icon::XboxY`    | `Icon::PlaystationTriangle` | `Icon::SteamDeckY`    | North face    |
| Left bumper   | `Icon::XboxLb`   | `Icon::PlaystationL1`       | `Icon::SteamDeckL1`   | Left bumper   |
| Right bumper  | `Icon::XboxRb`   | `Icon::PlaystationR1`       | `Icon::SteamDeckR1`   | Right bumper  |
| Left trigger  | `Icon::XboxLt`   | `Icon::PlaystationL2`       | `Icon::SteamDeckL2`   | Left trigger  |
| Right trigger | `Icon::XboxRt`   | `Icon::PlaystationR2`       | `Icon::SteamDeckR2`   | Right trigger |
| D-pad         | `Icon::XboxDpad` | `Icon::PlaystationDpad`     | `Icon::SteamDeckDpad` | D-pad         |

Bumpers cycle focus zones and triggers cycle routes (M1-23). This is an intentional behavior change from Classic: React's LB/RB activated the previous/next sidebar entry and normally changed route, while native LB/RB only move among available focus zones and never activate the focused entry. Native LT/RT provide the new previous/next route cycle.

## Licences

| Asset set                                                               | Licence                            | Text                                               |
| ----------------------------------------------------------------------- | ---------------------------------- | -------------------------------------------------- |
| Lucide 1.43.0 (`lucide/`, `custom/*-filled`)                            | ISC; MIT for Feather-derived icons | `packaging/licenses/Lucide-ISC.txt`                |
| Kenney Input Prompts 1.5A (`controller/{xbox,playstation,steam-deck}/`) | CC0-1.0                            | `packaging/licenses/Kenney-Input-Prompts-CC0.txt`  |
| North-face glyphs (`controller/*/y.svg`, `triangle.svg`)                | MIT (CrossHook)                    | Repository `LICENSE`                               |
| Route art and brand mark (`art/`)                                       | MIT (CrossHook)                    | Repository `LICENSE`                               |
| SDL_GameControllerDB `cbdb3678…`, embedded by gilrs 0.11.2              | Zlib                               | `packaging/licenses/SDL_GameControllerDB-Zlib.txt` |

The Flatpak installs `packaging/licenses/` to `/app/share/licenses/dev.crosshook.CrossHook/`.
