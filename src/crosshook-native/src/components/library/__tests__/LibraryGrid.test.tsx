import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { makeLibraryCardData } from '@/test/fixtures';
import { LibraryGrid } from '../LibraryGrid';

vi.mock('../LibraryCard', () => ({
  LibraryCard: ({
    profile,
    isSelected,
    isLaunching,
    onSelect,
  }: {
    profile: { name: string };
    isSelected?: boolean;
    isLaunching?: boolean;
    onSelect?: (name: string) => void;
  }) => (
    <li
      data-testid={`card-${profile.name}`}
      data-selected={String(Boolean(isSelected))}
      data-launching={String(Boolean(isLaunching))}
    >
      <button type="button" onClick={() => onSelect?.(profile.name)}>
        select-{profile.name}
      </button>
    </li>
  ),
}));

describe('LibraryGrid', () => {
  it('renders an empty state and invokes onAddGame from the CTA', async () => {
    const onAddGame = vi.fn();

    render(
      <LibraryGrid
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

  it('renders one card per profile', () => {
    render(
      <LibraryGrid
        profiles={[makeLibraryCardData(), makeLibraryCardData({ name: 'Dev Test Game', steamAppId: '9999002' })]}
        onOpenDetails={vi.fn()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onToggleFavorite={vi.fn()}
      />
    );

    expect(screen.getByTestId('card-Synthetic Quest')).toBeInTheDocument();
    expect(screen.getByTestId('card-Dev Test Game')).toBeInTheDocument();
  });

  it('calls onSelect when a mocked card button is clicked', async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    render(
      <LibraryGrid
        profiles={[makeLibraryCardData(), makeLibraryCardData({ name: 'Dev Test Game', steamAppId: '9999002' })]}
        onSelect={onSelect}
        onOpenDetails={vi.fn()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onToggleFavorite={vi.fn()}
      />
    );

    await user.click(screen.getByRole('button', { name: 'select-Synthetic Quest' }));
    expect(onSelect).toHaveBeenCalledWith('Synthetic Quest');
  });

  it('passes selected and launching state to child cards', () => {
    render(
      <LibraryGrid
        profiles={[makeLibraryCardData(), makeLibraryCardData({ name: 'Dev Test Game', steamAppId: '9999002' })]}
        selectedName="Synthetic Quest"
        launchingName="Dev Test Game"
        onOpenDetails={vi.fn()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onToggleFavorite={vi.fn()}
      />
    );

    expect(screen.getByTestId('card-Synthetic Quest')).toHaveAttribute('data-selected', 'true');
    expect(screen.getByTestId('card-Dev Test Game')).toHaveAttribute('data-launching', 'true');
  });

  it('offers Import from Steam in the empty state and invokes onImportSteam', async () => {
    const user = userEvent.setup();
    const onImportSteam = vi.fn();

    render(
      <LibraryGrid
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
      <LibraryGrid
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
