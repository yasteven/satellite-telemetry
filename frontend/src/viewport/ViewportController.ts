import * as THREE from 'three/webgpu';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import type { OrbitState, OrbitTrack, SceneFrame, ViewMode } from '../types';
import { globePoint, mapPoint, MAP_HEIGHT, MAP_WIDTH, splitGroundTrack } from './projection';
import { earthTexture } from './texture';

type Marker = { globe: THREE.Mesh; map: THREE.Mesh; state: OrbitState };
export interface ViewOptions {
  mode: ViewMode;
  selected: string;
  grid: boolean;
  tracks: boolean;
  follow: boolean;
}

/** Owns the canvas, GPU resources, cameras and fast frame state. React passes
 * snapshots/actions and receives selection events; no per-frame React updates. */
export class ViewportController {
  private renderer!: THREE.WebGPURenderer;
  private scene3d = new THREE.Scene();
  private scene2d = new THREE.Scene();
  private camera3d = new THREE.PerspectiveCamera(42, 1, 0.01, 100);
  private camera2d = new THREE.OrthographicCamera(-4, 4, 2, -2, 0.01, 100);
  private controls3d!: OrbitControls;
  private controls2d!: OrbitControls;
  private grid3d = new THREE.Group();
  private grid2d = new THREE.Group();
  private path3d = new THREE.Group();
  private path2d = new THREE.Group();
  private earth!: THREE.Mesh;
  private texture = earthTexture();
  private markers = new Map<string, Marker>();
  private raycaster = new THREE.Raycaster();
  private resizeObserver!: ResizeObserver;
  private pointerStart = [0, 0];
  private radius = 6378.137;
  private options: ViewOptions = {
    mode: '3d',
    selected: '',
    grid: true,
    tracks: true,
    follow: false,
  };
  private disposed = false;
  private ready = false;
  private active = true;
  private focused = false;
  private lastTrack: OrbitTrack | null = null;
  private lastError = false;

  constructor(
    private host: HTMLElement,
    private onPick: (id: string) => void,
    private onError: (message: string) => void,
  ) {}

  async init(): Promise<'webgpu' | 'webgl2'> {
    const forced = new URLSearchParams(location.search).get('renderer');
    this.renderer = new THREE.WebGPURenderer({ antialias: true, forceWebGL: forced === 'webgl' });
    try {
      await this.renderer.init();
    } catch (firstError) {
      this.renderer.dispose();
      if (forced === 'webgpu') throw firstError;
      this.renderer = new THREE.WebGPURenderer({ antialias: true, forceWebGL: true });
      await this.renderer.init();
    }
    if (this.disposed) {
      this.renderer.dispose();
      throw new Error('Viewport closed');
    }
    this.ready = true;
    this.renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    this.renderer.setClearColor('#090f15');
    this.renderer.domElement.setAttribute('aria-label', 'Interactive satellite viewport');
    this.host.appendChild(this.renderer.domElement);
    this.camera3d.position.set(2.4, 1.5, 3.2);
    this.camera2d.position.set(0, 0, 8);
    this.controls3d = new OrbitControls(this.camera3d, this.renderer.domElement);
    this.controls3d.enableDamping = true;
    this.controls3d.minDistance = 1.12;
    this.controls3d.maxDistance = 25;
    this.controls2d = new OrbitControls(this.camera2d, this.renderer.domElement);
    this.controls2d.enableRotate = false;
    this.controls2d.enableDamping = true;
    this.controls2d.minZoom = 0.7;
    this.controls2d.maxZoom = 8;
    this.controls2d.enabled = false;
    this.controls2d.mouseButtons.LEFT = THREE.MOUSE.PAN;
    this.controls2d.touches.ONE = THREE.TOUCH.PAN;
    this.controls2d.touches.TWO = THREE.TOUCH.DOLLY_PAN;
    this.buildScenes();
    this.renderer.domElement.addEventListener('pointerdown', this.pointerDown);
    this.renderer.domElement.addEventListener('pointerup', this.pointerUp);
    this.resizeObserver = new ResizeObserver(this.resize);
    this.resizeObserver.observe(this.host);
    this.resize();
    this.renderer.setAnimationLoop(this.active ? this.render : null);
    // Renderer class name alone does not reveal whether its WebGL fallback ran.
    return (this.renderer.backend as unknown as { isWebGPUBackend?: boolean }).isWebGPUBackend
      ? 'webgpu'
      : 'webgl2';
  }

