import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Recorder, type CaptureState } from './Recorder';

class FakeSocket {
  static OPEN = 1;
  static latest: FakeSocket;
  readyState = 0;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  send = vi.fn();
  close = vi.fn();
  constructor() {
    FakeSocket.latest = this;
  }
  open() {
    this.readyState = 1;
    this.onopen?.();
  }
  message(data: object) {
    this.onmessage?.({ data: JSON.stringify(data) });
  }
}
class FakeMedia {
  static latest: FakeMedia;
  static isTypeSupported = () => true;
  state = 'inactive';
  ondataavailable: ((event: { data: Blob }) => void) | null = null;
  onstop: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor() {
    FakeMedia.latest = this;
  }
  start = vi.fn(() => {
    this.state = 'recording';
  });
  stop = vi.fn(() => {
    this.state = 'inactive';
    this.ondataavailable?.({ data: new Blob(['final']) });
    this.onstop?.();
  });
}
const track = () => ({ onended: null, stop: vi.fn() });
let video: ReturnType<typeof track>, audio: ReturnType<typeof track>;
let capture: Recorder;
let update: ReturnType<typeof vi.fn<(state: CaptureState) => void>>,
  saved: ReturnType<typeof vi.fn<() => void>>;
beforeEach(() => {
  video = track();
  audio = track();
  update = vi.fn();
  saved = vi.fn();
  vi.stubGlobal('WebSocket', FakeSocket);
  vi.stubGlobal('MediaRecorder', FakeMedia);
  vi.stubGlobal(
    'MediaStream',
    class {
      constructor(public tracks: unknown[]) {}
    },
  );
  Object.defineProperty(navigator, 'mediaDevices', {
    configurable: true,
    value: {
      getDisplayMedia: vi
        .fn()
        .mockResolvedValue({ getTracks: () => [video], getVideoTracks: () => [video] }),
      getUserMedia: vi
        .fn()
        .mockResolvedValue({ getTracks: () => [audio], getAudioTracks: () => [audio] }),
    },
  });
  capture = new Recorder(update, saved);
});
afterEach(() => {
  capture.dispose();
  vi.unstubAllGlobals();
});

it('streams chunks immediately and sends the last chunk before stop', async () => {
  await capture.start('Session');
  // Regression: omitting selfBrowserSurface hid Sat-Tel itself in the picker.
  expect(navigator.mediaDevices.getDisplayMedia).toHaveBeenCalledWith(
    expect.objectContaining({
      selfBrowserSurface: 'include',
      preferCurrentTab: true,
      monitorTypeSurfaces: 'include',
      video: expect.objectContaining({ displaySurface: 'browser' }),
    }),
  );
  const socket = FakeSocket.latest;
  socket.open();
  socket.message({ type: 'started', id: 'id' });
  expect(FakeMedia.latest.start).toHaveBeenCalledWith(1000);
  FakeMedia.latest.ondataavailable?.({ data: new Blob(['first']) });
  expect(socket.send.mock.calls[1][0]).toBeInstanceOf(Blob);
  capture.stop();
  const messages = socket.send.mock.calls.map(([data]) => data);
  expect(messages.at(-2)).toBeInstanceOf(Blob);
  expect(messages.at(-1)).toBe('stop');
  expect(video.stop).toHaveBeenCalled();
  expect(audio.stop).toHaveBeenCalled();
  socket.message({ type: 'saved', recording: { id: 'id', bytes: 10 } });
  expect(saved).toHaveBeenCalledOnce();
  expect(update).toHaveBeenLastCalledWith(expect.objectContaining({ phase: 'saved' }));
});

it('stops both captures when the network cannot keep up', async () => {
  await capture.start('Session');
  FakeSocket.latest.open();
  FakeSocket.latest.message({ type: 'started', id: 'id' });
  FakeMedia.latest.ondataavailable?.({ data: new Blob([new Uint8Array(9 * 1024 * 1024)]) });
  expect(update).toHaveBeenLastCalledWith(expect.objectContaining({ phase: 'error' }));
  expect(video.stop).toHaveBeenCalled();
  expect(audio.stop).toHaveBeenCalled();
  expect(saved).not.toHaveBeenCalled();
});

it('releases the display when microphone permission is denied', async () => {
  vi.mocked(navigator.mediaDevices.getUserMedia).mockRejectedValue(new Error('Microphone denied'));
  await capture.start('Session');
  expect(video.stop).toHaveBeenCalledOnce();
  expect(update).toHaveBeenLastCalledWith(
    expect.objectContaining({ phase: 'error', message: 'Microphone denied' }),
  );
});

it('ignores a cancelled permission result without stopping a newer session', async () => {
  let resolve!: (stream: MediaStream) => void;
  const stale = track();
  vi.mocked(navigator.mediaDevices.getDisplayMedia).mockImplementationOnce(
    () =>
      new Promise((next) => {
        resolve = next;
      }) as Promise<MediaStream>,
  );
  const pending = capture.start('Old');
  capture.stop();
  await capture.start('New');
  FakeSocket.latest.open();
  FakeSocket.latest.message({ type: 'started', id: 'new' });
  resolve({ getTracks: () => [stale], getVideoTracks: () => [stale] } as unknown as MediaStream);
  await pending;
  expect(stale.stop).toHaveBeenCalledOnce();
  expect(video.stop).not.toHaveBeenCalled();
  expect(update).toHaveBeenLastCalledWith(
    expect.objectContaining({ phase: 'recording', id: 'new' }),
  );
});
