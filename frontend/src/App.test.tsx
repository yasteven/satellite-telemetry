import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import App from './App';

const mocks = vi.hoisted(() => ({
  start: vi.fn(),
  stop: vi.fn(),
  dispose: vi.fn(),
  construct: vi.fn(),
  viewportConstruct: vi.fn(),
  viewportDispose: vi.fn(),
  viewportActive: vi.fn(),
}));
vi.mock('./recording/Recorder', () => ({
  Recorder: class {
    update: (s: object) => void;
    constructor(update: (s: object) => void) {
      this.update = update;
      mocks.construct();
    }
    start = () => {
      mocks.start();
      this.update({ phase: 'recording', bytes: 1024, message: '' });
    };
    stop = () => {
      mocks.stop();
      this.update({ phase: 'saved', bytes: 1024, message: 'Recording saved.' });
    };
    dispose = mocks.dispose;
  },
}));
vi.mock('./hooks', () => ({
  useScene: () => ({
    error: '',
    frame: {
      timestamp: '2026-12-04T20:00:00Z',
      clockMode: 'archive',
      satellites: [],
      feed: { mode: 'demo', loading: false },
    },
  }),
  useTelemetry: () => ({ entries: [], total: 0, loading: false, error: '' }),
}));
// Keep the real Viewport component so a callback change cannot silently replace
// its renderer while this test only sees an unchanged wrapper element.
vi.mock('./viewport/ViewportController', () => ({
  ViewportController: class {
    canvas = document.createElement('canvas');
    constructor(private host: HTMLElement) {
      mocks.viewportConstruct();
    }
    async init() {
      this.host.append(this.canvas);
      return 'webgl2';
    }
    dispose() {
      mocks.viewportDispose();
      this.canvas.remove();
    }
    setActive = mocks.viewportActive;
    setOptions = vi.fn();
    setFrame = vi.fn();
    setTrack = vi.fn();
  },
}));
vi.mock('./components/ReadmeView', () => ({ default: () => <div>Project documentation</div> }));
afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});
it('switches virtual views without navigating or stopping capture, and flips both panes together', async () => {
  vi.stubEnv('VITE_FULL_STACK', '1');
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const initialUrl = window.location.href;
  const user = userEvent.setup();
  const { container } = render(<App />);
  await waitFor(() =>
    expect(screen.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgl2'),
  );
  const canvas = screen.getByTestId('viewport').querySelector('canvas');
  expect(canvas).not.toBeNull();
  const controls = screen.getByRole('navigation', { name: 'Cockpit controls' });
  const actions = within(controls).getAllByRole('button');
  expect(actions).toHaveLength(5);
  expect(actions[0]).toHaveAccessibleName('README');
  expect(actions[1]).toHaveAccessibleName('COCKPIT');
  expect(actions[2]).toHaveAccessibleName('WATCHME ▶');
  expect(actions[3]).toHaveAccessibleName('Record screen + mic');
  expect(actions[4]).toHaveAccessibleName('Move information panes to the right');
  for (const action of actions) {
    expect(action.parentElement).toBe(controls);
    expect(action).toHaveClass('header-action');
  }
  expect(controls.previousElementSibling).toHaveClass('brand');
  expect(controls.parentElement).toHaveClass('header-main');
  expect(screen.queryByRole('heading', { name: 'Recordings' })).not.toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Record screen + mic' }));
  expect(mocks.start).toHaveBeenCalledOnce();
  await user.click(screen.getByRole('button', { name: 'WATCHME ▶' }));
  expect(screen.getByRole('heading', { name: 'Recordings' })).toBeVisible();
  expect(mocks.viewportActive).toHaveBeenLastCalledWith(false);
  await user.click(within(controls).getByRole('button', { name: 'README' }));
  await screen.findByText('Project documentation');
  expect(actions[0]).toHaveAttribute('aria-pressed', 'true');
  expect(mocks.dispose).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: 'COCKPIT' }));
  expect(screen.getByTestId('viewport').querySelector('canvas')).toBe(canvas);
  expect(mocks.viewportActive).toHaveBeenLastCalledWith(true);
  expect(screen.queryByRole('heading', { name: 'Recordings' })).not.toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Move information panes to the right' }));
  expect(container.querySelector('.mission-grid')).toHaveClass('info-right');
  const panes = container.querySelector('.information-panels')!;
  expect(panes.querySelector('.catalog-panel')).not.toBeNull();
  expect(panes.querySelector('.detail-panel')).not.toBeNull();
  await user.click(screen.getByRole('button', { name: 'Stop & save' }));
  expect(mocks.stop).toHaveBeenCalledOnce();
  expect(mocks.construct).toHaveBeenCalledOnce();
  expect(window.location.href).toBe(initialUrl);
  await waitFor(() => expect(within(container).getByText('Recording saved.')).toBeVisible());
  expect(mocks.viewportConstruct).toHaveBeenCalledOnce();
  expect(mocks.viewportDispose).not.toHaveBeenCalled();
  expect(screen.getByTestId('viewport').querySelector('canvas')).toBe(canvas);
});
