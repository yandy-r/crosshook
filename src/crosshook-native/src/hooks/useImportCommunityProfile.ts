import { useCallback } from 'react';
import { callCommand } from '@/lib/ipc';
import type { SerializedGameProfile } from '@/types/profile';
import type { CommunityImportResult } from './useCommunityProfiles';

export interface CatalogImportPreview {
  profile: SerializedGameProfile;
  revision: string;
}

interface ImportCommunityProfileApi {
  prepareCatalogImport: (path: string) => Promise<CatalogImportPreview>;
  /**
   * Imports the community manifest at `path` as a new profile. The backend never overwrites an
   * existing profile: `profile_name` is the name actually written (possibly `<name>-N`).
   */
  importCommunityProfile: (path: string, expectedRevision: string) => Promise<CommunityImportResult>;
}

export function useImportCommunityProfile(): ImportCommunityProfileApi {
  const prepareCatalogImport = useCallback(
    (path: string) => callCommand<CatalogImportPreview>('community_prepare_catalog_import', { path }),
    []
  );
  const importCommunityProfile = useCallback(
    (path: string, expectedRevision: string) =>
      callCommand<CommunityImportResult>('community_import_catalog_revision', { path, expectedRevision }),
    []
  );

  return { prepareCatalogImport, importCommunityProfile };
}