  // Preserve cameras/resources while documentation is open, but stop GPU work.
  setActive(active: boolean) {
    this.active = active;
    if (!this.ready || this.disposed) return;
    this.renderer.setAnimationLoop(active ? this.render : null);
    if (active) this.resize();
  }

  private buildScenes() {
    this.earth = new THREE.Mesh(
      new THREE.SphereGeometry(1, 80, 48),
      new THREE.MeshStandardMaterial({ map: this.texture, roughness: 1, metalness: 0 }),
    );
    this.earth.scale.y = 6356.752314245 / this.radius;
    this.scene3d.add(this.earth, new THREE.AmbientLight(0xcde5e3, 1.65));
    const sun = new THREE.DirectionalLight(0xf4f7e9, 2.4);
    sun.position.set(4, 3, 5);
    this.scene3d.add(sun);
    const rim = new THREE.Mesh(
      new THREE.SphereGeometry(1.012, 64, 32),
      new THREE.MeshBasicMaterial({
        color: '#72cfbb',
        side: THREE.BackSide,
        transparent: true,
        opacity: 0.12,
      }),
    );
    this.scene3d.add(rim);
    const map = new THREE.Mesh(
      new THREE.PlaneGeometry(MAP_WIDTH, MAP_HEIGHT),
      new THREE.MeshBasicMaterial({ map: this.texture }),
    );
    this.scene2d.add(map);
    const gridMaterial = new THREE.LineBasicMaterial({
      color: '#8ab9b9',
      transparent: true,
      opacity: 0.18,
    });
    for (let lat = -60; lat <= 60; lat += 30) {
      const points: THREE.Vector3[] = [];
      for (let lon = -180; lon <= 180; lon += 3) points.push(this.surface(lon, lat, 1.002));
      this.grid3d.add(
        new THREE.Line(new THREE.BufferGeometry().setFromPoints(points), gridMaterial),
      );
      this.grid2d.add(
        new THREE.Line(
          new THREE.BufferGeometry().setFromPoints([
            new THREE.Vector3(...mapPoint(-180, lat)),
            new THREE.Vector3(...mapPoint(180, lat)),
          ]),
          gridMaterial,
        ),
      );
    }
    for (let lon = -180; lon < 180; lon += 30) {
      const points: THREE.Vector3[] = [];
      for (let lat = -90; lat <= 90; lat += 3) points.push(this.surface(lon, lat, 1.002));
      this.grid3d.add(
        new THREE.Line(new THREE.BufferGeometry().setFromPoints(points), gridMaterial),
      );
      this.grid2d.add(
        new THREE.Line(
          new THREE.BufferGeometry().setFromPoints([
            new THREE.Vector3(...mapPoint(lon, -90)),
            new THREE.Vector3(...mapPoint(lon, 90)),
          ]),
          gridMaterial,
        ),
      );
    }
    // Small, deterministic background stars; these are decoration, not catalog objects.
    const positions: number[] = [];
    let seed = 7;
    const random = () => {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      return seed / 4294967296;
    };
    for (let i = 0; i < 450; i++) {
      const v = new THREE.Vector3(random() - 0.5, random() - 0.5, random() - 0.5)
        .normalize()
        .multiplyScalar(12);
      positions.push(v.x, v.y, v.z);
    }
    const stars = new THREE.BufferGeometry();
    stars.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
    this.scene3d.add(
      new THREE.Points(
        stars,
        new THREE.PointsMaterial({
          color: '#8da8b0',
          size: 0.018,
          transparent: true,
          opacity: 0.55,
          sizeAttenuation: true,
        }),
      ),
    );
    this.scene3d.add(this.grid3d, this.path3d);
    this.scene2d.add(this.grid2d, this.path2d);
  }

  private surface(lon: number, lat: number, radius: number) {
    const phi = THREE.MathUtils.degToRad(lon),
      theta = THREE.MathUtils.degToRad(lat);
    return new THREE.Vector3(
      Math.cos(theta) * Math.cos(phi),
      Math.sin(theta),
      -Math.cos(theta) * Math.sin(phi),
    ).multiplyScalar(radius);
  }

