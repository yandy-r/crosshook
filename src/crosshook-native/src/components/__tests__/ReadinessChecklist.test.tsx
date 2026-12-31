import { TooltipProvider } from '@radix-ui/react-tooltip';
import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { HostToolCheckResult } from '@/types/onboarding';
import { HostToolsReadinessSection } from '../ReadinessChecklist';

const tool: HostToolCheckResult = {
  tool_id: 'gamescope',
  display_name: 'Gamescope',
  is_available: false,
  is_required: false,
  category: 'performance',
  docs_url: '',
  tool_version: null,
  resolved_path: null,
  install_guidance: { distro_family: 'Arch', command: 'sudo pacman -S gamescope', alternatives: '' },
};

const originalClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
const originalExecCommand = Object.getOwnPropertyDescriptor(document, 'execCommand');

function restoreProperty(target: object, key: string, descriptor: PropertyDescriptor | undefined) {
  if (descriptor) {
    Object.defineProperty(target, key, descriptor);
  } else {
    Reflect.deleteProperty(target, key);
  }
}

describe('HostToolsReadinessSection install command copy', () => {
  const writeText = vi.fn<(text: string) => Promise<void>>();
  const execCommand = vi.fn<(command: string) => boolean>();

  async function renderExpanded() {
    const user = userEvent.setup();
    // userEvent.setup() installs its own clipboard stub, so replace it afterwards.
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    render(
      <TooltipProvider>
        <HostToolsReadinessSection toolChecks={[tool]} detectedDistroFamily="Arch" />
      </TooltipProvider>
    );
    await user.click(screen.getByRole('button', { name: 'Install help' }));
    return { user, copyButton: screen.getByRole('button', { name: 'Copy command' }) };
  }

  beforeEach(() => {
    writeText.mockReset();
    execCommand.mockReset();
    Object.defineProperty(document, 'execCommand', { configurable: true, value: execCommand });
  });

  afterEach(() => {
    restoreProperty(navigator, 'clipboard', originalClipboard);
    restoreProperty(document, 'execCommand', originalExecCommand);
  });

  it('copies through the fallback when the Clipboard API is blocked', async () => {
    writeText.mockRejectedValue(new Error('denied'));
    execCommand.mockReturnValue(true);
    const { user, copyButton } = await renderExpanded();

    await user.click(copyButton);

    expect(await screen.findByText('Copied!')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('shows an alert when every copy method fails and clears it once a retry succeeds', async () => {
    writeText.mockRejectedValueOnce(new Error('denied'));
    execCommand.mockReturnValue(false);
    const { user, copyButton } = await renderExpanded();

    await user.click(copyButton);

    expect(await screen.findByRole('alert')).toHaveTextContent('Failed to copy command.');
    expect(copyButton).toHaveTextContent('Copy command');

    writeText.mockResolvedValueOnce(undefined);
    await user.click(copyButton);

    expect(await screen.findByText('Copied!')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('drops the alert when the install help is closed and reopened', async () => {
    writeText.mockRejectedValue(new Error('denied'));
    execCommand.mockReturnValue(false);
    const { user, copyButton } = await renderExpanded();
    await user.click(copyButton);
    await screen.findByRole('alert');

    await user.click(screen.getByRole('button', { name: 'Hide' }));
    await user.click(screen.getByRole('button', { name: 'Install help' }));

    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('ignores a failure from an attempt that a newer copy superseded', async () => {
    let rejectFirst: (error: Error) => void = () => {};
    writeText.mockReturnValueOnce(
      new Promise<void>((_resolve, reject) => {
        rejectFirst = reject;
      })
    );
    writeText.mockResolvedValueOnce(undefined);
    execCommand.mockReturnValue(false);
    const { user, copyButton } = await renderExpanded();
    await user.click(copyButton);
    await user.click(copyButton);
    await screen.findByText('Copied!');

    await act(async () => rejectFirst(new Error('denied')));

    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(copyButton).toHaveTextContent('Copied!');
  });
});
