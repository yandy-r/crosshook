import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useInspectorSelection } from '@/context/InspectorSelectionContext';
import { usePreferencesContext } from '@/context/PreferencesContext';
import { useCollections } from '@/hooks/useCollections';
import { useProfileContext } from '../../context/ProfileContext';
import { useProfileHealthContext } from '../../context/ProfileHealthContext';
import { useBenchReady } from '../../hooks/useBenchReady';
import { useCollectionMembers } from '../../hooks/useCollectionMembers';
import { useLibraryProfiles } from '../../hooks/useLibraryProfiles';
import { useLibrarySummaries } from '../../hooks/useLibrarySummaries';
import { useOfflineReadiness } from '../../hooks/useOfflineReadiness';
import {
  type LibraryCardData,
  type LibraryFilterKey,
  type LibrarySortKey,
  libraryCardDataEqual,
} from '../../types/library';
import type { LibraryFilterIntent, OpenGameDetailIntent } from '../../types/navigation';
import { CollectionAssignMenu } from '../collections/CollectionAssignMenu';
import { CollectionEditModal } from '../collections/CollectionEditModal';
import { RouteBanner } from '../layout/RouteBanner';
import { GameDetail } from '../library/GameDetail';
import type { HeroDetailTabId } from '../library/hero-detail-model';
import { LibraryGrid } from '../library/LibraryGrid';
import { LibraryList } from '../library/LibraryList';
import { LibrarySteamImportDialog } from '../library/LibrarySteamImportDialog';
import { LibraryToolbar } from '../library/LibraryToolbar';
import { useSteamImportFlow } from '../library/useSteamImportFlow';
import { OnboardingWizard } from '../OnboardingWizard';

interface LibraryPageProps {
  libraryFilterIntent?: LibraryFilterIntent | null;
  openGameDetailIntent?: OpenGameDetailIntent | null;
  /** The intent with this token was opened; the shell drops it. */
  onOpenGameDetailHandled?: (token: number) => void;
  onLibraryFilterChange?: (key: LibraryFilterKey) => void;
  onOpenCommandPalette?: (restoreFocusTo?: HTMLElement | null) => void;
  /**
   * Profiles with a running game session, owned by the shell's single
   * `useRunningProfiles` subscription. Defaults to "none running" so the page
   * can be rendered on its own; it never subscribes by itself.
   */
  runningProfiles?: ReadonlySet<string>;
}

const EMPTY_RUNNING_PROFILES: ReadonlySet<string> = new Set();

