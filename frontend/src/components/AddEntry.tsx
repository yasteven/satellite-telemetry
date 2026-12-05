import { useEffect, useRef, useState, type FormEvent } from 'react';
import { api, validateEntry } from '../api';
import { Icon } from './Icon';

export function AddEntry({
  satelliteId,
  timestamp,
  onClose,
  onSaved,
}: {
  satelliteId: string;
  timestamp?: string;
  onClose: () => void;
  onSaved: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving) return;
    const form = new FormData(event.currentTarget);
    const time = String(form.get('timestamp'));
    const entry = {
      satelliteId: String(form.get('satelliteId')).trim(),
      timestamp: `${time.length === 16 ? `${time}:00` : time}Z`,
      altitude: Number(form.get('altitude')),
      velocity: Number(form.get('velocity')),
      status: String(form.get('status')).trim(),
    };
    const invalid = validateEntry(entry);
    if (invalid) {
      setError(invalid);
      return;
    }
    setSaving(true);
    setError('');
    try {
      await api.create(entry);
      onSaved();
    } catch (e) {
      setError((e as Error).message);
      setSaving(false);
    }
  }
  return (
    <dialog
      className="entry-dialog"
      ref={dialog}
      aria-labelledby="entry-title"
      onCancel={(event) => {
        if (saving) event.preventDefault();
        else onClose();
      }}
    >
      <div className="dialog-heading">
        <div>
          <span className="eyebrow">TELEMETRY LOG</span>
          <h2 id="entry-title">Add a new entry</h2>
        </div>
        <button className="icon-button" aria-label="Close form" disabled={saving} onClick={onClose}>
          <Icon name="close" />
        </button>
      </div>
      <p className="muted">Record a reading for any satellite. All times are UTC.</p>
      <form onSubmit={submit} noValidate>
        <div className="form-grid">
          <label>
            Satellite ID
            <input
              name="satelliteId"
              defaultValue={satelliteId}
              placeholder="e.g. 25544"
              autoFocus
              required
              maxLength={64}
            />
          </label>
          <label>
            Timestamp (UTC)
            <input
              type="datetime-local"
              name="timestamp"
              step="1"
              defaultValue={(timestamp || new Date().toISOString()).slice(0, 19)}
              required
            />
          </label>
          <label>
            Altitude <span className="muted">km</span>
            <input name="altitude" type="number" step="any" min="0" placeholder="420.0" required />
          </label>
          <label>
            Velocity <span className="muted">km/s</span>
            <input name="velocity" type="number" step="any" min="0" placeholder="7.66" required />
          </label>
          <label className="span-two">
            Health status
            <input
              name="status"
              list="health-options"
              defaultValue="unknown"
              maxLength={32}
              required
            />
            <datalist id="health-options">
              <option value="healthy" />
              <option value="warning" />
              <option value="critical" />
              <option value="unknown" />
            </datalist>
          </label>
        </div>
        {error && (
          <p className="error-box" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-footer">
          <button className="button secondary" type="button" disabled={saving} onClick={onClose}>
            Cancel
          </button>
          <button className="button primary" disabled={saving}>
            {saving ? <span className="spinner" /> : <Icon name="plus" />}
            {saving ? 'Saving…' : 'Save entry'}
          </button>
        </div>
      </form>
    </dialog>
  );
}
