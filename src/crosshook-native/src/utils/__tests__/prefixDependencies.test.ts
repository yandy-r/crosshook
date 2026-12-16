import { describe, expect, it } from 'vitest';
import { profilePrefixDependencies } from '../prefixDependencies';

describe('profilePrefixDependencies', () => {
  it('lists portable then machine-local verbs without repeats', () => {
    expect(
      profilePrefixDependencies({
        trainer: { required_protontricks: ['vcrun2019', 'dotnet48'] },
        local_override: { trainer: { extra_protontricks: ['xact', 'vcrun2019', 'xact'] } },
      })
    ).toEqual(['vcrun2019', 'dotnet48', 'xact']);
  });

  it('handles sparse profiles', () => {
    expect(profilePrefixDependencies({})).toEqual([]);
    expect(profilePrefixDependencies({ local_override: { trainer: { extra_protontricks: ['xact'] } } })).toEqual([
      'xact',
    ]);
  });
});
