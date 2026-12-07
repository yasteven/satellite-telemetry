import { useEffect, useState } from 'react';
import { api, validateEntry } from '../api';
import type { ManualOrbit, NewTelemetry, Telemetry } from '../types';

export function ManualReading({
  entry,
  onSaved,
}: {
  entry: Telemetry;
  onSaved: (entry: Telemetry) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<NewTelemetry>(entry);
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  async function save(event: React.FormEvent) {
    event.preventDefault();
    const invalid = validateEntry(draft);
    if (invalid) {
      setError(invalid);
      return;
    }
    setSaving(true);
    setError('');
    try {
      onSaved(await api.update(entry.id, draft));
      setEditing(false);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setSaving(false);
    }
  }
  return (
    <form className="inline-editor" aria-label="Manual reading" onSubmit={save}>
      <div className="panel-label">SAVED MANUAL READING</div>
      {editing ? (
        <>
          <label>
            Altitude (km)
            <input
              type="number"
              step="any"
              required
              value={Number.isNaN(draft.altitude) ? '' : draft.altitude}
              onChange={(e) => setDraft({ ...draft, altitude: e.target.valueAsNumber })}
            />
          </label>
          <label>
            Velocity (km/s)
            <input
              type="number"
              step="any"
              required
              value={Number.isNaN(draft.velocity) ? '' : draft.velocity}
              onChange={(e) => setDraft({ ...draft, velocity: e.target.valueAsNumber })}
            />
          </label>
          <label>
            Timestamp (UTC)
            <input
              type="datetime-local"
              step="0.001"
              required
              value={draft.timestamp.replace(/Z$/, '')}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  timestamp: e.target.value ? new Date(`${e.target.value}Z`).toISOString() : '',
                })
              }
            />
          </label>
          <label>
            Health status
            <input
              required
              maxLength={32}
              value={draft.status}
              onChange={(e) => setDraft({ ...draft, status: e.target.value })}
            />
          </label>
          <div className="editor-buttons">
            <button className="button primary" disabled={saving}>
              Save reading
            </button>
            <button
              className="button"
              type="button"
              disabled={saving}
              onClick={() => {
                setEditing(false);
                setError('');
              }}
            >
              Cancel
            </button>
          </div>
        </>
      ) : (
        <>
          <div className="detail-readings">
            <div>
              <span>ALTITUDE</span>
              <strong>
                {entry.altitude.toFixed(2)}
                <small>km</small>
              </strong>
            </div>
            <div>
              <span>VELOCITY</span>
              <strong>
                {entry.velocity.toFixed(3)}
                <small>km/s</small>
              </strong>
            </div>
          </div>
          <button
            className="button"
            type="button"
            onClick={() => {
              setDraft({
                satelliteId: entry.satelliteId,
                timestamp: entry.timestamp,
                altitude: entry.altitude,
                velocity: entry.velocity,
                status: entry.status,
              });
              setEditing(true);
            }}
          >
            Edit reading
          </button>
        </>
      )}
      {error && (
        <p className="error-box" role="alert">
          {error}
        </p>
      )}
    </form>
  );
}

const fields = [
  ['inclination', 'Inclination (°)', 0, 180],
  ['ascendingNode', 'Ascending node (°)', 0, 359.999999],
  ['eccentricity', 'Eccentricity', 0, 0.999999],
  ['argumentOfPerigee', 'Argument of perigee (°)', 0, 359.999999],
  ['meanAnomaly', 'Mean anomaly (°)', 0, 359.999999],
  ['meanMotion', 'Mean motion (rev/day)', 0.5, 18],
] as const;
type Draft = Record<keyof ManualOrbit, string>;
const empty: Draft = {
  name: '',
  epoch: '',
  inclination: '',
  ascendingNode: '',
  eccentricity: '',
  argumentOfPerigee: '',
  meanAnomaly: '',
  meanMotion: '',
};

