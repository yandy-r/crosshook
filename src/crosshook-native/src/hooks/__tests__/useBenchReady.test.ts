import { act, renderHook } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const callCommandMock = vi.fn<(name: string) => Promise<unknown>>();
const startBenchProbeMock = vi.fn<(name: string) => Promise<void>>();
const healthModuleLoaded = vi.fn();

vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string) => callCommandMock(name),
}));

// Probe modules whose factory runs only when something imports them; each still returns the real module.
vi.mock('@/lib/bench/healthTable', async (importOriginal) => {
  healthModuleLoaded('healthTable');
  return importOriginal();
});
vi.mock('@/lib/bench/healthScrollProbe', async (importOriginal) => {
  healthModuleLoaded('healthScrollProbe');
  return importOriginal();
});

// The hook uses module-level one-shot flags; import it fresh for every test.
async function importHook() {
  return (await import('../useBenchReady')).useBenchReady;
}

const benchReadyCalls = () => callCommandMock.mock.calls.filter(([name]) => name === 'bench_ready');

describe('useBenchReady', () => {
  beforeEach(() => {
    vi.resetModules();
    vi.doMock('@/lib/bench/benchProbe', () => ({
      startBenchProbe: (name: string) => startBenchProbeMock(name),
    }));
    vi.useFakeTimers();
    callCommandMock.mockReset().mockResolvedValue(null);
    startBenchProbeMock.mockReset().mockResolvedValue(undefined);
    healthModuleLoaded.mockReset();
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('does not fire before ready', async () => {
    const useBenchReady = await importHook();
    renderHook(() => useBenchReady(false));
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(benchReadyCalls()).toHaveLength(0);
  });

  it('fires once after two animation frames once ready', async () => {
    const useBenchReady = await importHook();
    const { rerender } = renderHook(({ ready }) => useBenchReady(ready), { initialProps: { ready: false } });
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(benchReadyCalls()).toHaveLength(0);

    rerender({ ready: true });
    act(() => {
      vi.advanceTimersByTime(16); // first rAF only
    });
    expect(benchReadyCalls()).toHaveLength(0);
    await act(async () => {
      vi.advanceTimersByTime(16); // second rAF fires the call
    });
    expect(benchReadyCalls()).toHaveLength(1);
  });

  it('does not fire again on remount or StrictMode double-invoke', async () => {
    const useBenchReady = await importHook();
    const first = renderHook(() => useBenchReady(true), { wrapper: StrictMode });
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    first.unmount();
    const second = renderHook(() => useBenchReady(true), { wrapper: StrictMode });
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    second.unmount();
    expect(benchReadyCalls()).toHaveLength(1);
  });

  it('unmount before frames cancel without consuming the one-shot', async () => {
    const useBenchReady = await importHook();
    const first = renderHook(() => useBenchReady(true));
    first.unmount(); // cleanup cancels pending rAFs before they run
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(benchReadyCalls()).toHaveLength(0);

    // One-shot survived the cancelled mount: a later mount still fires.
    renderHook(() => useBenchReady(true));
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(benchReadyCalls()).toHaveLength(1);
  });

  it('warns once when the command rejects', async () => {
    callCommandMock.mockRejectedValue(new Error('boom'));
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const useBenchReady = await importHook();
    renderHook(() => useBenchReady(true));
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(benchReadyCalls()).toHaveLength(1);
    await act(async () => {}); // flush rejection microtask
    expect(warnSpy).toHaveBeenCalledTimes(1);
  });

  it('makes no other call and leaves nothing registered when bench_ready returns null', async () => {
    const addDocument = vi.spyOn(document, 'addEventListener');
    const removeDocument = vi.spyOn(document, 'removeEventListener');
    const addWindow = vi.spyOn(window, 'addEventListener');
    const rafSpy = vi.spyOn(window, 'requestAnimationFrame');
    const observerSpy = vi.fn();
    const RealObserver = MutationObserver;
    vi.stubGlobal(
      'MutationObserver',
      class extends RealObserver {
        constructor(callback: MutationCallback) {
          super(callback);
          observerSpy();
        }
      }
    );

    const useBenchReady = await importHook();
    renderHook(() => useBenchReady(true));
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    await act(async () => {}); // flush the bench_ready promise chain

    expect(callCommandMock.mock.calls).toEqual([['bench_ready']]);
    expect(startBenchProbeMock).not.toHaveBeenCalled();
    expect(healthModuleLoaded).not.toHaveBeenCalled(); // the health probes stay unloaded in production
    // Only the pre-READY presentation watch, removed again when READY fired.
    expect(addDocument.mock.calls.map(([type]) => type)).toEqual(['visibilitychange']);
    expect(removeDocument).toHaveBeenCalledWith('visibilitychange', addDocument.mock.calls[0][1]);
    expect(addWindow).not.toHaveBeenCalled();
    expect(observerSpy).not.toHaveBeenCalled();
    // Only the two ready-paint frames that existed before the probe.
    expect(rafSpy).toHaveBeenCalledTimes(2);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('treats an undefined bench_ready result as null', async () => {
    callCommandMock.mockResolvedValue(undefined);
    const useBenchReady = await importHook();
    renderHook(() => useBenchReady(true));
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    await act(async () => {});
    expect(startBenchProbeMock).not.toHaveBeenCalled();
  });

  it('starts the probe once with the scenario name when bench_ready returns one', async () => {
    callCommandMock.mockResolvedValue({ name: 'search' });
    const useBenchReady = await importHook();
    const first = renderHook(() => useBenchReady(true), { wrapper: StrictMode });
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    await act(async () => {});
    first.unmount();
    renderHook(() => useBenchReady(true), { wrapper: StrictMode });
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    await act(async () => {});

    expect(benchReadyCalls()).toHaveLength(1);
    expect(startBenchProbeMock).toHaveBeenCalledTimes(1);
    expect(startBenchProbeMock).toHaveBeenCalledWith('search');
  });

  it('loads the health modules through the real bench probe for a health_table result (positive control)', async () => {
    vi.doUnmock('@/lib/bench/benchProbe');
    callCommandMock.mockImplementation(async (name: string) =>
      name === 'bench_ready' ? { name: 'health_table' } : null
    );
    const useBenchReady = await importHook();
    renderHook(() => useBenchReady(true));
    await act(async () => {
      vi.advanceTimersByTime(1000);
      // Both health modules must finish loading before this test resets the IPC mock.
      await vi.dynamicImportSettled();
    });

    expect(startBenchProbeMock).not.toHaveBeenCalled(); // the mocked probe is out of the way
    expect(healthModuleLoaded).toHaveBeenCalledWith('healthTable');
    expect(healthModuleLoaded).toHaveBeenCalledWith('healthScrollProbe');
  });

  it('reports a hidden page before READY and stops watching once READY fired', async () => {
    let visibility: DocumentVisibilityState = 'hidden';
    vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
    const useBenchReady = await importHook();
    renderHook(() => useBenchReady(true));
    await act(async () => {});
    expect(callCommandMock.mock.calls.map(([name]) => name)).toEqual(['bench_presentation']);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(benchReadyCalls()).toHaveLength(1);
    visibility = 'visible';
    document.dispatchEvent(new Event('visibilitychange'));
    await act(async () => {});
    expect(callCommandMock.mock.calls.map(([name]) => name)).toEqual(['bench_presentation', 'bench_ready']);
  });

  it('stops watching when unmounted before READY', async () => {
    const remove = vi.spyOn(document, 'removeEventListener');
    const useBenchReady = await importHook();
    const view = renderHook(() => useBenchReady(false));
    view.unmount();
    expect(remove).toHaveBeenCalledWith('visibilitychange', expect.any(Function));
  });
});
