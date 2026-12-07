export type CapturePhase =
  'idle' | 'selecting' | 'connecting' | 'recording' | 'stopping' | 'processing' | 'saved' | 'error';
export type CaptureState = { phase: CapturePhase; bytes: number; message: string; id?: string };

// MediaRecorder emits bounded chunks directly to the socket. We never assemble
// a full recording Blob, save a local file, or use localStorage/IndexedDB.
export class Recorder {
  private socket?: WebSocket;
  private media?: MediaRecorder;
  private streams: MediaStream[] = [];
  private timer?: ReturnType<typeof setInterval>;
  private sent = 0;
  private received = 0;
  private activity = 0;
  private cancelled = false;
  private epoch = 0;
  private state: CaptureState = { phase: 'idle', bytes: 0, message: '' };

  constructor(
    private update: (state: CaptureState) => void,
    private saved: () => void,
  ) {}

  private change(patch: Partial<CaptureState>) {
    this.state = { ...this.state, ...patch };
    this.update(this.state);
  }

  async start(name: string) {
    if (!['idle', 'saved', 'error'].includes(this.state.phase)) return;
    const epoch = ++this.epoch;
    this.cancelled = false;
    this.sent = this.received = 0;
    this.change({ phase: 'selecting', bytes: 0, message: '', id: undefined });
    try {
      if (
        !navigator.mediaDevices?.getDisplayMedia ||
        !navigator.mediaDevices.getUserMedia ||
        typeof MediaRecorder === 'undefined'
      )
        throw new Error(
          'Screen recording needs a supported desktop browser on HTTPS or localhost.',
        );
      if (!name.trim() || new TextEncoder().encode(name.trim()).length > 120)
        throw new Error('Enter a recording name of 1–120 bytes.');
      const mimeType = [
        'video/webm;codecs=vp8,opus',
        'video/webm;codecs=vp9,opus',
        'video/webm',
      ].find((mime) => MediaRecorder.isTypeSupported(mime));
      if (!mimeType) throw new Error('This browser cannot record WebM with microphone audio.');
      // Chromium may hide the calling tab unless it is explicitly included.
      // Prefer this cockpit while retaining window/screen choices and consent.
      const displayOptions: DisplayMediaStreamOptions & {
        preferCurrentTab: boolean;
        selfBrowserSurface: 'include';
        monitorTypeSurfaces: 'include';
      } = {
        video: {
          displaySurface: 'browser',
          frameRate: 30,
          width: { ideal: 1920 },
          height: { ideal: 1080 },
        },
        audio: false,
        preferCurrentTab: true,
        selfBrowserSurface: 'include',
        monitorTypeSurfaces: 'include',
      };
      const display = await navigator.mediaDevices.getDisplayMedia(displayOptions);
      if (epoch !== this.epoch) {
        display.getTracks().forEach((track) => track.stop());
        return;
      }
      this.streams.push(display);
      if (this.cancelled) {
        this.release();
        return;
      }
      const microphone = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true },
        video: false,
      });
      if (epoch !== this.epoch) {
        microphone.getTracks().forEach((track) => track.stop());
        return;
      }
      this.streams.push(microphone);
      if (this.cancelled) {
        this.release();
        return;
      }
      if (!display.getVideoTracks().length || !microphone.getAudioTracks().length)
        throw new Error('Both a screen and a microphone are required.');
      const stream = new MediaStream([...display.getVideoTracks(), ...microphone.getAudioTracks()]);
      this.media = new MediaRecorder(stream, {
        mimeType,
        videoBitsPerSecond: 2_500_000,
        audioBitsPerSecond: 128_000,
      });
      display.getVideoTracks()[0].onended = () => this.stop();
      microphone.getAudioTracks()[0].onended = () =>
        this.fail('Microphone disconnected. Recording stopped.');
      this.change({ phase: 'connecting' });
      const url = new URL('/recordings/stream', window.location.href);
      url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
      const socket = new WebSocket(url);
      this.socket = socket;
      socket.onopen = () => socket.send(JSON.stringify({ name: name.trim(), mimeType }));
      socket.onerror = () => this.fail('Recording connection failed.');
      socket.onclose = () => {
        if (!['saved', 'error', 'idle'].includes(this.state.phase))
          this.fail('Recording connection closed before the server confirmed saving.');
      };
      this.activity = Date.now();
      this.timer = setInterval(() => {
        if (Date.now() - this.activity > (this.state.phase === 'processing' ? 80_000 : 20_000))
          this.fail('Recording service stopped responding.');
      }, 1000);
      this.media.ondataavailable = ({ data }) => {
        if (!data.size || !['recording', 'stopping'].includes(this.state.phase)) return;
        if (
          socket.readyState !== WebSocket.OPEN ||
          this.sent - this.received + data.size > 8 * 1024 * 1024
        ) {
          this.fail(
            'Upload cannot keep up with capture. Recording stopped; try a smaller capture area.',
          );
          return;
        }
        // Splitting avoids oversized websocket frames when a browser batches events.
        for (let offset = 0; offset < data.size; offset += 256 * 1024)
          socket.send(data.slice(offset, offset + 256 * 1024));
        this.sent += data.size;
      };
      this.media.onstop = () => {
        if (this.state.phase === 'stopping' && socket.readyState === WebSocket.OPEN)
          socket.send('stop');
      };
      this.media.onerror = () => this.fail('The browser could not encode the recording.');
      socket.onmessage = ({ data }) => {
        try {
          const message = JSON.parse(data);
          this.activity = Date.now();
          if (message.type === 'started') {
            if (this.state.phase !== 'connecting') return;
            this.change({ phase: 'recording', id: message.id });
            this.media!.start(1000);
          } else if (message.type === 'ack') {
            this.received = message.bytes;
            this.change({ bytes: message.bytes });
          } else if (message.type === 'processing') this.change({ phase: 'processing' });
          else if (message.type === 'saved') {
            this.change({
              phase: 'saved',
              id: message.recording.id,
              bytes: message.recording.bytes,
              message: 'Recording saved.',
            });
            this.release();
            this.saved();
          } else if (message.type === 'error') this.fail(message.message);
        } catch {
          this.fail('Invalid response from recording service.');
        }
      };
    } catch (error) {
      if (epoch !== this.epoch) return;
      if (this.cancelled) this.release();
      else this.fail(error instanceof Error ? error.message : 'Capture permission was denied.');
    }
  }

  stop() {
    if (this.state.phase === 'selecting' || this.state.phase === 'connecting') {
      this.cancelled = true;
      this.epoch++;
      this.change({ phase: 'idle' });
      this.release();
    } else if (this.state.phase === 'recording') {
      this.change({ phase: 'stopping' });
      this.media?.stop(); // final dataavailable is delivered before onstop
      this.stopTracks();
    }
  }

  private stopTracks() {
    for (const stream of this.streams)
      for (const track of stream.getTracks()) {
        track.onended = null;
        track.stop();
      }
    this.streams = [];
  }

  private release() {
    if (this.timer) clearInterval(this.timer);
    this.timer = undefined;
    if (this.media && this.media.state !== 'inactive') this.media.stop();
    this.stopTracks();
    if (this.socket) {
      this.socket.onclose = this.socket.onerror = this.socket.onmessage = this.socket.onopen = null;
      this.socket.close();
    }
    this.socket = undefined;
  }

  private fail(message: string) {
    this.cancelled = true;
    this.change({ phase: 'error', message });
    this.release();
  }

  dispose() {
    this.epoch++;
    this.cancelled = true;
    this.state.phase = 'idle';
    this.release();
  }
}