  setFrame(frame: SceneFrame, visible: Set<string>) {
    if (!this.ready || this.disposed) return;
    this.radius = frame.earthEquatorialRadiusKm;
    const present = new Set(frame.satellites.map((s) => s.satelliteId));
    for (const [id, marker] of this.markers)
      if (!present.has(id)) {
        this.removeMarker(marker);
        this.markers.delete(id);
      }
    for (const state of frame.satellites) {
      let marker = this.markers.get(state.satelliteId);
      if (!marker) {
        const material = new THREE.MeshBasicMaterial({ color: '#80dfbf' });
        const globe = new THREE.Mesh(new THREE.SphereGeometry(0.014, 12, 8), material);
        const map = new THREE.Mesh(new THREE.CircleGeometry(0.027, 20), material);
        globe.userData.satelliteId = map.userData.satelliteId = state.satelliteId;
        marker = { globe, map, state };
        this.markers.set(state.satelliteId, marker);
        this.scene3d.add(globe);
        this.scene2d.add(map);
      }
      marker.state = state;
      marker.globe.position.set(...globePoint(state.earthFixedPositionKm, this.radius));
      marker.map.position.set(...mapPoint(state.longitude, state.latitude));
      marker.map.position.z = 0.07;
      marker.globe.visible = marker.map.visible = visible.has(state.satelliteId);
    }
    this.updateSelection();
    if (!this.focused && this.markers.has(this.options.selected)) {
      this.focus();
      this.focused = true;
    }
  }

  setOptions(options: ViewOptions) {
    this.options = options;
    if (!this.ready || this.disposed) return;
    this.controls3d.enabled = options.mode === '3d';
    this.controls2d.enabled = options.mode === '2d';
    this.grid3d.visible = this.grid2d.visible = options.grid;
    this.path3d.visible = this.path2d.visible =
      options.tracks && this.lastTrack?.satelliteId === options.selected;
    this.updateSelection();
  }

  private updateSelection() {
    for (const [id, marker] of this.markers) {
      const selected = id === this.options.selected;
      (marker.globe.material as THREE.MeshBasicMaterial).color.set(
        selected ? '#f2c778' : '#81debc',
      );
      marker.globe.scale.setScalar(selected ? 1.75 : 1);
      marker.map.scale.setScalar(selected ? 1.6 : 1);
    }
  }

  setTrack(track: OrbitTrack | null) {
    if (!this.ready || this.disposed || track === this.lastTrack) return;
    this.lastTrack = track;
    for (const group of [this.path3d, this.path2d]) {
      for (const child of [...group.children]) {
        this.disposeObject(child);
        group.remove(child);
      }
    }
    if (track) {
      const material = new THREE.LineBasicMaterial({
        color: '#e9bc72',
        transparent: true,
        opacity: 0.85,
      });
      this.path3d.add(
        new THREE.Line(
          new THREE.BufferGeometry().setFromPoints(
            track.points.map(
              (p) => new THREE.Vector3(...globePoint(p.earthFixedPositionKm, this.radius)),
            ),
          ),
          material,
        ),
      );
      for (const segment of splitGroundTrack(track.points)) {
        this.path2d.add(
          new THREE.Line(
            new THREE.BufferGeometry().setFromPoints(
              segment.map((p) =>
                new THREE.Vector3(...mapPoint(p.longitude, p.latitude)).setZ(0.06),
              ),
            ),
            material.clone(),
          ),
        );
      }
    }
    this.setOptions(this.options);
  }

  focus() {
    const marker = this.markers.get(this.options.selected);
    if (!marker || !this.ready) return;
    if (this.options.mode === '3d') {
      const position = marker.globe.position.clone();
      const distance = Math.max(3.2, position.length() * 1.8);
      this.camera3d.position.copy(position.clone().normalize().multiplyScalar(distance));
      this.controls3d.target.copy(this.options.follow ? position : new THREE.Vector3());
      this.controls3d.update();
    } else {
      this.controls2d.target.copy(marker.map.position).setZ(0);
      this.camera2d.position.set(marker.map.position.x, marker.map.position.y, 8);
      this.controls2d.update();
    }
  }

  zoom(factor: number) {
    if (!this.ready) return;
    if (this.options.mode === '3d') {
      const delta = this.camera3d.position
        .clone()
        .sub(this.controls3d.target)
        .multiplyScalar(factor);
      delta.clampLength(this.controls3d.minDistance, this.controls3d.maxDistance);
      this.camera3d.position.copy(this.controls3d.target).add(delta);
      this.controls3d.update();
    } else {
      this.camera2d.zoom = THREE.MathUtils.clamp(this.camera2d.zoom / factor, 0.7, 8);
      this.camera2d.updateProjectionMatrix();
    }
  }

