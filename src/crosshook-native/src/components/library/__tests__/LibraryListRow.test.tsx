import { act, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { makeLibraryCardData } from '@/test/fixtures';
import { mockCallCommand, renderWithMocks } from '@/test/render';
import { triggerIntersection } from '@/test/setup';
import { LibraryListRow } from '../LibraryListRow';

vi.mock('@/lib/ipc', () => ({
  callCommand: mockCallCommand,
}));

describe('LibraryListRow', () => {
  const defaultProps = {
    onOpenDetails: vi.fn(),
    onLaunch: vi.fn(),
    onEdit: vi.fn(),
    onToggleFavorite: vi.fn(),
  };

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('requests the landscape cover art type once the row enters the viewport', async () => {
    const requests: unknown[] = [];

    renderWithMocks(<LibraryListRow {...defaultProps} profile={makeLibraryCardData()} />, {
      handlerOverrides: {
        fetch_game_cover_art: async (args) => {
          requests.push(args);
          return '/mock/media/synthetic-quest-header.jpg';
        },
      },
    });

    expect(requests).toEqual([]);

    await act(async () => triggerIntersection(screen.getByRole('listitem'), true));

    await waitFor(() => {
      expect(screen.getByRole('img', { name: 'Synthetic Quest' })).toHaveAttribute(
        'src',
        '/mock/media/synthetic-quest-header.jpg'
      );
    });
    expect(requests).toEqual([{ appId: '9999001', imageType: 'cover' }]);
  });

  it('shows custom cover art without fetching Steam art', async () => {
    const requestedAppIds: string[] = [];

    renderWithMocks(
      <ul>
        <LibraryListRow
          {...defaultProps}
          profile={makeLibraryCardData({
            name: 'Custom',
            gameName: 'Custom',
            customCoverArtPath: '/custom/art/cover.png',
          })}
        />
        <LibraryListRow
          {...defaultProps}
          profile={makeLibraryCardData({ name: 'Steam', gameName: 'Steam', steamAppId: '9999002' })}
        />
      </ul>,
      {
        handlerOverrides: {
          fetch_game_cover_art: async (args) => {
            requestedAppIds.push((args as { appId: string }).appId);
            return '/mock/media/steam.jpg';
          },
        },
      }
    );

    await act(async () => {
      for (const row of screen.getAllByRole('listitem')) {
        triggerIntersection(row, true);
      }
    });

    // The Steam row's fetch proves both rows became visible.
    await waitFor(() => {
      expect(screen.getByRole('img', { name: 'Steam' })).toHaveAttribute('src', '/mock/media/steam.jpg');
    });
    expect(screen.getByRole('img', { name: 'Custom' })).toHaveAttribute('src', '/custom/art/cover.png');
    expect(requestedAppIds).toEqual(['9999002']);
  });
});
