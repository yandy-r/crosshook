import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const callCommandMock = vi.fn<(name: string, args?: unknown) => Promise<unknown>>();

vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));

let visibility: DocumentVisibilityState = 'visible';

function setVisibility(state: DocumentVisibilityState): void {
  visibility = state;
  document.dispatchEvent(new Event('visibilitychange'));
}

// Module-level report state: import fresh for every test.
async function importWatch() {
  return (await import('../windowPresentation')).watchPresentation;
}

const reports = () =>
  callCommandMock.mock.calls.filter(([name]) => name === 'bench_presentation').map(([, args]) => args);

async function flush(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe('watchPresentation', () => {
  beforeEach(() => {
    vi.resetModules();
    visibility = 'visible';
    vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
    callCommandMock.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('reports nothing while the page stays visible', async () => {
    const stop = (await importWatch())();
    await flush();
    expect(reports()).toEqual([]);
    stop();
  });

  it('reports a page hidden at start, then each change, in order', async () => {
    visibility = 'hidden';
    const stop = (await importWatch())();
    setVisibility('hidden');
    setVisibility('visible');
    setVisibility('visible');
    setVisibility('hidden');
    await flush();
    expect(reports()).toEqual([{ presented: false }, { presented: true }, { presented: false }]);
    stop();
  });

  it('sends the next report only after the previous one settled', async () => {
    let settle: () => void = () => {};
    callCommandMock.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          settle = resolve;
        })
    );
    const stop = (await importWatch())();
    setVisibility('hidden');
    setVisibility('visible');
    await flush();
    expect(reports()).toEqual([{ presented: false }]);
    settle();
    await flush();
    expect(reports()).toEqual([{ presented: false }, { presented: true }]);
    stop();
  });

  it('stops listening once stopped', async () => {
    const stop = (await importWatch())();
    stop();
    setVisibility('hidden');
    await flush();
    expect(reports()).toEqual([]);
  });

  it('warns once and keeps reporting after a failed call', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    callCommandMock.mockRejectedValue(new Error('ipc down'));
    const stop = (await importWatch())();
    setVisibility('hidden');
    setVisibility('visible');
    await flush();
    expect(reports()).toEqual([{ presented: false }, { presented: true }]);
    expect(warn).toHaveBeenCalledTimes(1);
    stop();
  });
});
