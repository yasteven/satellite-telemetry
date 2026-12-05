import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import { api } from './api';
import { useScene, useTelemetry } from './hooks';
import type { OrbitTrack, Query, SceneFrame, ViewMode } from './types';
import { Viewport } from './components/Viewport';
import type { ViewportController } from './viewport/ViewportController';
import { AddEntry } from './components/AddEntry';
import { TelemetryTable } from './components/TelemetryTable';
import { Icon } from './components/Icon';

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
  useEffect(() => {
    const abort = new AbortController();
    setTrackError('');
    if (!hasOrbit || !tracks) {
      setTrack(null);
      return;
    }
    api
      .track(selected, trackTime.current, abort.signal)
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
  }, [selected, hasOrbit, trackBucket, tracks]);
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
      await api.sample(selected);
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
          <span className="brand-action">
            {showReadme ? 'COCKPIT' : 'README'} <Icon name="chevron" />
          </span>
        </button>
        <div className="header-right">
          <span className={`connection ${sceneError ? 'disconnected' : ''}`}>
            <span className="status-dot" />
            {status}
          </span>
          <span className="environment-pill">{archive ? 'ARCHIVE DEMO' : 'MISSION CONSOLE'}</span>
        </div>
      </header>
      <main>
        <div id="cockpit-view" hidden={showReadme}>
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
            <div className="mission-grid">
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
                      onClick={() => setSelected(s.satelliteId)}
                    >
                      <span className="catalog-symbol">
                        <Icon name="satellite" />
                      </span>
                      <span>
                        <strong>{s.name}</strong>
                        <small>NORAD {s.satelliteId}</small>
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
              <div className="viewport-panel">
                <Viewport
                  active={!showReadme}
                  frame={frame}
                  visible={visible}
                  options={options}
                  track={track}
                  controller={controller}
                  onPick={setSelected}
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
                    (selectedOrbit ? 'Catalog satellite' : 'No orbital data available')}
                </p>
                <span className="norad-tag">
                  {selectedOrbit ? 'NORAD' : 'ID'} {selected || '—'}
                </span>
                <div className="detail-readings">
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
          </section>
          <TelemetryTable
            {...telemetry}
            query={query}
            setQuery={setQuery}
            selected={selected}
            onSelect={setSelected}
            onDelete={remove}
            deleting={deleting}
            onAdd={() => setAdding(true)}
            onRetry={() => setRevision((r) => r + 1)}
          />
        </div>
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
          onSaved={() => {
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
