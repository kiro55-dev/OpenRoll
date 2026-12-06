// src/lib/colorSelector.ts
//
// Las cuentas del selector de color propio (`SelectorColor.svelte`): de RGB a HSV (tono, saturación y brillo) y vuelta. El hexadecimal
// (`aHex` / `deHex`) está en `colorMarca.ts`.

import type { ColorMarca } from "./colorMarca";

export interface Hsv {
  /** Tono, 0..360 (un gris no tiene: queda en 0). */
  h: number;
  /** Saturación, 0..1. */
  s: number;
  /** Brillo, 0..1. */
  v: number;
}

export function hsvDeRgb(r: number, g: number, b: number): Hsv {
  const [R, G, B] = [r, g, b].map((x) => Math.min(255, Math.max(0, x)) / 255);
  const max = Math.max(R, G, B);
  const min = Math.min(R, G, B);
  const d = max - min;
  let h = 0;
  if (d > 0) {
    if (max === R) h = ((G - B) / d) % 6;
    else if (max === G) h = (B - R) / d + 2;
    else h = (R - G) / d + 4;
    h *= 60;
    if (h < 0) h += 360;
  }
  return { h, s: max === 0 ? 0 : d / max, v: max };
}

export function rgbDeHsv(h: number, s: number, v: number): ColorMarca {
  const S = Math.min(1, Math.max(0, s));
  const V = Math.min(1, Math.max(0, v));
  const H = ((h % 360) + 360) % 360;
  const c = V * S;
  const x = c * (1 - Math.abs(((H / 60) % 2) - 1));
  const m = V - c;
  const [r, g, b] = H < 60 ? [c, x, 0] : H < 120 ? [x, c, 0] : H < 180 ? [0, c, x] : H < 240 ? [0, x, c] : H < 300 ? [x, 0, c] : [c, 0, x];
  return [Math.round((r + m) * 255), Math.round((g + m) * 255), Math.round((b + m) * 255)];
}
