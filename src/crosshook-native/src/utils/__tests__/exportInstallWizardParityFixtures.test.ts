/**
 * Parity fixtures for the Rust install and onboarding view-models in
 * `crates/crosshook-view-model/src/install/validation` (the install
 * required-field gate and the validation message → field mapping) and
 * `crates/crosshook-view-model/src/onboarding` (the wizard required fields,
 * the stage titles and step numbers, and the readiness check badges).
 *
 * Each case runs the real Classic TypeScript and records input and output.
 * By default this test fails when the committed JSON under
 * `crates/crosshook-view-model/tests/fixtures/ts_parity/` differs from what
 * TypeScript produces now, so a behaviour change in either copy is caught.
 * `scripts/export-ts-parity-fixtures.sh` sets `CROSSHOOK_WRITE_PARITY_FIXTURES=1`
 * to rewrite the files instead.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { evaluateInstallRequiredFields } from '@/components/install/installValidation';
import { resolveCheckColor, resolveCheckIcon } from '@/components/wizard/checkBadges';
import { getTotalVisibleSteps, getVisibleStepNumber, STAGE_TITLES } from '@/components/wizard/wizardSteps';
import { evaluateWizardRequiredFields } from '@/components/wizard/wizardValidation';
import { mapValidationErrorToField } from '@/hooks/install/installValidationMapping';
import { makeProfileDraft } from '@/test/fixtures';
import type { GameProfile, ResolvedLaunchMethod } from '@/types';
import type { HealthIssueSeverity } from '@/types/health';
import { INSTALL_GAME_VALIDATION_MESSAGES } from '@/types/install';
import type { OnboardingWizardStage } from '@/types/onboarding';

const FIXTURE_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../../../crates/crosshook-view-model/tests/fixtures/ts_parity'
);
const WRITE = process.env.CROSSHOOK_WRITE_PARITY_FIXTURES === '1';
if (WRITE && process.env.CI) {
  throw new Error('CROSSHOOK_WRITE_PARITY_FIXTURES must not be set in CI: it would hide fixture drift.');
}

function checkFixture(name: string, data: unknown): void {
  const file = path.join(FIXTURE_DIR, `${name}.json`);
  const text = `${JSON.stringify(data, null, 2)}\n`;
  if (WRITE) {
    mkdirSync(FIXTURE_DIR, { recursive: true });
    writeFileSync(file, text);
    return;
  }
  expect(JSON.parse(readFileSync(file, 'utf8'))).toEqual(JSON.parse(text));
}

const METHODS: ResolvedLaunchMethod[] = ['proton_run', 'steam_applaunch', 'native'];
const FILLED = '/synthetic/value';
const WHITESPACE = ' \t ';

// ---------------------------------------------------------------------------
// Shared case shape: every field filled, all blank, all whitespace, then one
// field blank or whitespace at a time.
// ---------------------------------------------------------------------------

function valueVariants<K extends string>(keys: readonly K[]): { name: string; values: Record<K, string> }[] {
  const all = (value: string) => Object.fromEntries(keys.map((key) => [key, value])) as Record<K, string>;
  const variants = [
    { name: 'all_filled', values: all(FILLED) },
    { name: 'all_blank', values: all('') },
    { name: 'all_whitespace', values: all(WHITESPACE) },
  ];
  for (const key of keys) {
    variants.push({ name: `${key}_blank`, values: { ...all(FILLED), [key]: '' } });
    variants.push({ name: `${key}_whitespace`, values: { ...all(FILLED), [key]: WHITESPACE } });
  }
  return variants;
}

interface RequiredFieldOutput {
  id: string;
  label: string;
  is_satisfied: boolean;
}

function requiredOutput(result: ReturnType<typeof evaluateWizardRequiredFields>) {
  return {
    fields: result.fields.map(
      (field): RequiredFieldOutput => ({ id: field.id, label: field.label, is_satisfied: field.isSatisfied })
    ),
    is_ready: result.isReady,
    first_missing_id: result.firstMissingId,
  };
}

// ---------------------------------------------------------------------------
// installValidation.ts: the draft the install panel holds keeps the Proton
// and prefix paths under `steam.*` for `steam_applaunch` and `runtime.*`
// otherwise (the inverse of `hooks/install/installRequestBuild.ts`). The game
// executable stays blank to prove the gate never requires it.
// ---------------------------------------------------------------------------

const INSTALL_KEYS = [
  'profile_name',
  'game_name',
  'proton_path',
  'prefix_path',
  'steam_app_id',
  'installer_path',
] as const;
type InstallKey = (typeof INSTALL_KEYS)[number];

function installDraft(method: ResolvedLaunchMethod, values: Record<InstallKey, string>): GameProfile {
  const steam = method === 'steam_applaunch';
  return makeProfileDraft({
    game: { name: values.game_name, executable_path: '' } as GameProfile['game'],
    steam: {
      app_id: values.steam_app_id,
      compatdata_path: steam ? values.prefix_path : '',
      proton_path: steam ? values.proton_path : '',
    } as GameProfile['steam'],
    runtime: {
      prefix_path: steam ? '' : values.prefix_path,
      proton_path: steam ? '' : values.proton_path,
    } as GameProfile['runtime'],
  });
}

function installRequiredFixtures() {
  return METHODS.flatMap((method) =>
    valueVariants(INSTALL_KEYS).map(({ name, values }) => ({
      name: `${method}/${name}`,
      method,
      ...values,
      expected: requiredOutput(
        evaluateInstallRequiredFields({
          profileName: values.profile_name,
          profile: installDraft(method, values),
          launchMethod: method,
          installerPath: values.installer_path,
        })
      ),
    }))
  );
}

/** Backend texts, keyword sentences in Classic's precedence order, and misses. */
function installMessageFixtures() {
  const messages = [
    ...Object.values(INSTALL_GAME_VALIDATION_MESSAGES),
    'Invalid profile name: slashes are not allowed',
    'The name has invalid characters.',
    'PROFILE NAME is too long',
    'Installer path must exist',
    'Select a Windows .exe file.',
    'The installer media could not be read.',
    'Trainer path is unreadable',
    'Custom cover art path is not an image',
    'Custom portrait art path is not an image',
    'Custom background art path is not an image',
    'Proton path is not executable',
    'Prefix path is not a directory',
    'Final game executable path is missing',
    'The installer path and the proton path are both wrong',
    'The proton path and the prefix path are both wrong',
    'The trainer path and the proton path are both wrong',
    'final game executable path inside the prefix path',
    // Near misses: a keyword fragment alone maps to no field.
    'The trainer could not be found.',
    'The installer crashed.',
    'Proton is not installed.',
    'The prefix is busy.',
    'The cover art could not be decoded.',
    'The game executable path is missing.',
    'The profile could not be saved.',
    'Something unrelated went wrong.',
    '',
  ];
  return messages.map((message) => ({ message, field: mapValidationErrorToField(message) }));
}

