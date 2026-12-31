export function isSteamDeckRuntime(): boolean {
  if (typeof window === 'undefined') {
    return false;
  }

  const flag = (import.meta as ImportMeta & { env?: Record<string, string | undefined> }).env?.VITE_STEAM_DECK;

  if (flag === '1' || flag === 'true' || flag === 'TRUE') {
    return true;
  }

  const coarsePointer = window.matchMedia?.('(pointer: coarse)').matches ?? false;
  const handheldViewport = window.matchMedia?.('(max-width: 1280px) and (max-height: 800px)').matches ?? false;
  const userAgent = window.navigator.userAgent.toLowerCase();

  return coarsePointer && handheldViewport && userAgent.includes('steam');
}
