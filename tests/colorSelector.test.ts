import { describe, expect, it } from "vitest";
import { hsvDeRgb, rgbDeHsv } from "../src/lib/colorSelector";
import { aHex, deHex } from "../src/lib/colorMarca";

describe("colorSelector", () => {
  it("los colores de siempre dan su tono", () => {
    expect(hsvDeRgb(255, 0, 0)).toEqual({ h: 0, s: 1, v: 1 });
    expect(hsvDeRgb(0, 255, 0).h).toBe(120);
    expect(hsvDeRgb(0, 0, 255).h).toBe(240);
    expect(hsvDeRgb(255, 0, 255).h).toBe(300);
  });

  it("un gris no tiene saturación y el blanco y el negro son los extremos", () => {
    expect(hsvDeRgb(128, 128, 128)).toMatchObject({ h: 0, s: 0 });
    expect(hsvDeRgb(255, 255, 255)).toEqual({ h: 0, s: 0, v: 1 });
    expect(hsvDeRgb(0, 0, 0)).toEqual({ h: 0, s: 0, v: 0 });
  });

  it("ida y vuelta: ningún color cambia al pasar por HSV", () => {
    for (let r = 0; r < 256; r += 17) {
      for (let g = 0; g < 256; g += 17) {
        for (let b = 0; b < 256; b += 17) {
          const { h, s, v } = hsvDeRgb(r, g, b);
          expect(rgbDeHsv(h, s, v)).toEqual([r, g, b]);
        }
      }
    }
  });

  it("se acotan los valores raros", () => {
    expect(rgbDeHsv(-60, 2, -1)).toEqual([0, 0, 0]);
    expect(rgbDeHsv(360, 1, 1)).toEqual([255, 0, 0]);
  });

  it("el hexadecimal acepta 3 o 6 dígitos, con o sin # y rechaza lo demás", () => {
    expect(aHex(deHex("#F80")!)).toBe("#ff8800");
    expect(aHex(deHex("ff8800")!)).toBe("#ff8800");
    expect(deHex("#ff88")).toBeNull();
    expect(deHex("zzzzzz")).toBeNull();
  });
});
