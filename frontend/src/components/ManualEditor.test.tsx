import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import { api } from '../api';
import { ManualReading, OrbitEditor } from './ManualEditor';
const entry = {
  id: 'one',
  satelliteId: '22334',
  timestamp: '2026-12-04T20:00:00Z',
  altitude: 666,
  velocity: 10,
  status: 'unknown',
  source: 'manual',
};
afterEach(() => vi.restoreAllMocks());
it('shows saved manual measurements and edits the same reading with validation', async () => {
  const update = vi.spyOn(api, 'update').mockResolvedValue({ ...entry, altitude: 700 });
  const saved = vi.fn();
  const user = userEvent.setup();
  render(<ManualReading entry={entry} onSaved={saved} />);
  expect(screen.getByText('666.00')).toBeVisible();
  expect(screen.getByText('10.000')).toBeVisible();
  await user.click(screen.getByRole('button', { name: 'Edit reading' }));
  fireEvent.change(screen.getByLabelText('Altitude (km)'), { target: { value: '-1' } });
  await user.click(screen.getByRole('button', { name: 'Save reading' }));
  expect(update).not.toHaveBeenCalled();
  expect(screen.getByRole('alert')).toHaveTextContent('Altitude must be greater than zero');
  fireEvent.change(screen.getByLabelText('Altitude (km)'), { target: { value: '700' } });
  await user.click(screen.getByRole('button', { name: 'Save reading' }));
  await waitFor(() => expect(saved).toHaveBeenCalledWith({ ...entry, altitude: 700 }));
  expect(update).toHaveBeenCalledWith('one', {
    satelliteId: '22334',
    timestamp: entry.timestamp,
    altitude: 700,
    velocity: 10,
    status: 'unknown',
  });
});
it('requires explicitly saving a preset before it changes orbital data', async () => {
  const save = vi.spyOn(api, 'saveOrbit').mockResolvedValue({} as never);
  const user = userEvent.setup();
  render(<OrbitEditor id="22334" exists={false} timestamp={entry.timestamp} onSaved={() => {}} />);
  await user.click(screen.getByText('Set orbital elements'));
  expect(screen.getByLabelText('Mean motion (rev/day)')).toHaveValue(null);
  await user.click(screen.getByRole('button', { name: 'Use LEO starting preset' }));
  expect(save).not.toHaveBeenCalled();
  expect(screen.getByLabelText('Mean motion (rev/day)')).toHaveValue(15.5);
  await user.click(screen.getByRole('button', { name: 'Save orbit' }));
  await waitFor(() =>
    expect(save).toHaveBeenCalledWith(
      '22334',
      expect.objectContaining({ meanMotion: 15.5, epoch: '2026-12-04T20:00:00.000Z' }),
    ),
  );
});
