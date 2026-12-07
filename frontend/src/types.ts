export interface OrbitState {
  satelliteId: string;
  name: string;
  timestamp: string;
  elementEpoch: string;
  positionKm: [number, number, number];
  velocityKmS: [number, number, number];
  earthFixedPositionKm: [number, number, number];
  latitude: number;
  longitude: number;
  altitude: number;
  velocity: number;
  referenceFrame: string;
  source: string;
  stale: boolean;
}
export interface Telemetry {
  id: string;
  satelliteId: string;
  timestamp: string;
  altitude: number;
  velocity: number;
  status: string;
  source: string;
  orbit?: OrbitState;
}
export type NewTelemetry = Pick<
  Telemetry,
  'satelliteId' | 'timestamp' | 'altitude' | 'velocity' | 'status'
>;
export interface FeedStatus {
  mode: 'off' | 'demo' | 'celestrak' | 'csv_file';
  group: string | null;
  loading: boolean;
  lastAttempt: string | null;
  lastSuccess: string | null;
  lastError: string | null;
  catalogCount: number;
  unavailablePredictions: number;
}
export interface SceneFrame {
  timestamp: string;
  origin: string;
  referenceFrame: string;
  earthFixedFrame: string;
  clockMode: 'live' | 'archive';
  positionUnit: string;
  velocityUnit: string;
  earthEquatorialRadiusKm: number;
  earthPolarRadiusKm: number;
  satellites: OrbitState[];
  feed: FeedStatus;
}
export interface OrbitTrack {
  satelliteId: string;
  startTimestamp: string;
  periodMinutes: number;
  referenceFrame: string;
  points: OrbitState[];
}
export type ViewMode = '3d' | '2d';
export type SortBy = 'timestamp' | 'altitude' | 'velocity';
export interface Query {
  satelliteId: string;
  status: string;
  sortBy: SortBy;
  order: 'asc' | 'desc';
  offset: number;
}
export const PAGE_SIZE = 6;

export interface ManualOrbit {
  name: string;
  epoch: string;
  inclination: number;
  ascendingNode: number;
  eccentricity: number;
  argumentOfPerigee: number;
  meanAnomaly: number;
  meanMotion: number;
}
