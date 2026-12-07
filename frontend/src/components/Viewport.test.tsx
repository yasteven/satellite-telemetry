import { StrictMode, createRef } from 'react';
import { act, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { Viewport } from './Viewport';
import type { ViewOptions, ViewportController } from '../viewport/ViewportController';
import type { SceneFrame } from '../types';

// Exercise the real React lifecycle. Only the GPU boundary is replaced because
// jsdom has no graphics context; removing/recreating its canvas remains observable.
const gpu = vi.hoisted(() => ({
  construct: vi.fn(),
  dispose: vi.fn(),
  ready: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
  setActive: vi.fn(),
  setOptions: vi.fn(),
  setFrame: vi.fn(),
  setTrack: vi.fn(),
}));
vi.mock('../viewport/ViewportController', () => ({
  ViewportController: class {
    canvas = document.createElement('canvas');
    disposed = false;
    constructor(
      private host: HTMLElement,
      onPick: (id: string) => void,
    ) {
      gpu.construct(host, onPick);
    }
    async init() {
      await gpu.ready();
      if (!this.disposed) this.host.append(this.canvas);
      return 'webgl2';
    }
    dispose() {
      this.disposed = true;
      this.canvas.remove();
      gpu.dispose();
    }
    setActive = gpu.setActive;
    setOptions = gpu.setOptions;
    setFrame = gpu.setFrame;
    setTrack = gpu.setTrack;
  },
}));

const options: ViewOptions = {
  mode: '3d',
  selected: '25544',
  grid: true,
  tracks: true,
  follow: false,
};
const frame: SceneFrame = {
  timestamp: '2026-12-04T20:00:00Z',
  origin: 'Earth',
  referenceFrame: 'TEME',
  earthFixedFrame: 'ITRF',
  clockMode: 'archive',
  positionUnit: 'km',
  velocityUnit: 'km/s',
  earthEquatorialRadiusKm: 6378.137,
  earthPolarRadiusKm: 6356.752314245,
  satellites: [],
  feed: {
    mode: 'demo',
    group: null,
    loading: false,
    lastAttempt: null,
    lastSuccess: null,
    lastError: null,
    catalogCount: 0,
    unavailablePredictions: 0,
  },
};
afterEach(() => {
  vi.clearAllMocks();
  gpu.ready.mockResolvedValue(undefined);
});

it('keeps the same renderer across refreshes and uses the latest selection callback', async () => {
  const controller = createRef<ViewportController>();
  let onPick = vi.fn();
  const firstPick = onPick;
  const props = {
    active: true,
    frame,
    options,
    visible: new Set<string>(),
    track: null,
    controller,
  };
  const view = render(<Viewport {...props} onPick={onPick} />);
  await waitFor(() =>
    expect(screen.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgl2'),
  );
  const instance = controller.current;
  const canvas = screen.getByTestId('viewport').querySelector('canvas');
  expect(canvas).not.toBeNull();
  for (let second = 1; second <= 6; second++) {
    onPick = vi.fn();
    const nextFrame = { ...frame, timestamp: `2026-12-04T20:00:0${second}Z` };
    const nextOptions = { ...options, selected: String(10000 + second) };
    view.rerender(<Viewport {...props} frame={nextFrame} options={nextOptions} onPick={onPick} />);
    await waitFor(() => expect(gpu.setFrame).toHaveBeenLastCalledWith(nextFrame, props.visible));
    expect(gpu.setOptions).toHaveBeenLastCalledWith(nextOptions);
    expect(gpu.construct).toHaveBeenCalledOnce();
    expect(gpu.dispose).not.toHaveBeenCalled();
    expect(controller.current).toBe(instance);
    expect(screen.getByTestId('viewport').querySelector('canvas')).toBe(canvas);
  }
  act(() => gpu.construct.mock.calls[0][1]('20580'));
  expect(onPick).toHaveBeenCalledExactlyOnceWith('20580');
  expect(firstPick).not.toHaveBeenCalled();
  view.unmount();
  expect(gpu.dispose).toHaveBeenCalledOnce();
  expect(controller.current).toBeNull();
  expect(canvas?.isConnected).toBe(false);
});

it('retains its canvas when hidden and switching between globe and ground track', async () => {
  const controller = createRef<ViewportController>();
  const props = { frame, options, visible: new Set<string>(), track: null, controller };
  const view = render(<Viewport {...props} active onPick={() => {}} />);
  await waitFor(() =>
    expect(screen.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgl2'),
  );
  const instance = controller.current;
  const canvas = screen.getByTestId('viewport').querySelector('canvas');
  for (const active of [false, true, false, true]) {
    const nextOptions = { ...options, mode: active ? ('2d' as const) : ('3d' as const) };
    view.rerender(<Viewport {...props} options={nextOptions} active={active} onPick={() => {}} />);
    expect(gpu.setActive).toHaveBeenLastCalledWith(active);
    expect(gpu.setOptions).toHaveBeenLastCalledWith(nextOptions);
    expect(controller.current).toBe(instance);
    expect(screen.getByTestId('viewport').querySelector('canvas')).toBe(canvas);
    expect(gpu.construct).toHaveBeenCalledOnce();
    expect(gpu.dispose).not.toHaveBeenCalled();
  }
});

it('applies the latest frame and hidden state when asynchronous initialization finishes', async () => {
  let finish!: () => void;
  gpu.ready.mockImplementation(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  const controller = createRef<ViewportController>();
  const props = { frame, options, visible: new Set<string>(), track: null, controller };
  const view = render(<Viewport {...props} active onPick={() => {}} />);
  await waitFor(() => expect(gpu.construct).toHaveBeenCalledOnce());
  const nextFrame = { ...frame, timestamp: '2026-12-04T20:01:00Z' };
  view.rerender(<Viewport {...props} frame={nextFrame} active={false} onPick={() => {}} />);
  await act(async () => {
    finish();
  });
  expect(screen.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgl2');
  expect(gpu.construct).toHaveBeenCalledOnce();
  expect(gpu.dispose).not.toHaveBeenCalled();
  expect(gpu.setFrame).toHaveBeenLastCalledWith(nextFrame, props.visible);
  expect(gpu.setActive).toHaveBeenLastCalledWith(false);
});

it('does not resurrect a canvas when unmounted during initialization', async () => {
  let finish!: () => void;
  gpu.ready.mockImplementation(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  const controller = createRef<ViewportController>();
  const view = render(
    <StrictMode>
      <Viewport
        active
        frame={frame}
        options={options}
        visible={new Set()}
        track={null}
        controller={controller}
        onPick={() => {}}
      />
    </StrictMode>,
  );
  await waitFor(() => expect(gpu.construct).toHaveBeenCalledOnce());
  const host = screen.getByTestId('viewport');
  view.unmount();
  await act(async () => {
    finish();
  });
  expect(gpu.dispose).toHaveBeenCalledOnce();
  expect(controller.current).toBeNull();
  expect(host.querySelector('canvas')).toBeNull();
});
