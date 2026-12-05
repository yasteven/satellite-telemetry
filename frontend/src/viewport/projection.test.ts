import { describe, expect, it } from 'vitest';
import { globePoint, mapPoint, splitGroundTrack } from './projection';

describe('Earth coordinate conventions', () => {
  it('places Greenwich on +X, the north pole on +Y, and 90E on -Z', () => {
    expect(globePoint([6378, 0, 0], 6378)).toEqual([1, 0, -0]);
    expect(globePoint([0, 0, 6378], 6378)).toEqual([0, 1, -0]);
    expect(globePoint([0, 6378, 0], 6378)).toEqual([0, 0, -1]);
    expect(mapPoint(180, 90).slice(0, 2)).toEqual([3.4, 1.7]);
  });
  it.each([
    [170, -170, 180],
    [-170, 170, -180],
  ])('splits a crossing from %s to %s at both map edges', (a, b, edge) => {
    const segments = splitGroundTrack([
      { longitude: a, latitude: 10 },
      { longitude: b, latitude: 30 },
    ]);
    expect(segments).toEqual([
      [
        { longitude: a, latitude: 10 },
        { longitude: edge, latitude: 20 },
      ],
      [
        { longitude: -edge, latitude: 20 },
        { longitude: b, latitude: 30 },
      ],
    ]);
  });
  it('keeps an ordinary path continuous and handles empty data', () => {
    const points = [
      { longitude: 0, latitude: 10 },
      { longitude: 20, latitude: 20 },
    ];
    expect(splitGroundTrack(points)).toEqual([points]);
    expect(splitGroundTrack([])).toEqual([]);
  });
});
