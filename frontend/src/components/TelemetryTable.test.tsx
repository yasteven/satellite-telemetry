import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import { TelemetryTable } from './TelemetryTable';
import type { Query } from '../types';
it('selects a row, changes numeric sort, and uses total count for paging', async () => {
  const user = userEvent.setup();
  const select = vi.fn(),
    setQuery = vi.fn();
  const query: Query = {
    satelliteId: '',
    status: '',
    sortBy: 'timestamp',
    order: 'desc',
    offset: 0,
  };
  render(
    <TelemetryTable
      entries={[
        {
          id: 'one',
          satelliteId: '25544',
          timestamp: '2026-12-04T20:00:00Z',
          altitude: 420,
          velocity: 7.66,
          status: 'unknown',
          source: 'manual',
        },
      ]}
      total={8}
      query={query}
      setQuery={setQuery}
      loading={false}
      error=""
      selected=""
      onSelect={select}
      onDelete={() => {}}
      deleting={new Set()}
      onAdd={() => {}}
      onRetry={() => {}}
    />,
  );
  await user.click(screen.getByRole('button', { name: 'Select satellite 25544' }));
  expect(select).toHaveBeenCalledWith(
    '25544',
    expect.objectContaining({ id: 'one', altitude: 420 }),
  );
  await user.click(screen.getByRole('button', { name: 'Altitude' }));
  expect(setQuery).toHaveBeenLastCalledWith({ ...query, sortBy: 'altitude' });
  await user.click(screen.getByRole('button', { name: 'Next page' }));
  expect(setQuery).toHaveBeenLastCalledWith({ ...query, offset: 6 });
  expect(screen.getByRole('button', { name: 'Previous page' })).toBeDisabled();
});
