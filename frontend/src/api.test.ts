import { afterEach, describe, expect, it, vi } from 'vitest';
import { api, validateEntry } from './api';
const valid = {
  satelliteId: '25544',
  timestamp: '2026-12-04T20:00:00Z',
  altitude: 420,
  velocity: 7.66,
  status: 'maintenance',
};
afterEach(() => vi.unstubAllGlobals());
describe('form validation', () => {
  it('accepts custom status and a timestamp with an offset', () => {
    expect(validateEntry({ ...valid, timestamp: '2026-12-04T15:00:00-05:00' })).toBeNull();
  });
  it.each(['2026-02-30T00:00:00Z', '2026-12-04T20:00:00', '2026-12-04', '2026-12-04T24:00:00Z'])(
    'rejects invalid timestamp %s',
    (timestamp) => {
      expect(validateEntry({ ...valid, timestamp })).not.toBeNull();
    },
  );
  it.each([0, -1, Infinity, NaN])('rejects invalid measurement %s', (altitude) =>
    expect(validateEntry({ ...valid, altitude })).not.toBeNull(),
  );
  it('enforces UTF-8 byte limits and nonblank identifiers', () => {
    expect(validateEntry({ ...valid, satelliteId: ' ' })).not.toBeNull();
    expect(validateEntry({ ...valid, status: '界'.repeat(11) })).not.toBeNull();
  });
});
describe('API errors', () => {
  it('preserves an actionable server error', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        new Response(JSON.stringify({ error: { message: 'Store capacity reached' } }), {
          status: 409,
        }),
      ),
    );
    await expect(api.create(valid)).rejects.toThrow('Store capacity reached');
  });
  it('makes a network failure understandable', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
    await expect(api.scene()).rejects.toThrow('Cannot reach the telemetry service');
  });
});
