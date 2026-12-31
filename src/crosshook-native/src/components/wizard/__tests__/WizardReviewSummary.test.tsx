import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { UmuInstallGuidance } from '@/types/onboarding';
import { WizardReviewSummary } from '../WizardReviewSummary';

const guidance: UmuInstallGuidance = {
  install_command: 'sudo pacman -S umu-launcher',
  docs_url: 'https://example.invalid/umu',
  description: 'umu-launcher is not installed.',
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

describe('WizardReviewSummary umu install command copy', () => {
  const writeText = vi.fn<(text: string) => Promise<void>>();
  const execCommand = vi.fn<(command: string) => boolean>();

  function renderSummary() {
    const user = userEvent.setup();
    // userEvent.setup() installs its own clipboard stub, so replace it afterwards.
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    render(
      <WizardReviewSummary
        validation={{ isReady: true, fields: [], firstMissingId: null }}
        readinessResult={null}
        checkError={null}
        umuInstallGuidance={guidance}
      />
    );
    return { user, copyButton: screen.getByRole('button', { name: /copy umu-launcher install command/i }) };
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
    let copiedText: string | undefined;
    execCommand.mockImplementation(() => {
      copiedText = document.querySelector('textarea')?.value;
      return true;
    });
    const { user, copyButton } = renderSummary();

    await user.click(copyButton);

    expect(await screen.findByText('Copied!')).toBeInTheDocument();
    expect(copiedText).toBe(guidance.install_command);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('shows an alert when every copy method fails and clears it once a retry succeeds', async () => {
    writeText.mockRejectedValueOnce(new Error('denied'));
    execCommand.mockReturnValue(false);
    const { user, copyButton } = renderSummary();

    await user.click(copyButton);

    expect(await screen.findByRole('alert')).toHaveTextContent('Failed to copy command.');
    expect(copyButton).toHaveTextContent('Copy command');

    writeText.mockResolvedValueOnce(undefined);
    await user.click(copyButton);

    expect(await screen.findByText('Copied!')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('clears the old alert while a retry is pending so a repeated failure shows again', async () => {
    writeText.mockRejectedValueOnce(new Error('denied'));
    execCommand.mockReturnValue(false);
    const { user, copyButton } = renderSummary();
    await user.click(copyButton);
    await screen.findByRole('alert');

    let rejectRetry: (error: Error) => void = () => {};
    writeText.mockReturnValueOnce(
      new Promise<void>((_resolve, reject) => {
        rejectRetry = reject;
      })
    );
    await user.click(copyButton);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();

    rejectRetry(new Error('denied'));
    expect(await screen.findByRole('alert')).toHaveTextContent('Failed to copy command.');
  });

  it.each([true, false])('returns focus to the copy button after the fallback (copied: %s)', async (copied) => {
    writeText.mockRejectedValue(new Error('denied'));
    execCommand.mockImplementation(() => {
      // Browsers focus the textarea on select(); happy-dom does not.
      document.querySelector('textarea')?.focus();
      return copied;
    });
    const { user, copyButton } = renderSummary();

    await user.click(copyButton);

    await screen.findByText(copied ? 'Copied!' : 'Failed to copy command.');
    expect(copyButton).toHaveFocus();
  });
});
