import { screen, waitFor } from '@testing-library/react';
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

    triggerIntersection(screen.getByRole('listitem'), true);

    await waitFor(() => {
      expect(screen.getByRole('img', { name: 'Synthetic Quest' })).toHaveAttribute(
        'src',
        '/mock/media/synthetic-quest-header.jpg'
      );
    });
    expect(requests).toEqual([{ appId: '9999001', imageType: 'cover' }]);
  });

  it('shows custom cover art without fetching Steam art', async () => {
    const fetchArt = vi.fn(async () => '/mock/media/steam.jpg');

    renderWithMocks(
      <LibraryListRow
        {...defaultProps}
        profile={makeLibraryCardData({ customCoverArtPath: '/custom/art/cover.png' })}
      />,
      { handlerOverrides: { fetch_game_cover_art: fetchArt } }
    );

    triggerIntersection(screen.getByRole('listitem'), true);

    await waitFor(() => {
      expect(screen.getByRole('img', { name: 'Synthetic Quest' })).toHaveAttribute('src', '/custom/art/cover.png');
    });
    expect(fetchArt).not.toHaveBeenCalled();
  });
});
