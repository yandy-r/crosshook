import { useCommunityProfiles } from '../../hooks/useCommunityProfiles';
import CompatibilityViewer, { type CompatibilityDatabaseEntry } from '../CompatibilityViewer';
import { DashboardPanelSection } from '../layout/DashboardPanelSection';
import { RouteBanner } from '../layout/RouteBanner';

const DEFAULT_PROFILES_DIRECTORY = '~/.config/crosshook/profiles';

function toCompatibilityEntries(
  entries: ReturnType<typeof useCommunityProfiles>['index']['entries']
): CompatibilityDatabaseEntry[] {
  return entries.map((entry) => ({
    id: `${entry.tap_url}::${entry.relative_path}`,
    tap_url: entry.tap_url,
    tap_branch: entry.tap_branch,
    manifest_path: entry.manifest_path,
    relative_path: entry.relative_path,
    metadata: entry.manifest.metadata,
  }));
}

export function CompatibilityPage() {
  const communityState = useCommunityProfiles({
    profilesDirectoryPath: DEFAULT_PROFILES_DIRECTORY,
  });
  const compatibilityEntries = toCompatibilityEntries(communityState.index.entries);

  const trainerStatus =
    communityState.loading || communityState.syncing
      ? 'Syncing trainer reports'
      : communityState.error
        ? 'Trainer data has inline errors'
        : compatibilityEntries.length > 0
          ? `${compatibilityEntries.length} trainer report${compatibilityEntries.length === 1 ? '' : 's'} indexed`
          : 'No trainer reports indexed yet';

  return (
    <div className="crosshook-page-scroll-shell crosshook-page-scroll-shell--fill crosshook-page-scroll-shell--compatibility">
      <div className="crosshook-route-stack crosshook-compatibility-page">
        <div className="crosshook-route-stack__body--fill crosshook-compatibility-page__body">
          <RouteBanner route="compatibility" />
          <div className="crosshook-route-card-host">
            <div className="crosshook-route-card-scroll">
              <div className="crosshook-dashboard-route-body">
                <DashboardPanelSection
                  eyebrow="Compatibility hub"
                  title="Check community trainer reports before you launch"
                  description="Browse the compatibility reports of your subscribed taps. Install and manage Proton versions in the Proton Manager."
                >
                  <div className="crosshook-dashboard-pill-row">
                    <span className="crosshook-dashboard-pill">{trainerStatus}</span>
                    <span className="crosshook-dashboard-pill">Profiles: {DEFAULT_PROFILES_DIRECTORY}</span>
                  </div>
                </DashboardPanelSection>

                <CompatibilityViewer
                  entries={compatibilityEntries}
                  title="Trainer compatibility database"
                  description="Filter community trainer reports by game, trainer, and platform while keeping loading, error, and empty states inline."
                  loading={communityState.loading || communityState.syncing}
                  error={communityState.error}
                  emptyMessage="No indexed community compatibility entries are available yet."
                />
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

export default CompatibilityPage;
