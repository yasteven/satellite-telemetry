import { useEffect, useState } from 'react';
import { api } from './api';
import type { Query, SceneFrame, Telemetry } from './types';

export function useScene() {
  const [frame, setFrame] = useState<SceneFrame | null>(null);
  const [error, setError] = useState('');
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const next = await api.scene(controller.signal);
        if (!controller.signal.aborted) {
          setFrame(next);
          setError('');
        }
      } catch (e) {
        if (!controller.signal.aborted) setError((e as Error).message);
      }
      // Schedule after completion, so a slow request never creates overlapping work.
      if (!controller.signal.aborted) timer = setTimeout(poll, document.hidden ? 5000 : 1000);
    }
    void poll();
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, []);
  return { frame, error };
}

export function useTelemetry(query: Query, revision: number) {
  const [data, setData] = useState<{ entries: Telemetry[]; total: number }>({
    entries: [],
    total: 0,
  });
  const [loading, setLoading] = useState(true);
  const [fetchMs, setFetchMs] = useState<number | null>(null);
  const [error, setError] = useState('');
  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    const started = performance.now();
    setError('');
    api
      .telemetry(query, controller.signal)
      .then((result) => {
        if (!controller.signal.aborted) {
          setData(result);
          setFetchMs(performance.now() - started);
        }
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError((e as Error).message);
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [query.satelliteId, query.status, query.sortBy, query.order, query.offset, revision]);
  return { ...data, loading, error, fetchMs };
}
