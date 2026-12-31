import { type MutableRefObject, useCallback } from 'react';

import { isFocusable } from '@/lib/focus-utils';
import {
  focusElement,
  getCurrentIndex,
  getFocusableElements,
  getFocusZoneForElement,
  getFocusZoneRoot,
  getNavigationRoot,
  getRootElement,
  isModalNavigationRoot,
} from './dom';
import type { FocusScope, FocusZone, GamepadNavOptions } from './types';

interface FocusManagementArgs {
  rootRef: MutableRefObject<HTMLElement | null>;
  activeZoneRef: MutableRefObject<FocusZone | null>;
  lastFocusedByZoneRef: MutableRefObject<Partial<Record<FocusZone, HTMLElement>>>;
  options: GamepadNavOptions;
}

export function useFocusManagement({ rootRef, activeZoneRef, lastFocusedByZoneRef, options }: FocusManagementArgs) {
  const updateActiveState = useCallback(() => {
    const current = document.activeElement;
    const currentElement = current instanceof HTMLElement ? current : null;
    const focusZone = getFocusZoneForElement(getRootElement(rootRef), currentElement);

    if (focusZone) {
      activeZoneRef.current = focusZone;
      if (currentElement && document.contains(currentElement) && isFocusable(currentElement)) {
        lastFocusedByZoneRef.current[focusZone] = currentElement;
      }
    }
  }, [activeZoneRef, lastFocusedByZoneRef, rootRef]);

  const getCurrentZone = useCallback((): FocusZone | null => {
    const root = getRootElement(rootRef);
    const active = document.activeElement;

    if (active instanceof HTMLElement) {
      const zone = getFocusZoneForElement(root, active);
      if (zone) {
        activeZoneRef.current = zone;
        return zone;
      }
    }

    return activeZoneRef.current;
  }, [activeZoneRef, rootRef]);

  const focusZone = useCallback(
    (zone: FocusZone, preference: 'remembered' | 'first' | 'last' = 'remembered', scrollIntoView = true): boolean => {
      const root = getRootElement(rootRef);
      const zoneRoot = getFocusZoneRoot(root, zone);

      if (!zoneRoot) {
        return false;
      }

      const focusables = getFocusableElements(zoneRoot);
      if (focusables.length === 0) {
        return false;
      }

      const rememberedElement = lastFocusedByZoneRef.current[zone];
      const rememberedIndex =
        rememberedElement && zoneRoot.contains(rememberedElement) ? focusables.indexOf(rememberedElement) : -1;

      let targetIndex = rememberedIndex;
      if (preference === 'first') {
        targetIndex = 0;
      } else if (preference === 'last') {
        targetIndex = focusables.length - 1;
      } else if (rememberedIndex < 0) {
        targetIndex = 0;
      }

      const target = focusables[targetIndex];
      if (!target) {
        return false;
      }

      focusElement(target, scrollIntoView);
      activeZoneRef.current = zone;
      lastFocusedByZoneRef.current[zone] = target;
      options.onFocusChange?.(target);

      return true;
    },
    [activeZoneRef, lastFocusedByZoneRef, options, rootRef]
  );

  const switchZone = useCallback(
    (zone: FocusZone): boolean => {
      const root = getRootElement(rootRef);
      if (!getFocusZoneRoot(root, zone)) {
        return false;
      }

      return focusZone(zone, 'remembered');
    },
    [focusZone, rootRef]
  );

  const cycleSidebarView = useCallback(
    (direction: -1 | 1): boolean => {
      const root = getRootElement(rootRef);
      const sidebarRoot = getFocusZoneRoot(root, 'sidebar');

      if (!sidebarRoot) {
        return false;
      }

      const focusables = getFocusableElements(sidebarRoot);
      if (focusables.length === 0) {
        return false;
      }

      const activeElement = document.activeElement;
      const activeTrigger =
        sidebarRoot.querySelector<HTMLElement>('[data-state="active"]') ??
        sidebarRoot.querySelector<HTMLElement>('[aria-current="page"]');
      const currentIndex = getCurrentIndex(
        focusables,
        activeElement instanceof HTMLElement && sidebarRoot.contains(activeElement) ? activeElement : activeTrigger
      );
      const baseIndex = currentIndex >= 0 ? currentIndex : 0;
      const targetIndex =
        direction > 0 ? (baseIndex + 1) % focusables.length : (baseIndex - 1 + focusables.length) % focusables.length;
      const target = focusables[targetIndex];

      if (!target) {
        return false;
      }

      focusElement(target);
      target.click();
      activeZoneRef.current = 'sidebar';
      lastFocusedByZoneRef.current.sidebar = target;
      options.onFocusChange?.(target);

      return true;
    },
    [activeZoneRef, lastFocusedByZoneRef, options, rootRef]
  );

  /**
   * Moves focus one step. `zone` stays inside the current focus zone (arrow keys, d-pad and stick);
   * `page` walks every zone in document order (Tab).
   */
  const moveFocus = useCallback(
    (step: -1 | 1, scope: FocusScope) => {
      const root = getRootElement(rootRef);
      const navigationRoot = getNavigationRoot(rootRef);
      const zone = scope === 'zone' && !isModalNavigationRoot(navigationRoot) ? getCurrentZone() : null;
      const active = document.activeElement;
      // A Radix tab list is focusable itself and hands focus straight back to its current tab, so stepping
      // backwards from that tab has to skip the list.
      const focusables = getFocusableElements((zone && getFocusZoneRoot(root, zone)) ?? navigationRoot).filter(
        (element) => element === active || element.getAttribute('role') !== 'tablist' || !element.contains(active)
      );
      if (focusables.length === 0) {
        return;
      }

      const firstIndex = step > 0 ? 0 : focusables.length - 1;
      const currentIndex = getCurrentIndex(focusables, active);
      let target = focusables[currentIndex < 0 ? firstIndex : currentIndex + step];
      if (!target) {
        if (options.wrap === false) {
          return;
        }
        target = focusables[firstIndex];
      }

      focusElement(target);
      const targetZone = getFocusZoneForElement(root, target);
      if (targetZone) {
        activeZoneRef.current = targetZone;
        lastFocusedByZoneRef.current[targetZone] = target;
      }
      options.onFocusChange?.(target);
    },
    [activeZoneRef, getCurrentZone, lastFocusedByZoneRef, options, rootRef]
  );

  const focusNext = useCallback((scope: FocusScope = 'zone') => moveFocus(1, scope), [moveFocus]);

  const focusPrevious = useCallback((scope: FocusScope = 'zone') => moveFocus(-1, scope), [moveFocus]);

  const confirm = useCallback(() => {
    const current = document.activeElement;
    if (current instanceof HTMLElement) {
      current.click();
    }

    options.onConfirm?.(current instanceof HTMLElement ? current : null);
  }, [options]);

  const back = useCallback(() => {
    const navigationRoot = getNavigationRoot(rootRef);
    if (!isModalNavigationRoot(navigationRoot)) {
      const root = getRootElement(rootRef);
      const currentZone: FocusZone | null = getCurrentZone();

      if (currentZone === 'inspector') {
        if (getFocusZoneRoot(root, 'content') && switchZone('content')) {
          return;
        }
        if (getFocusZoneRoot(root, 'sidebar') && switchZone('sidebar')) {
          return;
        }
      }

      if (currentZone === 'content' && getFocusZoneRoot(root, 'sidebar') && switchZone('sidebar')) {
        return;
      }

      if (currentZone === 'sidebar' && getFocusZoneRoot(root, 'sidebar')) {
        return;
      }
    }

    options.onBack?.();
  }, [getCurrentZone, options, rootRef, switchZone]);

  return {
    updateActiveState,
    getCurrentZone,
    focusZone,
    switchZone,
    cycleSidebarView,
    focusNext,
    focusPrevious,
    confirm,
    back,
  };
}
