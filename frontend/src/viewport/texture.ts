import { CanvasTexture, SRGBColorSpace } from 'three/webgpu';
import land from './land.json';

// A bundled Natural Earth coastline is used in both views. No map API, access
// token, tile server, or external image request is needed at runtime.
export function earthTexture(): CanvasTexture {
  const canvas = document.createElement('canvas');
  canvas.width = 2048;
  canvas.height = 1024;
  const ctx = canvas.getContext('2d')!;
  ctx.fillStyle = '#102f3c';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = '#376657';
  ctx.strokeStyle = '#76a18a';
  ctx.lineWidth = 1.2;
  for (const polygon of land) {
    ctx.beginPath();
    for (const ring of polygon) {
      ring.forEach(([lon, lat], index) => {
        const x = ((lon + 180) / 360) * canvas.width,
          y = ((90 - lat) / 180) * canvas.height;
        if (!index) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      });
      ctx.closePath();
    }
    ctx.fill('evenodd');
    ctx.stroke();
  }
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  return texture;
}
