import { callCommand } from '@/lib/ipc';

/**
 * Startup-benchmark presentation watch (YAN-2052). Until READY, WebKitGTK runs no animation
 * frames while the window is not presented (minimized, another virtual desktop, display off),
 * so the double-frame READY never comes. While watching, this reports each change of
 * `document.visibilityState` to the backend `bench_presentation` command, which writes a
 * `BENCH_WAITING:` line in bench mode only (and does nothing otherwise, or after READY).
 *
 * Only changes are reported: hidden when the page is or becomes hidden, presented again only
 * after a hidden report. Calls are chained so the backend sees them in order, and a failure
 * warns once and never rejects.
 */

let hiddenReported = false;
let chain: Promise<void> = Promise.resolve();
let warned = false;

function report(presented: boolean): void {
  if (hiddenReported === !presented) {
    return;
  }
  hiddenReported = !presented;
  chain = chain
    .then(() => callCommand('bench_presentation', { presented }))
    .then(
      () => undefined,
      (error: unknown) => {
        if (!warned) {
          warned = true;
          console.warn('bench_presentation call failed:', error);
        }
      }
    );
}

function sync(): void {
  report(document.visibilityState !== 'hidden');
}

/**
 * Starts watching (reporting the current state at once) and returns the function that stops it.
 * The caller stops it when READY fires; the backend ignores any report after READY anyway.
 */
export function watchPresentation(): () => void {
  sync();
  document.addEventListener('visibilitychange', sync);
  return () => document.removeEventListener('visibilitychange', sync);
}
