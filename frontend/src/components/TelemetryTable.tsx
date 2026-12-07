import type { Query, SortBy, Telemetry } from '../types';
import { PAGE_SIZE } from '../types';
import { Icon } from './Icon';

export function Health({ status }: { status: string }) {
  const tone = ['healthy', 'warning', 'critical'].includes(status.toLowerCase())
    ? status.toLowerCase()
    : 'unknown';
  return (
    <span className={`health ${tone}`}>
      <span />
      {status}
    </span>
  );
}
export function TelemetryTable({
  entries,
  total,
  query,
  setQuery,
  loading,
  error,
  selected,
  onSelect,
  onDelete,
  deleting,
  onAdd,
  onRetry,
  fetchMs,
}: {
  fetchMs?: number | null;
  entries: Telemetry[];
  total: number;
  query: Query;
  setQuery: (query: Query) => void;
  loading: boolean;
  error: string;
  selected: string;
  onSelect: (id: string, entry?: Telemetry) => void;
  onDelete: (id: string) => void;
  deleting: Set<string>;
  onAdd: () => void;
  onRetry: () => void;
}) {
  function sort(sortBy: SortBy) {
    setQuery({
      ...query,
      sortBy,
      order: query.sortBy === sortBy && query.order === 'desc' ? 'asc' : 'desc',
      offset: 0,
    });
  }
  const date = (timestamp: string) =>
    new Date(timestamp).toISOString().replace('T', ' ').slice(0, 19);
  const sortHead = (key: SortBy, label: string) => (
    <th
      scope="col"
      aria-sort={
        query.sortBy === key ? (query.order === 'asc' ? 'ascending' : 'descending') : 'none'
      }
    >
      <button onClick={() => sort(key)}>
        {label}
        <Icon name="sort" className={query.sortBy === key ? 'active-sort' : ''} />
      </button>
    </th>
  );
  return (
    <section className="journal" aria-labelledby="journal-title">
      <div className="journal-heading">
        <div className="section-title">
          <span className="section-number">02</span>
          <h2 id="journal-title">Telemetry log</h2>
          <span className="count-pill">{total}</span>
        </div>
        <div className="journal-actions">
          <button className="button" disabled={loading} onClick={onRetry}>
            Refresh telemetry
          </button>
          <button className="button primary" onClick={onAdd}>
            <Icon name="plus" />
            Add entry
          </button>
        </div>
      </div>
      <div className="table-filters">
        <label className="search-field">
          <Icon name="search" />
          <input
            aria-label="Filter telemetry by satellite ID"
            placeholder="Filter by satellite ID"
            value={query.satelliteId}
            onChange={(e) => setQuery({ ...query, satelliteId: e.target.value, offset: 0 })}
          />
        </label>
        <label className="status-filter">
          <span>Health</span>
          <input
            aria-label="Filter telemetry by health status"
            list="filter-statuses"
            placeholder="All statuses"
            value={query.status}
            onChange={(e) => setQuery({ ...query, status: e.target.value, offset: 0 })}
          />
          <datalist id="filter-statuses">
            <option value="healthy" />
            <option value="warning" />
            <option value="critical" />
            <option value="unknown" />
          </datalist>
        </label>
        {(query.satelliteId || query.status) && (
          <button
            className="text-button"
            onClick={() => setQuery({ ...query, satelliteId: '', status: '', offset: 0 })}
          >
            Clear filters
          </button>
        )}
        <span className="table-note">Altitude in km · Velocity in km/s</span>
      </div>
      {error && (
        <div className="inline-error" role="alert">
          {error}
          <button className="text-button" onClick={onRetry}>
            Retry
          </button>
        </div>
      )}
      <div className="table-scroll" aria-busy={loading}>
        <table>
          <thead>
            <tr>
              <th scope="col">Satellite ID</th>
              {sortHead('timestamp', 'Timestamp · UTC')}
              {sortHead('altitude', 'Altitude')}
              {sortHead('velocity', 'Velocity')}
              <th scope="col">Health status</th>
              <th scope="col">Source</th>
              <th scope="col">
                <span className="sr-only">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {entries.map((entry) => (
              <tr key={entry.id} className={entry.satelliteId === selected ? 'selected-row' : ''}>
                <td>
                  <button
                    className="satellite-link"
                    aria-label={`Select satellite ${entry.satelliteId}`}
                    onClick={() => onSelect(entry.satelliteId, entry)}
                  >
                    <Icon name="satellite" />
                    <span>
                      {entry.satelliteId}
                      <small>{entry.orbit?.name || 'Manual entry'}</small>
                    </span>
                  </button>
                </td>
                <td className="mono timestamp-cell">{date(entry.timestamp)}</td>
                <td className="mono">{entry.altitude.toFixed(2)}</td>
                <td className="mono">{entry.velocity.toFixed(3)}</td>
                <td>
                  <Health status={entry.status} />
                </td>
                <td>
                  <span className="source-tag">
                    {entry.source === 'manual'
                      ? 'Manual'
                      : entry.source === 'demo_sgp4'
                        ? 'Archive prediction'
                        : 'Orbit prediction'}
                  </span>
                </td>
                <td>
                  <button
                    className="icon-button delete-button"
                    aria-label={`Delete entry for ${entry.satelliteId}`}
                    disabled={deleting.has(entry.id)}
                    onClick={() => onDelete(entry.id)}
                  >
                    {deleting.has(entry.id) ? <span className="spinner" /> : <Icon name="trash" />}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {loading && (
          <div className="table-loading" role="status">
            <span className="spinner" />
            Loading telemetry…
          </div>
        )}
        {!loading && !entries.length && (
          <div className="empty-table">
            <Icon name="list" />
            <h3>
              {query.satelliteId || query.status
                ? 'No matching entries'
                : 'Your telemetry log is clear'}
            </h3>
            <p>
              {query.satelliteId || query.status
                ? 'Try another satellite ID or health status.'
                : 'Add a reading or record a predicted satellite sample.'}
            </p>
          </div>
        )}
      </div>
      <div className="table-footer">
        <span>
          {total
            ? `${query.offset + 1}–${Math.min(query.offset + entries.length, total)} of ${total} entries`
            : '0 entries'}
          <span className="footer-note">
            {' '}
            · Stored for this server session{fetchMs != null && ` · Fetch ${fetchMs.toFixed(0)} ms`}
          </span>
        </span>
        <div className="pagination">
          <button
            className="icon-button"
            aria-label="First page"
            disabled={loading || query.offset === 0}
            onClick={() => setQuery({ ...query, offset: 0 })}
          >
            «
          </button>
          <form
            className="page-jump"
            onSubmit={(event) => {
              event.preventDefault();
              const page = Number(new FormData(event.currentTarget).get('page'));
              if (Number.isInteger(page) && page > 0)
                setQuery({
                  ...query,
                  offset:
                    (Math.min(page, Math.max(1, Math.ceil(total / PAGE_SIZE))) - 1) * PAGE_SIZE,
                });
            }}
          >
            <input
              key={query.offset}
              name="page"
              type="number"
              min="1"
              max={Math.max(1, Math.ceil(total / PAGE_SIZE))}
              aria-label="Go to page"
              defaultValue={Math.floor(query.offset / PAGE_SIZE) + 1}
            />
            <button className="icon-button" disabled={loading}>
              Go
            </button>
          </form>
          <button
            className="icon-button"
            aria-label="Previous page"
            disabled={loading || query.offset === 0}
            onClick={() => setQuery({ ...query, offset: Math.max(0, query.offset - PAGE_SIZE) })}
          >
            <Icon name="chevron" className="rotate-180" />
          </button>
          <span>
            {Math.floor(query.offset / PAGE_SIZE) + 1} / {Math.max(1, Math.ceil(total / PAGE_SIZE))}
          </span>
          <button
            className="icon-button"
            aria-label="Next page"
            disabled={loading || query.offset + PAGE_SIZE >= total}
            onClick={() => setQuery({ ...query, offset: query.offset + PAGE_SIZE })}
          >
            <Icon name="chevron" />
          </button>
          <button
            className="icon-button"
            aria-label="Last page"
            disabled={loading || query.offset + PAGE_SIZE >= total}
            onClick={() =>
              setQuery({
                ...query,
                offset: Math.max(0, Math.ceil(total / PAGE_SIZE) - 1) * PAGE_SIZE,
              })
            }
          >
            »
          </button>
        </div>
      </div>
    </section>
  );
}
