import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import { api } from './api';
import { useScene, useTelemetry } from './hooks';
import type { OrbitTrack, Query, SceneFrame, Telemetry, ViewMode } from './types';
import { Viewport } from './components/Viewport';
import type { ViewportController } from './viewport/ViewportController';
import { AddEntry } from './components/AddEntry';
import { TelemetryTable } from './components/TelemetryTable';
import { Icon } from './components/Icon';
import { Recordings, useRecordings } from './components/Recordings';

import { ManualReading, OrbitEditor } from './components/ManualEditor';

const ReadmeView = lazy(() => import('./components/ReadmeView'));

const initialQuery: Query = {
  satelliteId: '',
  status: '',
  sortBy: 'timestamp',
  order: 'desc',
  offset: 0,
};
const satelliteNames: Record<string, string> = {
  '25544': 'International Space Station',
  '20580': 'Hubble Space Telescope',
  '48274': 'Tiangong Space Station',
  '25994': 'Terra Earth Observatory',
  '27386': 'Envisat',
};
const coordinate = (value: number, positive: string, negative: string) =>
  `${Math.abs(value).toFixed(2)}° ${value >= 0 ? positive : negative}`;

export default function App() {
  const [showReadme, setShowReadme] = useState(false);
  const [pane, setPane] = useState<'cockpit' | 'playback'>('cockpit');
  const [infoSide, setInfoSide] = useState<'left' | 'right'>('left');
  const fullStack = import.meta.env.VITE_FULL_STACK === '1';
  const recording = useRecordings(fullStack, !showReadme && pane === 'playback');
  function openPane(next: 'cockpit' | 'playback') {
    setShowReadme(false);
    setPane(next);
    window.scrollTo({ top: 0, behavior: 'instant' });
  }
  const cockpitScroll = useRef(0);
  function toggleReadme() {
    if (!showReadme) cockpitScroll.current = window.scrollY;
    setShowReadme(!showReadme);
  }
  useEffect(() => {
    window.scrollTo({ top: showReadme ? 0 : cockpitScroll.current, behavior: 'instant' });
  }, [showReadme]);
  const { frame: incoming, error: sceneError } = useScene();
  const [frozen, setFrozen] = useState<SceneFrame | null>(null);
  const frame = frozen || incoming;
  const [selected, setSelected] = useState('25544');
  const [selectedEntry, setSelectedEntry] = useState<Telemetry | null>(null);
  const [orbitRevision, setOrbitRevision] = useState(0);
  function selectSatellite(id: string, entry?: Telemetry) {
    setSelected(id);
    setSelectedEntry(entry || null);
  }
  function readingSaved(entry: Telemetry) {
    setSelectedEntry((current) => (current?.id === entry.id ? entry : current));
    setRevision((r) => r + 1);
  }

  const [mode, setMode] = useState<ViewMode>('3d');
  const [search, setSearch] = useState('');
  const [grid, setGrid] = useState(true),
    [tracks, setTracks] = useState(true),
    [follow, setFollow] = useState(false);
  const [track, setTrack] = useState<OrbitTrack | null>(null),
    [trackError, setTrackError] = useState('');
  const [query, setQuery] = useState<Query>(initialQuery),
    [revision, setRevision] = useState(0);
  const telemetry = useTelemetry(query, revision);
  const [adding, setAdding] = useState(false),
    [sampling, setSampling] = useState(false);
  const [deleting, setDeleting] = useState<Set<string>>(new Set());
  const [notice, setNotice] = useState(''),
    [actionError, setActionError] = useState('');
  const controller = useRef<ViewportController | null>(null);
  const selectedOrbit = frame?.satellites.find((s) => s.satelliteId === selected);
  const catalog = useMemo(
    () =>
      frame?.satellites.filter((s) =>
        `${s.name} ${s.satelliteId} ${satelliteNames[s.satelliteId] || ''}`
          .toLowerCase()
          .includes(search.toLowerCase()),
      ) || [],
    [frame, search],
  );
  const visible = useMemo(() => new Set(catalog.map((s) => s.satelliteId)), [catalog]);
  const options = useMemo(
    () => ({ mode, selected, grid, tracks, follow }),
    [mode, selected, grid, tracks, follow],
  );
  // Refresh the selected path at most every 30 seconds; scene polling remains 1 Hz.
  const trackBucket = frame ? Math.floor(Date.parse(frame.timestamp) / 30_000) : 0;
  const trackTime = useRef('');
  trackTime.current = frame?.timestamp || '';
  const hasOrbit = !!selectedOrbit;
  const manualOrbit = selectedOrbit?.source === 'manual_sgp4';
  useEffect(() => {
    const abort = new AbortController();
    setTrackError('');
    if (!hasOrbit || !tracks) {
      setTrack(null);
      return;
    }
    api
      .track(selected, trackTime.current, abort.signal, manualOrbit)
      .then((next) => {
        if (!abort.signal.aborted) setTrack(next);
      })
      .catch((error) => {
        if (!abort.signal.aborted) {
          setTrack(null);
          setTrackError(error.message);
        }
      });
    return () => abort.abort();
  }, [selected, hasOrbit, trackBucket, tracks, orbitRevision, manualOrbit]);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(''), 4500);
    return () => clearTimeout(timer);
  }, [notice]);
  useEffect(() => {
    if (
      !telemetry.loading &&
      !telemetry.error &&
      query.offset > 0 &&
      query.offset >= telemetry.total
    )
      setQuery((q) => ({ ...q, offset: Math.max(0, Math.floor((telemetry.total - 1) / 6) * 6) }));
  }, [telemetry.loading, telemetry.error, telemetry.total, query.offset]);
  async function remove(id: string) {
    setDeleting((previous) => new Set(previous).add(id));
    setActionError('');
    try {
      await api.delete(id);
      setSelectedEntry((current) => (current?.id === id ? null : current));
      setRevision((r) => r + 1);
      setNotice('Telemetry entry deleted.');
    } catch (error) {
      setActionError((error as Error).message);
    } finally {
      setDeleting((previous) => {
        const next = new Set(previous);
        next.delete(id);
        return next;
      });
    }
  }
  async function sample() {
    setSampling(true);
    setActionError('');
    try {
      await api.sample(selected, manualOrbit);
      setRevision((r) => r + 1);
      setQuery(initialQuery);
      setNotice('Predicted sample added. Health remains unknown.');
    } catch (error) {
      setActionError((error as Error).message);
    } finally {
      setSampling(false);
    }
  }
  const archive = frame?.clockMode === 'archive';
  const clock = frame ? new Date(frame.timestamp).toISOString() : null;
  const status = sceneError
    ? 'Connection interrupted'
    : !incoming
      ? 'Connecting'
      : incoming.feed.loading && !incoming.satellites.length
        ? 'Loading catalog'
        : 'Service connected';
  return (
    <div className="app-shell">
      <header className="app-header">
        <div className="header-main">
          <button
            className="brand"
            type="button"
            onClick={toggleReadme}
            aria-label={`Sat-Tel — ${showReadme ? 'Return to cockpit' : 'Open README'}`}
            aria-pressed={showReadme}
            aria-controls="readme-view"
            title={showReadme ? 'Return to cockpit' : 'Read project documentation'}
          >
            <span className="brand-mark">
              <span />
            </span>
            <strong>Sat-Tel</strong>
            <span className="brand-divider" />
            <span className="brand-caption">
              SATELLITE
              <br />
              TELEMETRY
            </span>
          </button>
          <nav className="header-actions" aria-label="Cockpit controls">
            <button
              className="header-action"
              onClick={toggleReadme}
              aria-pressed={showReadme}
              aria-controls="readme-view"
            >
              README <Icon name="chevron" />
            </button>
            <button
              className="header-action"
              aria-pressed={!showReadme && pane === 'cockpit'}
              aria-controls="cockpit-view"
              id="cockpit-tab"
              onClick={() => openPane('cockpit')}
            >
              COCKPIT
            </button>
            {fullStack && (
              <>
                <button
                  className="header-action"
                  aria-pressed={!showReadme && pane === 'playback'}
                  aria-controls="playback-view"
                  id="playback-tab"
                  onClick={() => openPane('playback')}
                >
                  WATCHME ▶
                </button>
                <button
                  className={`header-action record-action ${recording.active ? 'is-recording' : ''}`}
                  aria-label={recording.active ? 'Stop & save' : 'Record screen + mic'}
                  disabled={['stopping', 'processing'].includes(recording.capture.phase)}
                  onClick={() => (recording.active ? recording.stop() : recording.start())}
                >
                  {['selecting', 'connecting'].includes(recording.capture.phase)
                    ? 'CANCEL'
                    : recording.active
                      ? 'STOP'
                      : 'RECORD'}
                  <span aria-hidden="true">{recording.active ? '🔴' : '📷'}</span>
                </button>
              </>
            )}
            <button
              className="header-action"
              aria-label={`Move information panes to the ${infoSide === 'left' ? 'right' : 'left'}`}
              aria-pressed={infoSide === 'right'}
              onClick={() => setInfoSide(infoSide === 'left' ? 'right' : 'left')}
            >
              FLIP 🪞 {infoSide === 'left' ? '>' : '<'}
            </button>
          </nav>
        </div>
        <div className="header-right">
          {import.meta.env.VITE_FULL_STACK === '1' && (
            <nav className="backend-switch" aria-label="Telemetry backend">
              <a
                aria-current={!location.pathname.startsWith('/python') ? 'page' : undefined}
                href="/"
              >
                Rust
              </a>
              <a
                aria-current={location.pathname.startsWith('/python') ? 'page' : undefined}
                href="/python/"
              >
                Python
              </a>
            </nav>
          )}
          <span className={`connection ${sceneError ? 'disconnected' : ''}`}>
            <span className="status-dot" />
            {status}
          </span>
          <span className="environment-pill">{archive ? 'ARCHIVE DEMO' : 'MISSION CONSOLE'}</span>
        </div>
      </header>
      <main>
        {fullStack && recording.active && (
          <div className="recording-banner" role="status">
            <span className="status-dot" /> {recording.capture.phase.toUpperCase()} ·{' '}
            {(recording.capture.bytes / 1024).toFixed(0)} KB received
          </div>
        )}
        {fullStack && recording.capture.message && (
          <div
            className={recording.capture.phase === 'error' ? 'error-box' : 'capture-message'}
            role={recording.capture.phase === 'error' ? 'alert' : 'status'}
          >
            {recording.capture.message}
          </div>
        )}

        <div id="cockpit-view" aria-label="Cockpit" hidden={showReadme || pane !== 'cockpit'}>
          <div className="page-heading">
            <div className="eyebrow">GROUND OPERATIONS / OVERVIEW</div>
            <h1 className="overview-metrics">
              <span className="metric">
                <strong>{frame?.satellites.length ?? '—'}</strong>
                <span>TRACKED OBJECTS</span>
              </span>
              <span className="metric-divider" aria-hidden="true" />
              <span className="metric">
                <strong>
                  {incoming && !sceneError ? '1' : '—'}
                  <span className="metric-unit"> Hz</span>
                </strong>
                <span>POSITION UPDATES</span>
              </span>
            </h1>
          </div>
          {sceneError && (
            <div className="error-box" role="alert">
              {sceneError}{' '}
              {frame
                ? 'Showing the last received scene; reconnecting automatically.'
                : 'Reconnecting automatically.'}
            </div>
          )}
          {frame?.feed.lastError && (
            <div className="error-box" role="alert">
              Orbital catalog: {frame.feed.lastError}
            </div>
          )}
          {actionError && (
            <div className="error-box action-error" role="alert">
              {actionError}
              <button
                className="icon-button"
                aria-label="Dismiss error"
                onClick={() => setActionError('')}
              >
                <Icon name="close" />
              </button>
            </div>
          )}
          <section className="mission-panel" aria-label="Satellite orbit explorer">
            <div className="mission-heading">
              <div className="section-title">
                <span className="section-number">01</span>
                <h2>Orbital view</h2>
                <span className="subtle-label">EARTH</span>
              </div>
              <div className="view-switch" aria-label="View mode">
                <button aria-pressed={mode === '3d'} onClick={() => setMode('3d')}>
                  <Icon name="globe" />
                  3D globe
                </button>
                <button aria-pressed={mode === '2d'} onClick={() => setMode('2d')}>
                  <Icon name="map" />
                  2D ground track
                </button>
              </div>
            </div>
            <div className={`mission-grid info-${infoSide}`}>
              <div className="information-panels">
                <aside className="catalog-panel">
                  <div className="panel-label">
                    SATELLITE CATALOG <span>{frame?.satellites.length ?? 0}</span>
                  </div>
                  <label className="search-field catalog-search">
                    <Icon name="search" />
                    <input
                      aria-label="Search satellite catalog"
                      placeholder="Name or NORAD ID"
                      value={search}
                      onChange={(event) => setSearch(event.target.value)}
                    />
                  </label>
                  <div className="catalog-list">
                    {catalog.map((s) => (
                      <button
                        key={s.satelliteId}
                        className={`catalog-item ${selected === s.satelliteId ? 'is-selected' : ''}`}
                        aria-pressed={selected === s.satelliteId}
                        onClick={() => selectSatellite(s.satelliteId)}
                      >
                        <span className="catalog-symbol">
                          <Icon name="satellite" />
                        </span>
                        <span>
                          <strong>{s.name}</strong>
                          <small>
                            {s.source === 'manual_sgp4' ? 'ID' : 'NORAD'} {s.satelliteId}
                          </small>
                        </span>
                        <span className="catalog-dot" />
                      </button>
                    ))}
                    {!catalog.length && (
                      <p className="catalog-empty">
                        {frame?.feed.mode === 'off'
                          ? 'Orbital feed is disabled. You can still manage telemetry below.'
                          : search
                            ? 'No satellites match your search.'
                            : 'Waiting for orbital data…'}
                      </p>
                    )}
                  </div>
                  <div className="display-options">
                    <div className="panel-label">DISPLAY</div>
                    {[
                      ['Coordinate grid', grid, setGrid],
                      ['Predicted path', tracks, setTracks],
                      ['Follow selected', follow, setFollow],
                    ].map(([label, value, setter]) => (
                      <label className="toggle-row" key={String(label)}>
                        <span>{String(label)}</span>
                        <input
                          type="checkbox"
                          checked={Boolean(value)}
                          onChange={(event) =>
                            (setter as (value: boolean) => void)(event.target.checked)
                          }
                        />
                      </label>
                    ))}
                  </div>
                  <div className="catalog-footer">
                    <Icon name="signal" />
                    <span>
                      {archive
                        ? 'CelesTrak archive'
                        : frame?.feed.mode === 'off'
                          ? 'Manual telemetry'
                          : 'SGP4 orbital predictions'}
                      <small>
                        {archive ? '04 DEC 2026 · REPLAY' : 'Health status is not inferred'}
                      </small>
                    </span>
                  </div>
                </aside>
                <aside className="detail-panel">
                  <div className="panel-label">
                    SELECTED SATELLITE
                    <Icon name="target" />
                  </div>
                  <div className="detail-symbol">
                    <Icon name="satellite" />
                  </div>
                  <h3>{selectedOrbit?.name || selected || 'Select a satellite'}</h3>
                  <p className="satellite-description">
                    {satelliteNames[selected] ||
                      (manualOrbit
                        ? 'Manual SGP4 orbit'
                        : selectedOrbit
                          ? 'Catalog satellite'
                          : 'Manual telemetry')}
                  </p>
                  <span className="norad-tag">
                    {selectedOrbit && !manualOrbit ? 'NORAD' : 'ID'} {selected || '—'}
                  </span>
                  {selectedEntry?.source === 'manual' && (
                    <ManualReading
                      key={selectedEntry.id}
                      entry={selectedEntry}
                      onSaved={readingSaved}
                    />
                  )}
                  {selectedOrbit && (
                    <div className="detail-readings" aria-label="Predicted measurements">
                      <div>
                        <span>ALTITUDE</span>
                        <strong>
                          {selectedOrbit?.altitude.toFixed(2) ?? '—'}
                          <small>km</small>
                        </strong>
                      </div>
                      <div>
                        <span>VELOCITY</span>
                        <strong>
                          {selectedOrbit?.velocity.toFixed(3) ?? '—'}
                          <small>km/s</small>
                        </strong>
                      </div>
                    </div>
                  )}
                  {selectedOrbit && <p className="prediction-note">Current SGP4 prediction</p>}
                  <dl className="detail-coordinates">
                    <div>
                      <dt>Latitude</dt>
                      <dd>{selectedOrbit ? coordinate(selectedOrbit.latitude, 'N', 'S') : '—'}</dd>
                    </div>
                    <div>
                      <dt>Longitude</dt>
                      <dd>{selectedOrbit ? coordinate(selectedOrbit.longitude, 'E', 'W') : '—'}</dd>
                    </div>
                    <div>
                      <dt>Orbital period</dt>
                      <dd>
                        {track?.satelliteId === selected
                          ? `${track.periodMinutes.toFixed(1)} min`
                          : '—'}
                      </dd>
                    </div>
                  </dl>
                  {(manualOrbit || (selectedEntry?.source === 'manual' && !selectedOrbit)) && (
                    <OrbitEditor
                      key={selected}
                      id={selected}
                      exists={manualOrbit}
                      timestamp={frame?.timestamp || new Date().toISOString()}
                      onSaved={() => {
                        setFrozen(null);
                        setOrbitRevision((r) => r + 1);
                      }}
                    />
                  )}
                  {selectedOrbit?.stale && (
                    <p className="stale-note">Orbital elements are older than 3 days.</p>
                  )}
                  {trackError && (
                    <p className="stale-note" role="alert">
                      Path unavailable. {trackError}
                    </p>
                  )}
                  <button
                    className="button sample-button"
                    disabled={!selectedOrbit || sampling || !!frozen || !!sceneError}
                    onClick={sample}
                  >
                    {sampling ? <span className="spinner" /> : <Icon name="plus" />}Record predicted
                    sample
                  </button>
                  <p className="prediction-note">
                    Positions are calculated from orbital elements. Satellite health is unknown.
                  </p>
                </aside>
              </div>
              <div className="viewport-panel">
                <Viewport
                  active={!showReadme && pane === 'cockpit'}
                  frame={frame}
                  visible={visible}
                  options={options}
                  track={track}
                  controller={controller}
                  onPick={selectSatellite}
                />
                <div className="viewport-topline">
                  <span>
                    <span className={`status-dot ${frozen ? 'amber' : ''}`} />
                    {frozen ? 'PAUSED VIEW' : archive ? 'ARCHIVE REPLAY' : 'PREDICTED POSITION'}
                  </span>
                  <span className="mono">
                    {clock ? `${clock.slice(0, 10)} / ${clock.slice(11, 19)} UTC` : 'SYNCING CLOCK'}
                  </span>
                </div>
                {!frame?.satellites.length && incoming && (
                  <div className="scene-empty">
                    No orbital positions available.
                    <small>The telemetry log works independently of this view.</small>
                  </div>
                )}
                <div className="viewport-tools">
                  <button
                    className="icon-button"
                    aria-label="Zoom in"
                    onClick={() => controller.current?.zoom(0.8)}
                  >
                    <Icon name="plus" />
                  </button>
                  <button
                    className="icon-button"
                    aria-label="Zoom out"
                    onClick={() => controller.current?.zoom(1.25)}
                  >
                    <Icon name="minus" />
                  </button>
                  <span />
                  <button
                    className="icon-button"
                    aria-label="Focus selected satellite"
                    disabled={!selectedOrbit}
                    onClick={() => controller.current?.focus()}
                  >
                    <Icon name="target" />
                  </button>
                  <button
                    className="icon-button"
                    aria-label="Reset view"
                    onClick={() => {
                      setFollow(false);
                      controller.current?.reset();
                    }}
                  >
                    <Icon name="refresh" />
                  </button>
                </div>
                <div className="viewport-bottomline">
                  <div className="legend">
                    <span className="legend-dot" />
                    Satellite
                    <span className="legend-line" />
                    Selected path
                  </div>
                  <button
                    className="pause-button"
                    disabled={!incoming}
                    aria-label={frozen ? 'Resume view' : 'Pause view'}
                    onClick={() => setFrozen(frozen ? null : incoming)}
                  >
                    <Icon name={frozen ? 'play' : 'pause'} />
                    {frozen ? 'Resume' : 'Pause'}
                  </button>
                </div>
                <span className="viewport-hint">
                  {mode === '3d'
                    ? 'Drag to orbit · Scroll to zoom · Click to select'
                    : 'Drag to pan · Scroll to zoom · Click to select'}
                </span>
              </div>
            </div>
          </section>
          <TelemetryTable
            {...telemetry}
            query={query}
            setQuery={setQuery}
            selected={selected}
            onSelect={selectSatellite}
            onDelete={remove}
            deleting={deleting}
            onAdd={() => setAdding(true)}
            onRetry={() => setRevision((r) => r + 1)}
          />
        </div>
        {fullStack && (
          <section
            id="playback-view"
            aria-label="Playback"
            hidden={showReadme || pane !== 'playback'}
          >
            {!showReadme && pane === 'playback' && <Recordings session={recording} />}
          </section>
        )}
        <div id="readme-view" hidden={!showReadme}>
          {showReadme && (
            <Suspense
              fallback={
                <div className="documentation-loading" role="status">
                  <span className="spinner" />
                  Loading documentation…
                </div>
              }
            >
              <ReadmeView />
            </Suspense>
          )}
        </div>
        <footer className="page-footer">
          <span>
            <span className="tiny-orbit" />
            Sat-Tel / GROUND SOFTWARE DEMO
          </span>
          <span>Orbital data: CelesTrak · Map: Natural Earth</span>
        </footer>
      </main>
      {notice && (
        <div className="toast" role="status">
          <span className="status-dot" />
          {notice}
        </div>
      )}
      {adding && (
        <AddEntry
          satelliteId={selected}
          timestamp={frame?.timestamp}
          onClose={() => setAdding(false)}
          onSaved={(entry) => {
            selectSatellite(entry.satelliteId, entry);
            setAdding(false);
            setQuery(initialQuery);
            setRevision((r) => r + 1);
            setNotice('Telemetry entry added.');
          }}
        />
      )}
    </div>
  );
}
