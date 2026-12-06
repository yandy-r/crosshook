import { beforeEach, describe, expect, it } from 'vitest';
import { configureMockHandlers, mockCallCommand } from '@/test/render';
import type { EnvironmentSaveResult, GameProfile } from '../../../types/profile';
import { subscribeEvent } from '../../events';

const ALPHA = 'Test Game Alpha';

async function load(): Promise<GameProfile> {
  return mockCallCommand<GameProfile>('profile_load', { name: ALPHA });
}

describe('mock profile_save_environment', () => {
  let events: unknown[];

  beforeEach(async () => {
    configureMockHandlers();
    await mockCallCommand('profile_list');
    events = [];
    await subscribeEvent<unknown>('profiles-changed', (event) => {
      events.push(event.payload);
    });
  });

  it('replaces only the Environment record and keeps a concurrent section edit', async () => {
    const seen = (await load()).launch.custom_env_vars;
    // Another writer saves a different section after the editor loaded the profile.
    await mockCallCommand('profile_save_command_arguments', {
      name: ALPHA,
      commandArguments: { enabled_argument_ids: [], custom_args: ['--other'] },
    });

    const result = await mockCallCommand<EnvironmentSaveResult>('profile_save_environment', {
      name: ` ${ALPHA} `,
      customEnvVars: { ...seen, FOO: '1' },
      expectedCustomEnvVars: seen,
    });

    expect(result).toEqual({ status: 'saved', custom_env_vars: { ...seen, FOO: '1' } });
    const stored = await load();
    expect(stored.launch.command_arguments.custom_args).toEqual(['--other']);
    expect(stored.launch.custom_env_vars).toEqual({ ...seen, FOO: '1' });
    expect(events.at(-1)).toEqual({ reason: { kind: 'saved' }, names: [ALPHA] });
  });

  it('reports a conflict and writes nothing when the Environment record changed concurrently', async () => {
    const seen = (await load()).launch.custom_env_vars;
    await mockCallCommand('profile_save_environment', {
      name: ALPHA,
      customEnvVars: { ELSEWHERE: '1' },
      expectedCustomEnvVars: null,
    });
    events.length = 0;

    const result = await mockCallCommand<EnvironmentSaveResult>('profile_save_environment', {
      name: ALPHA,
      customEnvVars: { MINE: '1' },
      expectedCustomEnvVars: seen,
    });

    expect(result).toEqual({ status: 'conflict', custom_env_vars: { ELSEWHERE: '1' } });
    expect((await load()).launch.custom_env_vars).toEqual({ ELSEWHERE: '1' });
    expect(events).toEqual([]);
  });

  it('rejects snake_case invoke keys like the Tauri boundary', async () => {
    await expect(
      mockCallCommand('profile_save_environment', { name: ALPHA, custom_env_vars: {}, expectedCustomEnvVars: null })
    ).rejects.toThrow('[dev-mock]');
  });
});
