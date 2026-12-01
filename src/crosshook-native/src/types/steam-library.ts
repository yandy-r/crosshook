// Steam library scan and bulk import types. Field names are snake_case to mirror
// the Rust serde shapes returned by `steam_library_scan` / `steam_library_import`.

/** Why an installed Steam app was left out of the scan's importable games. */
export type SteamLibrarySkipReason = 'tool' | 'native_linux' | 'not_fully_installed' | 'invalid_manifest' | 'duplicate';

/** An installed Windows game found in a Steam library. */
export interface SteamLibraryGame {
  app_id: string;
  name: string;
  install_dir: string;
  library_path: string;
  compatdata_path: string;
  proton_path: string | null;
  executable_path: string | null;
  /** Name of the existing CrossHook profile for this app id, if any. */
  existing_profile: string | null;
}

/** An installed Steam app the scan excluded, with the reason. */
export interface SteamLibrarySkippedApp {
  app_id: string;
  name: string;
  reason: SteamLibrarySkipReason;
}

/** Result of `steam_library_scan`. */
export interface SteamLibraryScanResult {
  games: SteamLibraryGame[];
  skipped: SteamLibrarySkippedApp[];
  diagnostics: string[];
}

/** Why a requested app id was not imported. */
export type SteamLibraryImportSkipReason = 'not_found' | 'already_imported';

/** A profile created by `steam_library_import`. */
export interface SteamLibraryImportedProfile {
  app_id: string;
  profile_name: string;
}

/** A requested app id that was skipped without error. */
export interface SteamLibraryImportSkipped {
  app_id: string;
  reason: SteamLibraryImportSkipReason;
}

/** A requested app id whose profile could not be written. */
export interface SteamLibraryImportFailure {
  app_id: string;
  error: string;
}

/** Result of `steam_library_import`. */
export interface SteamLibraryImportResult {
  imported: SteamLibraryImportedProfile[];
  skipped: SteamLibraryImportSkipped[];
  failed: SteamLibraryImportFailure[];
}
