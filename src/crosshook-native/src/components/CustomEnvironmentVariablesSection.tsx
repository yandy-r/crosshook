import { type ChangeEvent, useEffect, useMemo, useState } from 'react';

import type { GameProfile } from '../types';
import {
  type CustomEnvVarRow,
  customEnvDuplicateRowIds,
  customEnvRowError,
  customEnvRowsHaveErrors,
  customEnvRowsToRecord,
} from '../utils/customEnvVars';
import { envVarSignature } from '../utils/envVarSignature';

function recordToCustomEnvRows(record: Record<string, string>): CustomEnvVarRow[] {
  return Object.entries(record).map(([key, value]) => ({
    id: crypto.randomUUID(),
    key,
    value,
  }));
}

interface CustomEnvironmentVariablesSectionProps {
  profileName: string;
  customEnvVars: Record<string, string>;
  onUpdateProfile: (updater: (current: GameProfile) => GameProfile) => void;
  idPrefix: string;
  onAutoSaveBlur?: (
    trigger: 'key' | 'value',
    row: Readonly<{ key: string; value: string }>,
    nextEnvVars: Readonly<Record<string, string>>
  ) => void;
}

export function CustomEnvironmentVariablesSection(props: CustomEnvironmentVariablesSectionProps) {
  const { profileName, customEnvVars, onUpdateProfile, idPrefix, onAutoSaveBlur } = props;
  const [rows, setRows] = useState<CustomEnvVarRow[]>(() => recordToCustomEnvRows(customEnvVars));
  const customEnvVarsSignature = useMemo(
    () => JSON.stringify([profileName, envVarSignature(customEnvVars)]),
    [profileName, customEnvVars]
  );

  useEffect(() => {
    setRows((currentRows) => {
      const currentSignature = JSON.stringify([profileName, envVarSignature(customEnvRowsToRecord(currentRows))]);
      if (currentSignature === customEnvVarsSignature) {
        return currentRows;
      }
      return recordToCustomEnvRows(customEnvVars);
    });
  }, [profileName, customEnvVars, customEnvVarsSignature]);

  const duplicateIds = useMemo(() => customEnvDuplicateRowIds(rows), [rows]);

  const applyRows = (next: CustomEnvVarRow[]) => {
    setRows(next);
    if (customEnvRowsHaveErrors(next)) {
      return;
    }
    onUpdateProfile((current) => ({
      ...current,
      launch: {
        ...current.launch,
        custom_env_vars: customEnvRowsToRecord(next),
      },
    }));
  };

  const precedenceId = `${idPrefix}-custom-env-precedence`;

  return (
    <div className="crosshook-install-section">
      <div className="crosshook-install-section-title">Custom Environment Variables</div>
      <p className="crosshook-help-text" id={precedenceId}>
        Custom variables override built-in launch optimization variables when keys conflict.
      </p>
      {rows.length === 0 ? (
        <p className="crosshook-help-text">No custom variables configured for this profile.</p>
      ) : null}

      <div className="crosshook-custom-env-rows">
        {rows.map((row) => {
          const rowErr = customEnvRowError(row, duplicateIds);
          const rowErrorId = `${idPrefix}-custom-env-err-${row.id}`;
          const keyInputId = `${idPrefix}-custom-env-key-${row.id}`;
          const valueInputId = `${idPrefix}-custom-env-val-${row.id}`;
          const valueInvalid = row.value.includes('\0');
          const keyInvalid = Boolean(rowErr) && !valueInvalid;
          const describeKey = [keyInvalid ? rowErrorId : '', precedenceId].filter(Boolean).join(' ') || undefined;
          const describeValue = [valueInvalid ? rowErrorId : '', precedenceId].filter(Boolean).join(' ') || undefined;

          return (
            <div key={row.id} className="crosshook-custom-env-row">
              <div className="crosshook-custom-env-fields">
                <div className="crosshook-field">
                  <label className="crosshook-label" htmlFor={keyInputId}>
                    Key
                  </label>
                  <input
                    id={keyInputId}
                    className="crosshook-input"
                    value={row.key}
                    placeholder="DXVK_HUD"
                    aria-invalid={keyInvalid}
                    aria-describedby={describeKey}
                    onChange={(event: ChangeEvent<HTMLInputElement>) => {
                      const nextKey = event.target.value;
                      applyRows(rows.map((r) => (r.id === row.id ? { ...r, key: nextKey } : r)));
                    }}
                    onBlur={() => {
                      if (row.key.trim().length > 0 && rowErr === null) {
                        onAutoSaveBlur?.('key', { key: row.key, value: row.value }, customEnvRowsToRecord(rows));
                      }
                    }}
                  />
                </div>
                <div className="crosshook-field">
                  <label className="crosshook-label" htmlFor={valueInputId}>
                    Value
                  </label>
                  <input
                    id={valueInputId}
                    className="crosshook-input"
                    value={row.value}
                    placeholder="1"
                    aria-invalid={valueInvalid}
                    aria-describedby={describeValue}
                    onChange={(event: ChangeEvent<HTMLInputElement>) => {
                      const nextVal = event.target.value;
                      applyRows(rows.map((r) => (r.id === row.id ? { ...r, value: nextVal } : r)));
                    }}
                    onBlur={() => {
                      if (row.key.trim().length > 0 && rowErr === null) {
                        onAutoSaveBlur?.('value', { key: row.key, value: row.value }, customEnvRowsToRecord(rows));
                      }
                    }}
                  />
                </div>
                <div className="crosshook-field">
                  <button
                    type="button"
                    className="crosshook-button crosshook-button--secondary"
                    aria-label="Remove this environment variable row"
                    onClick={() => {
                      const nextRows = rows.filter((r) => r.id !== row.id);
                      const hasErrors = customEnvRowsHaveErrors(nextRows);
                      applyRows(nextRows);
                      if (!hasErrors) {
                        onAutoSaveBlur?.('key', { key: row.key, value: row.value }, customEnvRowsToRecord(nextRows));
                      }
                    }}
                  >
                    Remove
                  </button>
                </div>
              </div>
              {rowErr ? (
                <p id={rowErrorId} className="crosshook-danger" role="alert">
                  {rowErr}
                </p>
              ) : null}
            </div>
          );
        })}
      </div>

      <button
        type="button"
        className="crosshook-button crosshook-button--secondary crosshook-custom-env-add"
        onClick={() => applyRows([...rows, { id: crypto.randomUUID(), key: '', value: '' }])}
      >
        Add variable
      </button>
    </div>
  );
}
