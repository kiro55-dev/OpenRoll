// tests/animacion.test.ts
import { describe, expect, it } from "vitest";
import { webpAnimadoEnBytes } from "$lib/animacion";

const cabecera = (flags: number, chunk = "VP8X") => {
  const b = new Uint8Array(32);
  b.set([..."RIFF"].map((c) => c.charCodeAt(0)), 0);
  b.set([..."WEBP"].map((c) => c.charCodeAt(0)), 8);
  b.set([...chunk].map((c) => c.charCodeAt(0)), 12);
  b[20] = flags;
  return b;
};

describe("¿un WebP está animado?", () => {
  it("lo dice el bit de animación del chunk VP8X", () => {
    expect(webpAnimadoEnBytes(cabecera(0x02))).toBe(true);
    expect(webpAnimadoEnBytes(cabecera(0x12))).toBe(true);
    expect(webpAnimadoEnBytes(cabecera(0x10))).toBe(false);
  });

  it("un WebP simple (sin VP8X), otro formato o una cabecera corta no están animados", () => {
    expect(webpAnimadoEnBytes(cabecera(0x02, "VP8 "))).toBe(false);
    expect(webpAnimadoEnBytes(new Uint8Array(10))).toBe(false);
    expect(webpAnimadoEnBytes(new Uint8Array(32))).toBe(false);
  });
});
