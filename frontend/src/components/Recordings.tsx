import { useCallback, useEffect, useRef, useState } from 'react';
import { Recorder, type CaptureState } from '../recording/Recorder';

type Recording = {
  id: string;
  name: string;
  createdAt: string;
  status: string;
  bytes: number;
  durationSeconds: number;
  error: string | null;
};
const size = (bytes: number) =>
  bytes < 1024 * 1024 ? `${Math.round(bytes / 1024)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

async function request(path: string, init: RequestInit = {}) {
  const response = await fetch(path, {
    ...init,
    signal: init.signal || AbortSignal.timeout(10_000),
  });
  if (!response.ok)
    throw new Error(
      (await response.json().catch(() => null))?.error?.message || 'Recording service unavailable.',
    );
  return response;
}

export function useRecordings(enabled: boolean, visible: boolean) {
  const [items, setItems] = useState<Recording[]>([]);
  const [selected, setSelected] = useState('');
  const [name, setName] = useState('Sat-Tel session');
  const [capture, setCapture] = useState<CaptureState>({ phase: 'idle', bytes: 0, message: '' });
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [deleting, setDeleting] = useState(false);
  const [revision, setRevision] = useState(0);
  const refresh = useCallback(() => setRevision((value) => value + 1), []);
  const recorder = useRef<Recorder | null>(null);
  const active = !['idle', 'saved', 'error'].includes(capture.phase);
  const current = items.find((item) => item.id === selected);
  useEffect(() => {
    if (!enabled) return;
    const session = new Recorder(setCapture, refresh);
    recorder.current = session;
    return () => session.dispose();
  }, [refresh, enabled]);
  useEffect(() => {
    if (capture.phase === 'saved' && capture.id) setSelected(capture.id);
  }, [capture.phase, capture.id]);
  useEffect(() => {
    if (!enabled || !visible) return;
    const abort = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const response = await request('/recordings', {
          signal: AbortSignal.any([abort.signal, AbortSignal.timeout(10_000)]),
        });
        const next: Recording[] = await response.json();
        if (abort.signal.aborted) return;
        setItems(next);
        setError('');
      } catch {
        if (!abort.signal.aborted) setError('Recording service unavailable.');
      } finally {
        if (!abort.signal.aborted) {
          setLoading(false);
          timer = setTimeout(poll, 5000);
        }
      }
    }
    void poll();
    return () => {
      abort.abort();
      clearTimeout(timer);
    };
  }, [revision, enabled, visible]);
  useEffect(() => {
    if (!active) return;
    const beforeUnload = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', beforeUnload);
    return () => window.removeEventListener('beforeunload', beforeUnload);
  }, [active]);
  async function remove() {
    if (!current) return;
    setDeleting(true);
    try {
      await request(`/recordings/${current.id}`, { method: 'DELETE' });
      setSelected('');
      refresh();
    } catch (error) {
      setError((error as Error).message);
    } finally {
      setDeleting(false);
    }
  }
  return {
    items,
    selected,
    setSelected,
    name,
    setName,
    capture,
    active,
    current,
    error,
    setError,
    loading,
    deleting,
    refresh,
    remove,
    start: () => void recorder.current?.start(name),
    stop: () => recorder.current?.stop(),
  };
}

export function Recordings({ session }: { session: ReturnType<typeof useRecordings> }) {
  const {
    items,
    selected,
    setSelected,
    name,
    setName,
    capture,
    active,
    current,
    error,
    setError,
    loading,
    deleting,
    refresh,
    remove,
  } = session;
  return (
    <section className="recordings-panel" aria-labelledby="recordings-heading">
      <div className="recordings-heading">
        <div>
          <div className="eyebrow">SESSION CAPTURE</div>
          <h2 id="recordings-heading">Recordings</h2>
        </div>
        <span className={active ? 'capture-status recording' : 'capture-status'} role="status">
          {active && <span className="status-dot" />}
          {capture.phase.toUpperCase()}
          {active ? ` · ${size(capture.bytes)} received` : ''}
        </span>
      </div>
      <div className="recordings-grid">
        <div className="capture-controls">
          <label htmlFor="recording-name">Recording name</label>
          <input
            id="recording-name"
            value={name}
            maxLength={120}
            disabled={active}
            onChange={(event) => setName(event.target.value)}
          />
          <p className="muted">
            Use RECORD in the header to capture this tab, a window or a screen with microphone
            audio.
          </p>
          <div className="recordings-list-heading">
            <span>Saved sessions</span>
            <button className="button secondary" onClick={refresh}>
              Refresh recordings
            </button>
          </div>
          {loading && (
            <p role="status">
              <span className="spinner" /> Loading recordings…
            </p>
          )}
          {error && <p className="recordings-error">{error}</p>}
          {!loading && !error && !items.length && <p className="muted">No recordings yet.</p>}
          <ul className="recordings-list" aria-label="Saved recordings">
            {items.map((item) => (
              <li key={item.id}>
                <button aria-pressed={selected === item.id} onClick={() => setSelected(item.id)}>
                  <strong>{item.name}</strong>
                  <span>
                    {new Date(item.createdAt).toISOString().slice(0, 19).replace('T', ' ') + ' UTC'}{' '}
                    · {size(item.bytes)}
                  </span>
                  <span>
                    {item.status}
                    {item.error ? ` — ${item.error}` : ''}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </div>
        <div className="recording-playback">
          <div className="recordings-list-heading">
            <h3>{current?.name || 'Playback'}</h3>
            {current && (
              <button
                className="button secondary"
                disabled={
                  deleting || ['recording', 'processing', 'deleting'].includes(current.status)
                }
                onClick={() => void remove()}
              >
                Delete recording
              </button>
            )}
          </div>
          {current?.status === 'ready' ? (
            <video
              key={current.id}
              aria-label="Recording playback"
              controls
              preload="metadata"
              src={`/recordings/${current.id}/media`}
              onError={() => setError('Could not play this recording. Refresh and try again.')}
            />
          ) : (
            <div className="playback-empty">
              {current ? `Recording ${current.status}.` : 'Select a saved session to play it here.'}
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
