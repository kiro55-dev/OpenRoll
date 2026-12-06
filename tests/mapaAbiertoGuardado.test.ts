import { beforeEach, describe, expect, it } from "vitest";

function simularAlmacen() {
  const datos = new Map<string, string>();
  (globalThis as any).localStorage = {
    getItem: (k: string) => datos.get(k) ?? null,
    setItem: (k: string, v: string) => void datos.set(k, v),
  };
  return datos;
}

describe("mapaAbiertoGuardado", () => {
  beforeEach(() => void simularAlmacen());

  it("recuerda el mapa de cada partida por separado", async () => {
    const { guardarMapaAbierto, mapaAbiertoDe } = await import("../src/lib/mapaAbiertoGuardado");
    expect(mapaAbiertoDe("A")).toBeNull();
    guardarMapaAbierto("A", { zona: 2, mapa: 7 });
    guardarMapaAbierto("B", { zona: 1, mapa: 3 });
    expect(mapaAbiertoDe("A")).toEqual({ zona: 2, mapa: 7 });
    expect(mapaAbiertoDe("B")).toEqual({ zona: 1, mapa: 3 });
    guardarMapaAbierto("A", { zona: 2, mapa: 8 });
    expect(mapaAbiertoDe("A")).toEqual({ zona: 2, mapa: 8 });
  });

  it("ignora lo roto y no falla sin almacenamiento", async () => {
    const datos = simularAlmacen();
    datos.set("openroll.mapaAbierto", JSON.stringify({ A: { zona: "x", mapa: 1 }, B: { zona: 1, mapa: 2 } }));
    const { guardarMapaAbierto, mapaAbiertoDe } = await import("../src/lib/mapaAbiertoGuardado");
    expect(mapaAbiertoDe("A")).toBeNull();
    expect(mapaAbiertoDe("B")).toEqual({ zona: 1, mapa: 2 });
    delete (globalThis as any).localStorage;
    expect(() => guardarMapaAbierto("C", { zona: 1, mapa: 1 })).not.toThrow();
    expect(mapaAbiertoDe("C")).toBeNull();
  });
});
