import type { MutableRefObject } from 'react';

export type FocusZone = 'sidebar' | 'content' | 'inspector';

/** How far one focus step may go: the current zone only, or every zone on the page. */
export type FocusScope = 'zone' | 'page';

export interface GamepadNavOptions {
  enabled?: boolean;
  onConfirm?: (element: HTMLElement | null) => void;
  onBack?: () => void;
  onFocusChange?: (element: HTMLElement | null) => void;
  wrap?: boolean;
}

export interface GamepadNavState {
  rootRef: MutableRefObject<HTMLElement | null>;
  controllerMode: boolean;
}

export type GamepadStateMap = Map<number, { buttons: boolean[]; axes: number[] }>;
