import { describe, expect, it } from 'vitest';
import { customEnvRowsToRecord } from '../customEnvVars';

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
