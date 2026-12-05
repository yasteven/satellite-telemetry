export const MAP_WIDTH = 6.8;
export const MAP_HEIGHT = 3.4;
export function mapPoint(longitude: number, latitude: number): [number, number, number] {
  return [(longitude / 360) * MAP_WIDTH, (latitude / 180) * MAP_HEIGHT, 0.04];
}
export function globePoint(
  [x, y, z]: [number, number, number],
  radius: number,
): [number, number, number] {
  // PEF Z is north; Three uses Y-up. This is a proper rotation, not a reflection.
  return [x / radius, z / radius, -y / radius];
}
export type GroundPoint = { longitude: number; latitude: number };
export function splitGroundTrack(points: GroundPoint[]): GroundPoint[][] {
  if (!points.length) return [];
  const segments: GroundPoint[][] = [[points[0]]];
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1],
      b = points[i];
    if (Math.abs(b.longitude - a.longitude) > 180) {
      const east = a.longitude > 0;
      const boundary = east ? 180 : -180;
      const unwrapped = b.longitude + (east ? 360 : -360);
      const fraction = (boundary - a.longitude) / (unwrapped - a.longitude);
      const latitude = a.latitude + fraction * (b.latitude - a.latitude);
      segments.at(-1)!.push({ longitude: boundary, latitude });
      segments.push([{ longitude: -boundary, latitude }, b]);
    } else segments.at(-1)!.push(b);
  }
  return segments;
}