// ---------------------------------------------------------------------------
// wizardValidation.ts
// ---------------------------------------------------------------------------

const WIZARD_KEYS = [
  'profile_name',
  'game_name',
  'executable_path',
  'steam_app_id',
  'steam_compatdata_path',
  'steam_proton_path',
  'runtime_prefix_path',
  'runtime_proton_path',
] as const;
type WizardKey = (typeof WIZARD_KEYS)[number];

function wizardDraft(values: Record<WizardKey, string>): GameProfile {
  return makeProfileDraft({
    game: { name: values.game_name, executable_path: values.executable_path } as GameProfile['game'],
    steam: {
      app_id: values.steam_app_id,
      compatdata_path: values.steam_compatdata_path,
      proton_path: values.steam_proton_path,
    } as GameProfile['steam'],
    runtime: {
      prefix_path: values.runtime_prefix_path,
      proton_path: values.runtime_proton_path,
    } as GameProfile['runtime'],
  });
}

function wizardRequiredFixtures() {
  return METHODS.flatMap((method) =>
    valueVariants(WIZARD_KEYS).map(({ name, values }) => ({
      name: `${method}/${name}`,
      method,
      ...values,
      expected: requiredOutput(
        evaluateWizardRequiredFields({
          profileName: values.profile_name,
          profile: wizardDraft(values),
          launchMethod: method,
        })
      ),
    }))
  );
}

// ---------------------------------------------------------------------------
// wizardSteps.ts and checkBadges.ts. `completed` is left out: the native
// wizard closes on save instead of showing a completion stage.
// ---------------------------------------------------------------------------

const STAGES: Exclude<OnboardingWizardStage, 'completed'>[] = [
  'identity_game',
  'runtime',
  'trainer',
  'media',
  'review',
];
const SEVERITIES: HealthIssueSeverity[] = ['error', 'warning', 'info'];

function stepFixtures() {
  return METHODS.flatMap((method) =>
    STAGES.map((stage) => ({
      stage,
      method,
      title: STAGE_TITLES[stage],
      step_number: getVisibleStepNumber(stage, method),
      total_steps: getTotalVisibleSteps(method),
    }))
  );
}

function badgeFixtures() {
  return SEVERITIES.map((severity) => ({
    severity,
    icon: resolveCheckIcon(severity),
    color: resolveCheckColor(severity),
  }));
}

describe('TS parity fixtures for the crosshook-view-model install and onboarding ports', () => {
  it('install validation', () =>
    checkFixture('install_validation', {
      required: installRequiredFixtures(),
      messages: installMessageFixtures(),
    }));

  it('onboarding wizard', () =>
    checkFixture('onboarding_wizard', {
      required: wizardRequiredFixtures(),
      steps: stepFixtures(),
      badges: badgeFixtures(),
    }));
});
