import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { LibraryList } from '../LibraryList';

vi.mock('../LibraryListRow', () => ({
  LibraryListRow: ({ profile }: { profile: { name: string } }) => (
    <li data-testid={`row-${profile.name}`}>{profile.name}</li>
  ),
}));

describe('LibraryList', () => {
  it('renders empty state and invokes onAddGame from the CTA', async () => {
    const onAddGame = vi.fn();

    render(
      <LibraryList
        profiles={[]}
        hasNoProfiles
        onAddGame={onAddGame}
        onOpenDetails={vi.fn()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onToggleFavorite={vi.fn()}
      />
    );

    expect(screen.getByText('Add your first game')).toBeInTheDocument();
    await screen.getByRole('button', { name: 'Add game' }).click();
    expect(onAddGame).toHaveBeenCalledTimes(1);
  });

  it('renders rows when profiles exist', () => {
    render(
      <LibraryList
        profiles={[
          {
            name: 'Synthetic Quest',
            gameName: 'Synthetic Quest',
            steamAppId: '1',
            networkIsolation: false,
            isFavorite: false,
          },
        ]}
        onOpenDetails={vi.fn()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onToggleFavorite={vi.fn()}
      />
    );

    expect(screen.getByTestId('row-Synthetic Quest')).toBeInTheDocument();
  });

  it('offers Import from Steam in the empty state and invokes onImportSteam', async () => {
    const user = userEvent.setup();
    const onImportSteam = vi.fn();

    render(
      <LibraryList
        profiles={[]}
        hasNoProfiles
        onAddGame={vi.fn()}
        onImportSteam={onImportSteam}
        onOpenDetails={vi.fn()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onToggleFavorite={vi.fn()}
      />
    );

    expect(screen.getByRole('button', { name: 'Add game' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Import from Steam' }));
    expect(onImportSteam).toHaveBeenCalledTimes(1);
  });

  it('hides Import from Steam when filters (not an empty library) produce no results', () => {
    render(
      <LibraryList
        profiles={[]}
        onImportSteam={vi.fn()}
        onOpenDetails={vi.fn()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onToggleFavorite={vi.fn()}
      />
    );

    expect(screen.queryByRole('button', { name: 'Import from Steam' })).not.toBeInTheDocument();
  });
});
