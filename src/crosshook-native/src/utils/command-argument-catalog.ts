import { callCommand } from '@/lib/ipc';
import type { CommandArgumentCatalogPayload, CommandArgumentEntry } from '@/types/launch-command-arguments';

let _cached: CommandArgumentCatalogPayload | null = null;

/** Fetches the command-argument catalog from the Rust backend.
 *  Caches the result in memory — subsequent calls return instantly. */
export async function fetchCommandArgumentCatalog(): Promise<CommandArgumentCatalogPayload> {
  if (_cached) return _cached;
  _cached = await callCommand<CommandArgumentCatalogPayload>('get_command_argument_catalog');
  return _cached;
}

/** Build a lookup map from entry id to entry. */
export function buildArgumentsById(entries: readonly CommandArgumentEntry[]): Record<string, CommandArgumentEntry> {
  const map: Record<string, CommandArgumentEntry> = {};
  for (const entry of entries) {
    map[entry.id] = entry;
  }
  return map;
}

export { buildConflictMatrix } from './optimization-catalog';
