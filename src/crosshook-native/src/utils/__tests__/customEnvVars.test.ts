import { describe, expect, it } from 'vitest';

import { customEnvKeyFieldError, customEnvRowError, customEnvRowsToRecord } from '../customEnvVars';

const NAME_ERROR = 'Use letters, digits and underscores, not starting with a digit.';

describe('customEnvKeyFieldError', () => {
  it('rejects names the Flatpak launch cannot pass to the host', () => {
    for (const key of ['DXVK-HUD', 'FOO.BAR', '1ABC', 'FÖO']) {
      expect(customEnvKeyFieldError(key)).toBe(NAME_ERROR);
    }
  });

  it('accepts shell identifiers, also with surrounding whitespace', () => {
    for (const key of ['DXVK_HUD', '_X', 'mangohud2', ' FOO ']) {
      expect(customEnvKeyFieldError(key)).toBeNull();
    }
  });

  it('keeps the earlier, more specific key errors first', () => {
    expect(customEnvKeyFieldError('A=B')).toBe('Use a non-empty key without "=" characters.');
    expect(customEnvKeyFieldError('A\0B')).toBe('Key cannot contain NUL characters.');
    expect(customEnvKeyFieldError('PATH')).toBe('This key is managed by CrossHook runtime and cannot be overridden.');
  });

  it('reports the name error on the row', () => {
    expect(customEnvRowError({ id: 'a', key: '1ABC', value: '1' }, new Set())).toBe(NAME_ERROR);
  });
});

describe('customEnvRowsToRecord', () => {
  it('trims keys so a padded key names the same variable everywhere (YAN-1520)', () => {
    expect(
      customEnvRowsToRecord([
        { id: 'a', key: 'DXVK_ASYNC ', value: ' 1 ' },
        { id: 'b', key: '\tFOO', value: 'bar' },
      ])
    ).toEqual({ DXVK_ASYNC: ' 1 ', FOO: 'bar' });
  });

  it('skips blank keys and lets a later duplicate overwrite an earlier one', () => {
    expect(
      customEnvRowsToRecord([
        { id: 'a', key: '  ', value: 'x' },
        { id: 'b', key: 'KEY', value: 'first' },
        { id: 'c', key: ' KEY ', value: 'second' },
      ])
    ).toEqual({ KEY: 'second' });
  });
});