  reset() {
    if (!this.ready) return;
    this.camera3d.position.set(2.4, 1.5, 3.2);
    this.controls3d.target.set(0, 0, 0);
    this.controls3d.update();
    this.camera2d.position.set(0, 0, 8);
    this.camera2d.zoom = 1;
    this.controls2d.target.set(0, 0, 0);
    this.controls2d.update();
    this.resize();
  }

  private resize = () => {
    if (!this.ready || this.disposed) return;
    const w = Math.max(this.host.clientWidth, 1),
      h = Math.max(this.host.clientHeight, 1),
      aspect = w / h;
    this.renderer.setSize(w, h);
    this.camera3d.aspect = aspect;
    this.camera3d.updateProjectionMatrix();
    const halfHeight = Math.max(1.95, 3.65 / aspect);
    this.camera2d.left = -halfHeight * aspect;
    this.camera2d.right = halfHeight * aspect;
    this.camera2d.top = halfHeight;
    this.camera2d.bottom = -halfHeight;
    this.camera2d.updateProjectionMatrix();
  };

  private pointerDown = (event: PointerEvent) => {
    this.pointerStart = [event.clientX, event.clientY];
  };
  private pointerUp = (event: PointerEvent) => {
    if (Math.hypot(event.clientX - this.pointerStart[0], event.clientY - this.pointerStart[1]) > 5)
      return;
    const rect = this.renderer.domElement.getBoundingClientRect();
    this.raycaster.setFromCamera(
      new THREE.Vector2(
        ((event.clientX - rect.left) / rect.width) * 2 - 1,
        (-(event.clientY - rect.top) / rect.height) * 2 + 1,
      ),
      this.options.mode === '3d' ? this.camera3d : this.camera2d,
    );
    const objects: THREE.Object3D[] = [...this.markers.values()]
      .map((m) => (this.options.mode === '3d' ? m.globe : m.map))
      .filter((m) => m.visible);
    if (this.options.mode === '3d') objects.push(this.earth);
    const first = this.raycaster.intersectObjects(objects, false)[0];
    if (first?.object.userData.satelliteId) this.onPick(first.object.userData.satelliteId);
  };

  private render = () => {
    if (this.disposed || this.lastError) return;
    const marker = this.markers.get(this.options.selected);
    if (this.options.follow && marker) {
      const controls = this.options.mode === '3d' ? this.controls3d : this.controls2d;
      const next = (
        this.options.mode === '3d' ? marker.globe.position : marker.map.position
      ).clone();
      if (this.options.mode === '2d') next.z = 0;
      const delta = next.clone().sub(controls.target);
      controls.object.position.add(delta);
      controls.target.copy(next);
    }
    this.controls3d.update();
    this.controls2d.update();
    try {
      this.renderer.render(
        this.options.mode === '3d' ? this.scene3d : this.scene2d,
        this.options.mode === '3d' ? this.camera3d : this.camera2d,
      );
    } catch {
      this.lastError = true;
      this.onError(
        'The graphics context was lost. Reload the page to restore the viewport. Telemetry controls remain available.',
      );
    }
  };

  private disposeObject(object: THREE.Object3D) {
    const resource = object as THREE.Mesh;
    resource.geometry?.dispose();
    if (resource.material)
      for (const material of Array.isArray(resource.material)
        ? resource.material
        : [resource.material])
        material.dispose();
  }
  private removeMarker(marker: Marker) {
    this.scene3d.remove(marker.globe);
    this.scene2d.remove(marker.map);
    this.disposeObject(marker.globe);
    this.disposeObject(marker.map);
  }
  dispose() {
    this.disposed = true;
    if (!this.ready) {
      this.texture.dispose();
      return;
    }
    this.renderer.setAnimationLoop(null);
    this.resizeObserver.disconnect();
    this.controls3d.dispose();
    this.controls2d.dispose();
    this.renderer.domElement.removeEventListener('pointerdown', this.pointerDown);
    this.renderer.domElement.removeEventListener('pointerup', this.pointerUp);
    this.scene3d.traverse((object) => this.disposeObject(object));
    this.scene2d.traverse((object) => this.disposeObject(object));
    this.texture.dispose();
    this.renderer.dispose();
    this.renderer.domElement.remove();
  }
}
