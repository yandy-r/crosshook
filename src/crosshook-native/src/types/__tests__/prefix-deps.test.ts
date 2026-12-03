import { describe, expect, it } from 'vitest';
import { type PrefixVersionRepairStatus, type RepairProton, repairProtonNotice } from '../prefix-deps';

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
