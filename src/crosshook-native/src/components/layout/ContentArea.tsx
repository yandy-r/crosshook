import * as Tabs from '@radix-ui/react-tabs';
import { useLayoutEffect, useRef } from 'react';
import type { LibraryFilterKey } from '@/types/library';
import type { AppNavigateOptions, LibraryFilterIntent, OpenGameDetailIntent } from '@/types/navigation';
import CommunityPage from '../pages/CommunityPage';
import CompatibilityPage from '../pages/CompatibilityPage';
import DiscoverPage from '../pages/DiscoverPage';
import HealthDashboardPage from '../pages/HealthDashboardPage';
import HostToolsPage from '../pages/HostToolsPage';
import InstallPage from '../pages/InstallPage';
import LibraryPage from '../pages/LibraryPage';
import ProtonManagerPage from '../pages/ProtonManagerPage';
import SettingsPage from '../pages/SettingsPage';
import type { AppRoute } from './Sidebar';
import { MAIN_CONTENT_ID } from './SkipToContentLink';

interface ContentAreaProps {
  route: AppRoute;
  onNavigate?: (route: AppRoute, options?: AppNavigateOptions) => void;
  libraryFilterIntent?: LibraryFilterIntent | null;
  onLibraryFilterChange?: (key: LibraryFilterKey) => void;
  onOpenCommandPalette?: (restoreFocusTo?: HTMLElement | null) => void;
  openGameDetailIntent?: OpenGameDetailIntent | null;
  /** The intent with this token was opened; the shell drops it. */
  onOpenGameDetailHandled?: (token: number) => void;
  /**
   * Profiles with a running game session. The shell owns the single
   * `useRunningGameProfileNames` subscription and passes the snapshot down, so pages
   * must not subscribe again.
   */
  runningProfiles?: ReadonlySet<string>;
}

export function ContentArea({
  route,
  onNavigate,
  libraryFilterIntent,
  onLibraryFilterChange,
  onOpenCommandPalette,
  openGameDetailIntent,
  onOpenGameDetailHandled,
  runningProfiles,
}: ContentAreaProps) {
  const scrollRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = 0;
      scrollRef.current.scrollLeft = 0;
    }
  }, []);

  const contentProps = {
    value: route,
    forceMount: true as const,
    'data-crosshook-focus-zone': 'content' as const,
  };

  function renderPage() {
    switch (route) {
      case 'install':
        return <InstallPage onNavigate={onNavigate} />;
      case 'community':
        return <CommunityPage />;
      case 'discover':
        return <DiscoverPage />;
      case 'compatibility':
        return <CompatibilityPage />;
      case 'settings':
        return <SettingsPage />;
      case 'health':
        return <HealthDashboardPage onNavigate={onNavigate} />;
      case 'host-tools':
        return <HostToolsPage />;
      case 'proton-manager':
        return <ProtonManagerPage />;
      case 'library':
        return (
          <LibraryPage
            libraryFilterIntent={libraryFilterIntent}
            onLibraryFilterChange={onLibraryFilterChange}
            onOpenCommandPalette={onOpenCommandPalette}
            openGameDetailIntent={openGameDetailIntent}
            onOpenGameDetailHandled={onOpenGameDetailHandled}
            runningProfiles={runningProfiles}
          />
        );
      default: {
        const _exhaustive: never = route;
        return _exhaustive;
      }
    }
  }

  return (
    <div className="crosshook-content-area" id={MAIN_CONTENT_ID} tabIndex={-1}>
      <div className="crosshook-content-viewport">
        <div ref={scrollRef} className="crosshook-page-scroll-body" data-crosshook-page-scroll="true">
          <Tabs.Content key={route} {...contentProps}>
            {renderPage()}
          </Tabs.Content>
        </div>
      </div>
    </div>
  );
}

export default ContentArea;
