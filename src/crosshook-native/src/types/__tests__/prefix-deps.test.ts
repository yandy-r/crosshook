import { describe, expect, it } from 'vitest';
import {
  dependencyToolCaption,
  type PrefixVersionRepairStatus,
  type RepairProton,
  repairProtonNotice,
} from '../prefix-deps';

function status(repair_proton?: RepairProton | null): PrefixVersionRepairStatus {
  return { required: true, state: 'failed', last_error: null, in_progress: false, last_recovery: null, repair_proton };
}

// YAN-2843: the repair names the Proton build it runs with.
describe('repairProtonNotice', () => {
  it('names the requesting profile build and warns that Wine may update the prefix', () => {
    const text = repairProtonNotice(status({ source: 'requesting_profile', build_name: 'GE-Proton11-16' }));
    expect(text).toContain('“GE-Proton11-16”');
    expect(text).toContain("this profile's Proton build");
    expect(text).toContain('Wine may update the prefix to this build.');
  });

  it('names the prefix and installing profile builds without an update warning', () => {
    for (const source of ['prefix_build', 'install_profile'] as const) {
      const text = repairProtonNotice(status({ source, build_name: 'Proton 9.0' }));
      expect(text).toContain('“Proton 9.0”');
      expect(text).not.toContain('update');
    }
  });

  // YAN-3203: a repair that sets the prefix up says plainly that it upgrades it.
  it('says the repair upgrades the prefix when it sets the prefix up first', () => {
    expect(
      repairProtonNotice(status({ source: 'requesting_profile', build_name: 'GE-Proton11-16', sets_up_prefix: true }))
    ).toBe(
      "The Proton build that set up this prefix is no longer installed, so the repair uses this profile's Proton build, “GE-Proton11-16”. It first sets the prefix up with this build, which upgrades the prefix to it."
    );
    expect(
      repairProtonNotice(status({ source: 'install_profile', build_name: 'Proton 9.0', sets_up_prefix: true }))
    ).toBe(
      'The Proton build that set up this prefix is no longer installed, so the repair uses the Proton build of the profile that installed the dependency, “Proton 9.0”. It first sets the prefix up with this build, which upgrades the prefix to it.'
    );
  });

  it('says what to fix when no build is available', () => {
    expect(repairProtonNotice(status({ source: 'missing', build_name: null }))).toBe(
      'No installed Proton build is available for this repair. Set and save a Proton version on this profile, then retry.'
    );
  });

  it('falls back to a fixed text without a build name, and to nothing without a build', () => {
    expect(repairProtonNotice(status({ source: 'prefix_build', build_name: null }))).toBe(
      'The repair uses the Proton build that set up this prefix.'
    );
    expect(repairProtonNotice(status(null))).toBeNull();
    expect(repairProtonNotice(status())).toBeNull();
  });
});

// YAN-2845: the caption names the tool the backend selected.
describe('dependencyToolCaption', () => {
  it('names the tool that runs, or nothing', () => {
    const base = status(null);
    expect(
      dependencyToolCaption({
        ...base,
        dependency_tool: { tool: 'protontricks', from_settings: false, fallback: null, message: null },
      })
    ).toBe('Dependency tool · Protontricks');
    expect(
      dependencyToolCaption({
        ...base,
        dependency_tool: { tool: null, from_settings: false, fallback: null, message: 'no tool' },
      })
    ).toBeNull();
    expect(dependencyToolCaption(base)).toBeNull();
  });
});
