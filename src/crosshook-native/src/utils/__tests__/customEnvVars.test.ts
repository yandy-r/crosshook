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
  it('saves keys trimmed and skips blank rows', () => {
    expect(
      customEnvRowsToRecord([
        { id: 'a', key: ' FOO ', value: '1' },
        { id: 'b', key: '   ', value: '' },
      ])
    ).toEqual({ FOO: '1' });
  });
});
