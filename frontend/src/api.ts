import type { ManualOrbit, NewTelemetry, OrbitTrack, Query, SceneFrame, Telemetry } from './types';
import { PAGE_SIZE } from './types';

async function response(path: string, init: RequestInit = {}): Promise<Response> {
  const signal = init.signal
    ? AbortSignal.any([init.signal, AbortSignal.timeout(10_000)])
    : AbortSignal.timeout(10_000);
  let result: Response;
  try {
    result = await fetch(
      `${window.location.pathname.startsWith('/python/') ? '/python' : ''}${path}`,
      { ...init, signal },
    );
  } catch (error) {
    if (init.signal?.aborted) throw error;
    throw new Error('Cannot reach the telemetry service. Check the connection and try again.');
  }
  if (!result.ok) {
    const body = await result.json().catch(() => null);
    throw new Error(body?.error?.message || `Request failed (${result.status}).`);
  }
  return result;
}

export const api = {
  update: (id: string, entry: NewTelemetry): Promise<Telemetry> =>
    response(`/telemetry/${encodeURIComponent(id)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(entry),
    }).then((r) => r.json()),
  manualOrbit: (id: string, signal?: AbortSignal): Promise<ManualOrbit> =>
    response(`/manual-orbits/${encodeURIComponent(id)}`, { signal }).then((r) => r.json()),
  saveOrbit: (id: string, orbit: ManualOrbit): Promise<ManualOrbit> =>
    response(`/manual-orbits/${encodeURIComponent(id)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(orbit),
    }).then((r) => r.json()),
  scene: (signal?: AbortSignal): Promise<SceneFrame> =>
    response('/scene', { signal }).then((r) => r.json()),
  async telemetry(
    query: Query,
    signal?: AbortSignal,
  ): Promise<{ entries: Telemetry[]; total: number }> {
    const params = new URLSearchParams({
      limit: String(PAGE_SIZE),
      offset: String(query.offset),
      sortBy: query.sortBy,
      order: query.order,
    });
    if (query.satelliteId.trim()) params.set('satelliteId', query.satelliteId.trim());
    if (query.status) params.set('status', query.status);
    const res = await response(`/telemetry?${params}`, { signal });
    return { entries: await res.json(), total: Number(res.headers.get('x-total-count') || 0) };
  },
  create: (entry: NewTelemetry): Promise<Telemetry> =>
    response('/telemetry', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(entry),
    }).then((r) => r.json()),
  delete: (id: string) => response(`/telemetry/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  sample: (id: string, manual = false): Promise<Telemetry> =>
    response(`/${manual ? 'manual-orbits' : 'satellites'}/${encodeURIComponent(id)}/sample`, {
      method: 'POST',
    }).then((r) => r.json()),
  track: (
    id: string,
    timestamp: string,
    signal?: AbortSignal,
    manual = false,
  ): Promise<OrbitTrack> =>
    response(
      `/${manual ? 'manual-orbits' : 'satellites'}/${encodeURIComponent(id)}/track?${new URLSearchParams({ timestamp })}`,
      {
        signal,
      },
    ).then((r) => r.json()),
};

export function validateEntry(entry: NewTelemetry): string | null {
  for (const [label, value, max] of [
    ['Satellite ID', entry.satelliteId, 64],
    ['Health status', entry.status, 32],
  ] as const) {
    if (
      !value.trim() ||
      new TextEncoder().encode(value.trim()).length > max ||
      /[\x00-\x1f\x7f]/.test(value)
    )
      return `${label} must contain 1–${max} bytes without control characters.`;
  }
  const parts =
    /^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)(?:\.\d+)?(?:Z|([+-])(\d\d):(\d\d))$/.exec(
      entry.timestamp,
    );
  if (!parts || !Number.isFinite(Date.parse(entry.timestamp)))
    return 'Enter a valid timestamp with a timezone.';
  const [, year, month, day, hour, minute, second, , offsetHour, offsetMinute] = parts;
  const daysInMonth = new Date(Date.UTC(Number(year), Number(month), 0)).getUTCDate();
  if (
    +month < 1 ||
    +month > 12 ||
    +day < 1 ||
    +day > daysInMonth ||
    +hour > 23 ||
    +minute > 59 ||
    +second > 59 ||
    +(offsetHour || 0) > 23 ||
    +(offsetMinute || 0) > 59
  )
    return 'Enter a valid calendar date and time.';
  if (!Number.isFinite(entry.altitude) || entry.altitude <= 0)
    return 'Altitude must be greater than zero.';
  if (!Number.isFinite(entry.velocity) || entry.velocity <= 0)
    return 'Velocity must be greater than zero.';
  return null;
}
