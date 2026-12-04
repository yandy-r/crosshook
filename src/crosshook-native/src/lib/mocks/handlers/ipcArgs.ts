// Invoke-argument guards for mock handlers. Tauri 2 reads camelCase top-level
// invoke keys only and silently drops snake_case ones, so a mock that tolerates
// both spellings hides caller drift in browser dev mode. These guards make that
// drift fail loudly instead.
import type { Handler } from './types';

function argKeys(args: unknown): string[] {
  return args !== null && typeof args === 'object' ? Object.keys(args) : [];
}

/**
 * Throws when a top-level invoke key is snake_case (Tauri 2 would drop it).
 * Only top-level keys are checked: nested Serde payloads (e.g. `request.target_root`)
 * legitimately stay snake_case.
 */
export function assertCamelCaseArgs(command: string, args: unknown): void {
  const dropped = argKeys(args).filter((key) => key.includes('_'));
  if (dropped.length > 0) {
    throw new Error(
      `[dev-mock] ${command}: snake_case invoke key(s) ${dropped.join(', ')} are dropped by Tauri 2; send camelCase keys`
    );
  }
}

/** Throws when an invoke for a command that takes no arguments carries any key. */
export function assertNoArgs(command: string, args: unknown): void {
  const keys = argKeys(args);
  if (keys.length > 0) {
    throw new Error(`[dev-mock] ${command}: takes no arguments, got ${keys.join(', ')}`);
  }
}

/** Wraps `handler` so it rejects snake_case top-level invoke keys before running. */
export function camelCaseArgsOnly(command: string, handler: Handler): Handler {
  return (args) => {
    assertCamelCaseArgs(command, args);
    return handler(args);
  };
}