export function LibraryPage({
  libraryFilterIntent,
  openGameDetailIntent,
  onOpenGameDetailHandled,
  onLibraryFilterChange,
  onOpenCommandPalette,
  runningProfiles = EMPTY_RUNNING_PROFILES,
}: LibraryPageProps) {
  const {
    profiles,
    favoriteProfiles,
    selectProfile,
    toggleFavorite,
    refreshProfiles,
    activeCollectionId,
    loading: profilesLoading,
  } = useProfileContext();
  const {
    memberNames: activeCollectionMemberNames,
    membersForCollectionId: activeCollectionMembersFetchedFor,
    loading: activeCollectionMembersLoading,
  } = useCollectionMembers(activeCollectionId);

  const {
    summaries,
    setSummaries,
    loading: summariesLoading,
    error: summariesError,
  } = useLibrarySummaries(profiles, favoriteProfiles, activeCollectionId);
  useBenchReady(!summariesLoading && !summariesError);
  const libraryHasNoProfiles = !profilesLoading && profiles.length === 0;
  const { healthByName, loading: healthLoading } = useProfileHealthContext();
  const { setInspectorSelection, setLibraryInspectorHandlers, setLibraryShellMode } = useInspectorSelection();
  const offlineReadiness = useOfflineReadiness();
  const [pageMode, setPageMode] = useState<'library' | 'detail'>('library');
  const [detailName, setDetailName] = useState<string | null>(null);
  const [detailSummarySnapshot, setDetailSummarySnapshot] = useState<LibraryCardData | null>(null);
  const [requestedDetailTab, setRequestedDetailTab] = useState<HeroDetailTabId | undefined>();
  const [searchQuery, setSearchQuery] = useState('');
  const { libraryViewMode: viewMode, setLibraryViewMode } = usePreferencesContext();
  const [sortBy, setSortBy] = useState<LibrarySortKey>('recent');
  const [filterKey, setFilterKey] = useState<LibraryFilterKey>('all');
  const [inspectorPickName, setInspectorPickName] = useState<string | null>(null);
  const [launchingName, setLaunchingName] = useState<string | undefined>();
  // `restoreFocusTo` is co-located with the open/close state so that all
  // fields update atomically in a single setState call. The element's
  // lifecycle matches the menu's (card stays mounted while the menu is open),
  // so no memory-leak concern applies. CollectionAssignMenu guards against
  // stale references with an `isConnected` check before calling `.focus()`.
  const [assignMenuState, setAssignMenuState] = useState<{
    open: boolean;
    profileName: string | null;
    anchorPosition: { x: number; y: number } | null;
    restoreFocusTo: HTMLElement | null;
  }>({ open: false, profileName: null, anchorPosition: null, restoreFocusTo: null });
  const [createCollectionFromMenuOpen, setCreateCollectionFromMenuOpen] = useState(false);
  const [createCollectionSessionError, setCreateCollectionSessionError] = useState<string | null>(null);
  const [showAddGameWizard, setShowAddGameWizard] = useState(false);
  const priorInspectorPickRef = useRef<string | null>(null);
  const { createCollection } = useCollections();
  const steamImport = useSteamImportFlow();
  const activeCollectionIdRef = useRef(activeCollectionId);
  const activeCollectionMemberNamesRef = useRef(activeCollectionMemberNames);
  const activeCollectionMembersFetchedForRef = useRef(activeCollectionMembersFetchedFor);
  const activeCollectionMembersLoadingRef = useRef(activeCollectionMembersLoading);

  activeCollectionIdRef.current = activeCollectionId;
  activeCollectionMemberNamesRef.current = activeCollectionMemberNames;
  activeCollectionMembersFetchedForRef.current = activeCollectionMembersFetchedFor;
  activeCollectionMembersLoadingRef.current = activeCollectionMembersLoading;

  // Refresh profile list from context on mount
  useEffect(() => {
    void refreshProfiles();
  }, [refreshProfiles]);

  useEffect(() => {
    if (!libraryFilterIntent) {
      return;
    }
    setPageMode('library');
    setLibraryShellMode('library');
    setFilterKey(libraryFilterIntent.filterKey);
  }, [libraryFilterIntent, setLibraryShellMode]);

  useEffect(() => {
    onLibraryFilterChange?.(filterKey);
  }, [filterKey, onLibraryFilterChange]);

  const searched = useLibraryProfiles(summaries, searchQuery);

  const displayedProfiles = useMemo(() => {
    let list = [...searched];
    switch (filterKey) {
      case 'favorites':
        list = list.filter((p) => p.isFavorite);
        break;
      case 'installed':
        list = list.filter((p) => Boolean(p.steamAppId && p.steamAppId !== '0'));
        break;
      case 'currentlyRunning':
        list = list.filter((p) => runningProfiles.has(p.name));
        break;
      default:
        break;
    }
    if (sortBy === 'name') {
      list.sort((a, b) => (a.gameName || a.name).localeCompare(b.gameName || b.name));
    }
    return list;
  }, [searched, filterKey, sortBy, runningProfiles]);

  const handleCardSelect = useCallback((name: string) => {
    setInspectorPickName(name);
  }, []);

  // Favorite handler: optimistic update
  const handleOpenGameDetail = useCallback(
    async (name: string, heroDetailTab?: HeroDetailTabId) => {
      const card = summaries.find((s) => s.name === name);
      if (!card) {
        return;
      }
      setDetailSummarySnapshot(card);
      setDetailName(name);
      setRequestedDetailTab(heroDetailTab);
      setInspectorPickName(name);
      setPageMode('detail');
      setLibraryShellMode('detail');
      await selectProfile(name);
    },
    [selectProfile, summaries, setLibraryShellMode]
  );

  // Launch handler: select profile then open the Hero Detail launch tab.
  //
  // When an `activeCollectionId` is set globally (e.g. from the sidebar or a
  // recently-opened CollectionViewModal) AND the launched profile is actually
  // a member of that collection, thread the collection context so Rust's
  // `profile_load` applies the collection's launch defaults via
  // `effective_profile_with`.
  //
  // If members haven't finished loading yet, or the profile isn't a member,
  // fall back to the raw load — matching the fail-open philosophy of the Rust
  // side. This prevents a stale collection context from silently leaking its
  // defaults into unrelated profile launches from the library grid.
  const handleLaunch = useCallback(
    async (name: string) => {
      setLaunchingName(name);
      try {
        const currentCollectionId = activeCollectionIdRef.current;
        const membersReady =
          currentCollectionId !== null &&
          !activeCollectionMembersLoadingRef.current &&
          activeCollectionMembersFetchedForRef.current === currentCollectionId;
        const profileIsInActiveCollection = membersReady && activeCollectionMemberNamesRef.current.includes(name);
        const collectionIdForLoad = profileIsInActiveCollection ? (currentCollectionId ?? undefined) : undefined;
        await selectProfile(name, { collectionId: collectionIdForLoad });
        await handleOpenGameDetail(name, 'launch-options');
      } finally {
        setLaunchingName(undefined);
      }
    },
    [handleOpenGameDetail, selectProfile]
  );

  // Edit handler: select profile then open the Hero Detail profiles tab.
  const handleEdit = useCallback(
    async (name: string) => {
      await selectProfile(name);
      await handleOpenGameDetail(name, 'profiles');
    },
    [handleOpenGameDetail, selectProfile]
  );

  const handledOpenGameDetailTokenRef = useRef<number | null>(null);

  useEffect(() => {
    if (!openGameDetailIntent) {
      return;
    }
    if (handledOpenGameDetailTokenRef.current === openGameDetailIntent.token) {
      return; // already consumed this intent token; don't replay on summaries changes
    }
    if (!summaries.some((s) => s.name === openGameDetailIntent.profileName)) {
      return; // R6: unknown profile — drop the intent silently
    }
    handledOpenGameDetailTokenRef.current = openGameDetailIntent.token;
    void handleOpenGameDetail(openGameDetailIntent.profileName, openGameDetailIntent.heroDetailTab);
    onOpenGameDetailHandled?.(openGameDetailIntent.token);
  }, [openGameDetailIntent, onOpenGameDetailHandled, handleOpenGameDetail, summaries]);

  const handleBackFromDetail = useCallback(() => {
    setPageMode('library');
    setLibraryShellMode('library');
    setDetailName(null);
    setDetailSummarySnapshot(null);
    setRequestedDetailTab(undefined);
  }, [setLibraryShellMode]);

  const handleCardContextMenu = useCallback(
    (position: { x: number; y: number }, profileName: string, restoreFocusTo: HTMLElement) => {
      setAssignMenuState({
        open: true,
        profileName,
        anchorPosition: position,
        restoreFocusTo,
      });
    },
    []
  );

  const closeAssignMenu = useCallback(() => {
    setAssignMenuState({
      open: false,
      profileName: null,
      anchorPosition: null,
      restoreFocusTo: null,
    });
  }, []);

  const handleCreateFromAssignMenu = useCallback(() => {
    setCreateCollectionSessionError(null);
    setCreateCollectionFromMenuOpen(true);
  }, []);

  const handleSubmitCreateFromMenu = useCallback(
    async (name: string, description: string | null): Promise<boolean> => {
      setCreateCollectionSessionError(null);
      const result = await createCollection(name, description);
      if (!result.ok) {
        setCreateCollectionSessionError(result.error);
        return false;
      }
      if (result.descriptionFailed) {
        setCreateCollectionSessionError(
          `Collection created, but description could not be saved: ${result.descriptionFailed}`
        );
        return false;
      }
      return true;
    },
    [createCollection]
  );

  const handleToggleFavorite = useCallback(
    (name: string, current: boolean) => {
      // Optimistic: immediately update local state
      setSummaries((prev) => prev.map((s) => (s.name === name ? { ...s, isFavorite: !current } : s)));
      // Fire backend call (context handles persistence)
      void toggleFavorite(name, !current).catch(() => {
        // Revert on error
        setSummaries((prev) => prev.map((s) => (s.name === name ? { ...s, isFavorite: current } : s)));
      });
    },
    [setSummaries, toggleFavorite]
  );

  useEffect(() => {
    if (inspectorPickName == null) {
      setInspectorSelection(undefined);
      return;
    }
    const next = summaries.find((s) => s.name === inspectorPickName);
    setInspectorSelection((prev) => {
      if (prev === next) {
        return prev;
      }
      if (prev && next && libraryCardDataEqual(prev, next)) {
        return prev;
      }
      return next;
    });
  }, [inspectorPickName, summaries, setInspectorSelection]);

  useEffect(() => {
    return () => {
      setInspectorSelection(undefined);
    };
  }, [setInspectorSelection]);

  useEffect(() => {
    setLibraryInspectorHandlers({
      onLaunch: handleLaunch,
      onEditProfile: handleEdit,
      onToggleFavorite: handleToggleFavorite,
    });
    return () => setLibraryInspectorHandlers(undefined);
  }, [handleLaunch, handleEdit, handleToggleFavorite, setLibraryInspectorHandlers]);

  const handleOpenCommandPalette = useCallback(
    (restoreFocusTo?: HTMLElement | null) => {
      onOpenCommandPalette?.(restoreFocusTo);
    },
    [onOpenCommandPalette]
  );

  const handleOpenAddGame = useCallback(
    (_restoreFocusTo?: HTMLElement | null) => {
      priorInspectorPickRef.current = inspectorPickName;
      setShowAddGameWizard(true);
    },
    [inspectorPickName]
  );

  const handleAddGameComplete = useCallback(
    (createdName?: string) => {
      setShowAddGameWizard(false);
      priorInspectorPickRef.current = null;
      if (createdName) {
        setInspectorPickName(createdName);
        void selectProfile(createdName);
      }
    },
    [selectProfile]
  );

  const handleAddGameDismiss = useCallback(() => {
    setShowAddGameWizard(false);
    const prior = priorInspectorPickRef.current;
    priorInspectorPickRef.current = null;
    if (prior && profiles.includes(prior)) {
      setInspectorPickName(prior);
      void selectProfile(prior);
    }
  }, [profiles, selectProfile]);

  const detailSummary =
    detailName == null ? null : (summaries.find((s) => s.name === detailName) ?? detailSummarySnapshot);

  return (
    <div className="crosshook-page-scroll-shell crosshook-page-scroll-shell--fill crosshook-page-scroll-shell--library">
      <div className="crosshook-route-stack crosshook-library-page">
        <div className="crosshook-route-stack__body--fill crosshook-library-page__body">
          <RouteBanner route="library" />
          <div className="crosshook-route-card-host">
            <div className="crosshook-route-card-scroll">
              <div
                className={
                  pageMode === 'detail'
                    ? 'crosshook-card crosshook-library-page__content crosshook-library-page__content--detail'
                    : 'crosshook-card crosshook-library-page__content'
                }
              >
                {pageMode === 'library' ? (
                  <>
                    <div className="crosshook-library-page__toolbar-bar">
                      <LibraryToolbar
                        searchQuery={searchQuery}
                        onSearchChange={setSearchQuery}
                        viewMode={viewMode}
                        onViewModeChange={setLibraryViewMode}
                        sortBy={sortBy}
                        onSortChange={setSortBy}
                        filter={filterKey}
                        onFilterChange={setFilterKey}
                        onOpenCommandPalette={handleOpenCommandPalette}
                        onAddGame={handleOpenAddGame}
                        addGameDisabled={showAddGameWizard}
                        onImportSteam={steamImport.openImport}
                        importSteamButtonRef={steamImport.importButtonRef}
                      />
                    </div>
                    {viewMode === 'grid' ? (
                      <LibraryGrid
                        profiles={displayedProfiles}
                        selectedName={inspectorPickName ?? undefined}
                        onSelect={handleCardSelect}
                        onOpenDetails={handleOpenGameDetail}
                        onLaunch={handleLaunch}
                        onEdit={handleEdit}
                        onToggleFavorite={handleToggleFavorite}
                        launchingName={launchingName}
                        onAddGame={handleOpenAddGame}
                        onImportSteam={steamImport.openImport}
                        hasNoProfiles={libraryHasNoProfiles}
                        onContextMenu={handleCardContextMenu}
                      />
                    ) : (
                      <LibraryList
                        profiles={displayedProfiles}
                        selectedName={inspectorPickName ?? undefined}
                        onSelect={handleCardSelect}
                        onOpenDetails={handleOpenGameDetail}
                        onLaunch={handleLaunch}
                        onEdit={handleEdit}
                        onToggleFavorite={handleToggleFavorite}
                        launchingName={launchingName}
                        onAddGame={handleOpenAddGame}
                        onImportSteam={steamImport.openImport}
                        hasNoProfiles={libraryHasNoProfiles}
                        onContextMenu={handleCardContextMenu}
                      />
                    )}
                  </>
                ) : detailSummary ? (
                  <GameDetail
                    key={detailSummary.name}
                    summary={detailSummary}
                    onBack={handleBackFromDetail}
                    healthByName={healthByName}
                    healthLoading={healthLoading}
                    offlineReportFor={offlineReadiness.reportForProfile}
                    offlineError={offlineReadiness.error}
                    onLaunch={handleLaunch}
                    onEdit={handleEdit}
                    onToggleFavorite={handleToggleFavorite}
                    launchingName={launchingName}
                    requestedTab={requestedDetailTab}
                  />
                ) : null}
              </div>
            </div>
          </div>
        </div>
      </div>
      <CollectionAssignMenu
        open={assignMenuState.open}
        profileName={assignMenuState.profileName}
        anchorPosition={assignMenuState.anchorPosition}
        restoreFocusTo={assignMenuState.restoreFocusTo}
        onClose={closeAssignMenu}
        onCreateNew={handleCreateFromAssignMenu}
      />
      <CollectionEditModal
        open={createCollectionFromMenuOpen}
        mode="create"
        onClose={() => {
          setCreateCollectionSessionError(null);
          setCreateCollectionFromMenuOpen(false);
        }}
        onSubmitCreate={handleSubmitCreateFromMenu}
        onSubmitEdit={async () => false}
        externalError={createCollectionSessionError}
      />
      <LibrarySteamImportDialog flow={steamImport} />
      {showAddGameWizard ? (
        <OnboardingWizard open mode="create" onComplete={handleAddGameComplete} onDismiss={handleAddGameDismiss} />
      ) : null}
    </div>
  );
}

export default LibraryPage;
