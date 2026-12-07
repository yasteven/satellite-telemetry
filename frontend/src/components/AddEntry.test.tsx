import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import { AddEntry } from './AddEntry';
import { api } from '../api';
afterEach(() => vi.restoreAllMocks());
it('blocks invalid measurements, retains the form after an API error, and retries', async () => {
  const create = vi
    .spyOn(api, 'create')
    .mockRejectedValueOnce(new Error('Service unavailable'))
    .mockResolvedValueOnce({} as never);
  const saved = vi.fn();
  const user = userEvent.setup();
  render(
    <AddEntry
      satelliteId="25544"
      timestamp="2026-12-04T20:00:00Z"
      onClose={() => {}}
      onSaved={saved}
    />,
  );
  expect(screen.getByLabelText('Altitude (km)')).toHaveValue(null);
  expect(screen.getByLabelText('Velocity (km/s)')).toHaveValue(null);
  expect(screen.getByLabelText('Altitude (km)')).not.toHaveAttribute('placeholder');
  await user.click(screen.getByRole('button', { name: 'Save entry' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('Altitude must be greater than zero');
  expect(create).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText(/Altitude/), { target: { value: '420' } });
  fireEvent.change(screen.getByLabelText(/Velocity/), { target: { value: '7.66' } });
  await user.click(screen.getByRole('button', { name: 'Save entry' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('Service unavailable');
  expect(screen.getByLabelText(/Altitude/)).toHaveValue(420);
  await user.click(screen.getByRole('button', { name: 'Save entry' }));
  await waitFor(() => expect(saved).toHaveBeenCalledOnce());
  expect(create).toHaveBeenLastCalledWith({
    satelliteId: '25544',
    timestamp: '2026-12-04T20:00:00Z',
    altitude: 420,
    velocity: 7.66,
    status: 'unknown',
  });
});
