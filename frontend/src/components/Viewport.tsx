import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import type { ViewportController, ViewOptions } from '../viewport/ViewportController';
import type { OrbitTrack, SceneFrame } from '../types';

interface Props {
  active: boolean;
  frame: SceneFrame | null;
  visible: Set<string>;
  options: ViewOptions;
  track: OrbitTrack | null;
  onPick: (id: string) => void;
  controller: RefObject<ViewportController | null>;
}

export function Viewport({ active, frame, visible, options, track, onPick, controller }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const [backend, setBackend] = useState('loading');
  const [error, setError] = useState('');
  const pick = useRef(onPick);
  useLayoutEffect(() => {
    pick.current = onPick;
  }, [onPick]);
  useEffect(() => {
    let active = true;
    let viewport: ViewportController | null = null;
    // Load the renderer separately so the table and forms can start first.
    import('../viewport/ViewportController')
      .then(async ({ ViewportController }) => {
        if (!active) return;
        // Selection handlers can change on every scene/recording update. Keep
        // the renderer and cameras for this mount, and call the latest handler.
        viewport = new ViewportController(
          host.current!,
          (id) => pick.current(id),
          (message) => {
            if (active) setError(message);
          },
        );
        controller.current = viewport;
        const value = await viewport.init();
        if (active) setBackend(value);
      })
      .catch(() => {
        if (active)
          setError(
            'The map could not start on this browser. Your telemetry table is still available.',
          );
      });
    return () => {
      active = false;
      controller.current = null;
      viewport?.dispose();
    };
  }, [controller]);
  useEffect(() => {
    controller.current?.setActive(active);
  }, [controller, active, backend]);
  useEffect(() => {
    controller.current?.setOptions(options);
  }, [controller, options, backend]);
  useEffect(() => {
    if (frame) controller.current?.setFrame(frame, visible);
  }, [controller, frame, visible, backend]);
  useEffect(() => {
    controller.current?.setTrack(track);
  }, [controller, track, backend]);
  return (
    <>
      <div
        className="canvas-host"
        ref={host}
        data-testid="viewport"
        data-renderer={backend}
        data-view={options.mode}
      />
      {(error || backend === 'loading') && (
        <div className="viewport-message" role={error ? 'alert' : 'status'}>
          {!error && <span className="spinner" />}
          <p>{error || 'Preparing your view of Earth…'}</p>
        </div>
      )}
    </>
  );
}