export function OrbitEditor({
  id,
  exists,
  timestamp,
  onSaved,
}: {
  id: string;
  exists: boolean;
  timestamp: string;
  onSaved: () => void;
}) {
  const [draft, setDraft] = useState<Draft>({
    ...empty,
    name: id,
    epoch: timestamp.replace(/Z$/, ''),
  });
  const [error, setError] = useState('');
  const [saved, setSaved] = useState('');
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!exists) return;
    const abort = new AbortController();
    setBusy(true);
    api
      .manualOrbit(id, abort.signal)
      .then((orbit) => {
        if (!abort.signal.aborted)
          setDraft(
            Object.fromEntries(
              Object.entries(orbit).map(([k, v]) => [
                k,
                String(v).replace(k === 'epoch' ? /Z$/ : /$^/, ''),
              ]),
            ) as Draft,
          );
      })
      .catch((e) => {
        if (!abort.signal.aborted) setError(e.message);
      })
      .finally(() => {
        if (!abort.signal.aborted) setBusy(false);
      });
    return () => abort.abort();
  }, [id, exists]);
  const change = (key: keyof Draft, value: string) => {
    setDraft((d) => ({ ...d, [key]: value }));
    setSaved('');
  };
  async function save(event: React.FormEvent) {
    event.preventDefault();
    setError('');
    setSaved('');
    if (
      !draft.name.trim() ||
      !draft.epoch ||
      fields.some(
        ([k, , min, max]) =>
          !draft[k].trim() || !Number.isFinite(+draft[k]) || +draft[k] < min || +draft[k] > max,
      )
    ) {
      setError('Complete the orbital elements within the shown ranges.');
      return;
    }
    setBusy(true);
    try {
      const orbit = Object.fromEntries(fields.map(([k]) => [k, +draft[k]]));
      await api.saveOrbit(id, {
        ...orbit,
        name: draft.name.trim(),
        epoch: new Date(`${draft.epoch}Z`).toISOString(),
      } as ManualOrbit);
      setSaved('Orbit saved. The scene updates each second.');
      onSaved();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <details className="orbit-editor">
      <summary>{exists ? 'Edit orbital elements' : 'Set orbital elements'}</summary>
      <form className="inline-editor" aria-label="Orbital elements" onSubmit={save}>
        <p>
          Mean elements drive the existing SGP4 view. Saved readings stay separate. Latitude,
          longitude and period are calculated.
        </p>
        <button
          type="button"
          className="button"
          disabled={busy}
          onClick={() => {
            setDraft({
              name: draft.name || id,
              epoch: timestamp.replace(/Z$/, ''),
              inclination: '51.6',
              ascendingNode: '0',
              eccentricity: '0.001',
              argumentOfPerigee: '0',
              meanAnomaly: '0',
              meanMotion: '15.5',
            });
            setSaved('');
          }}
        >
          Use LEO starting preset
        </button>
        <label>
          Name
          <input
            required
            maxLength={64}
            value={draft.name}
            onChange={(e) => change('name', e.target.value)}
          />
        </label>
        <label>
          Epoch (UTC)
          <input
            type="datetime-local"
            step="0.001"
            required
            value={draft.epoch}
            onChange={(e) => change('epoch', e.target.value)}
          />
        </label>
        {fields.map(([key, label, min, max]) => (
          <label key={key}>
            {label}
            <input
              type="number"
              step="any"
              min={min}
              max={max}
              required
              value={draft[key]}
              onChange={(e) => change(key, e.target.value)}
            />
          </label>
        ))}
        <p>Epoch must be within seven days of the scene clock. Zero drag is assumed.</p>
        <button className="button primary" disabled={busy}>
          {busy ? 'Saving / loading…' : 'Save orbit'}
        </button>
        {error && (
          <p className="error-box" role="alert">
            {error}
          </p>
        )}
        {saved && <p role="status">{saved}</p>}
      </form>
    </details>
  );
}
