import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { createRef } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { LibraryToolbar } from '../LibraryToolbar';

describe('LibraryToolbar', () => {
  const base = {
    searchQuery: '',
    onSearchChange: vi.fn(),
    viewMode: 'grid' as const,
    onViewModeChange: vi.fn(),
    sortBy: 'recent' as const,
    onSortChange: vi.fn(),
    filter: 'all' as const,
    onFilterChange: vi.fn(),
  };

  it('emits sort and filter changes from chip presses', async () => {
    const user = userEvent.setup();
    const onSortChange = vi.fn();
    const onFilterChange = vi.fn();

    render(<LibraryToolbar {...base} onSortChange={onSortChange} onFilterChange={onFilterChange} />);

    await user.click(screen.getByRole('button', { name: 'Name' }));
    expect(onSortChange).toHaveBeenCalledWith('name');

    await user.click(screen.getByRole('button', { name: 'Favorites' }));
    expect(onFilterChange).toHaveBeenCalledWith('favorites');

    await user.click(screen.getByRole('button', { name: 'Running' }));
    expect(onFilterChange).toHaveBeenCalledWith('currentlyRunning');
  });

  it('reflects aria-pressed for active sort and filter chips', () => {
    render(<LibraryToolbar {...base} sortBy="name" filter="favorites" />);

    expect(screen.getByRole('button', { name: 'Name' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'Recent' })).toHaveAttribute('aria-pressed', 'false');
    expect(screen.getByRole('button', { name: 'Favorites' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('reflects aria-pressed for the running filter chip', () => {
    render(<LibraryToolbar {...base} filter="currentlyRunning" />);

    expect(screen.getByRole('button', { name: 'Running' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('invokes onOpenCommandPalette from the palette trigger', async () => {
    const user = userEvent.setup();
    const onOpenCommandPalette = vi.fn();

    render(<LibraryToolbar {...base} onOpenCommandPalette={onOpenCommandPalette} />);

    await user.click(screen.getByRole('button', { name: 'Open command palette' }));
    expect(onOpenCommandPalette).toHaveBeenCalledTimes(1);
  });

  it('tab order reaches search, chips, view toggle, Add game, then palette trigger', async () => {
    const user = userEvent.setup();
    render(<LibraryToolbar {...base} onAddGame={vi.fn()} onOpenCommandPalette={vi.fn()} />);

    await user.tab();
    expect(screen.getByRole('searchbox', { name: 'Search games' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'Recent' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'Name' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'All' })).toHaveFocus();

    for (let i = 0; i < 2; i += 1) {
      await user.tab();
    }
    expect(screen.getByRole('button', { name: 'Installed' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'Running' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'Grid view' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'List view' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'Add game' })).toHaveFocus();

    await user.tab();
    expect(screen.getByRole('button', { name: 'Open command palette' })).toHaveFocus();
  });

  it('omits the command palette control when no handler is provided', () => {
    render(<LibraryToolbar {...base} />);
    expect(screen.queryByRole('button', { name: 'Open command palette' })).not.toBeInTheDocument();
  });

  it('invokes onAddGame from the Add game button', async () => {
    const user = userEvent.setup();
    const onAddGame = vi.fn();

    render(<LibraryToolbar {...base} onAddGame={onAddGame} />);

    await user.click(screen.getByRole('button', { name: 'Add game' }));
    expect(onAddGame).toHaveBeenCalledTimes(1);
  });

  it('disables Add game when addGameDisabled is true', () => {
    render(<LibraryToolbar {...base} onAddGame={vi.fn()} addGameDisabled />);
    expect(screen.getByRole('button', { name: 'Add game' })).toBeDisabled();
  });

  it('invokes onImportSteam from the Import from Steam button, placed before Add game', async () => {
    const user = userEvent.setup();
    const onImportSteam = vi.fn();

    render(<LibraryToolbar {...base} onAddGame={vi.fn()} onImportSteam={onImportSteam} />);

    const importButton = screen.getByRole('button', { name: 'Import from Steam' });
    const addButton = screen.getByRole('button', { name: 'Add game' });
    expect(importButton.compareDocumentPosition(addButton) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    await user.click(importButton);
    expect(onImportSteam).toHaveBeenCalledTimes(1);
  });

  it('omits Import from Steam without a handler and forwards the button ref', () => {
    const { rerender } = render(<LibraryToolbar {...base} />);
    expect(screen.queryByRole('button', { name: 'Import from Steam' })).not.toBeInTheDocument();

    const importSteamButtonRef = createRef<HTMLButtonElement>();
    rerender(<LibraryToolbar {...base} onImportSteam={vi.fn()} importSteamButtonRef={importSteamButtonRef} />);
    expect(importSteamButtonRef.current).toBe(screen.getByRole('button', { name: 'Import from Steam' }));
  });
});
