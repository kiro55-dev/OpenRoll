// tests/tamanosGuardados.test.ts
import { beforeEach, describe, expect, it, vi } from "vitest";

const almacen = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => almacen.get(k) ?? null,
  setItem: (k: string, v: string) => void almacen.set(k, v),
  removeItem: (k: string) => void almacen.delete(k)
});

let t: typeof import("$lib/tamanosGuardados");
let paneles: typeof import("$lib/panelesLaterales.svelte");

beforeEach(async () => {
  almacen.clear();
  vi.resetModules();
  t = await import("$lib/tamanosGuardados");
  paneles = await import("$lib/panelesLaterales.svelte");
});

describe("lo guardado", () => {
  it("sin nada, o con el JSON roto, vuelve a lo de serie", () => {
    expect(t.leerTamanos()).toEqual({ ventanas: {}, paneles: {} });
    almacen.set("openroll.tamanos", "{esto no es json");
    expect(t.leerTamanos()).toEqual({ ventanas: {}, paneles: {} });
    almacen.set("openroll.tamanos", JSON.stringify({ ventanas: { a: { x: "no", ancho: 300 }, b: 5 }, paneles: { izquierdo: "x", derecho: 200 }, chat: 99 }));
    expect(t.leerTamanos()).toEqual({ ventanas: { a: { ancho: 300 } }, paneles: { derecho: 200 }, chat: 2.5 });
  });

  it("cada cosa se guarda sin pisar las demás", () => {
    t.guardarVentana("ficha", { x: 100, y: 50 });
    t.guardarVentana("ficha", { ancho: 500, alto: 400 });
    t.guardarVentana("sala", { x: 1, y: 2 });
    t.guardarPanel("derecho", 300);
    t.guardarEscalaChat(1.4);
    expect(t.leerTamanos()).toEqual({
      ventanas: { ficha: { x: 100, y: 50, ancho: 500, alto: 400 }, sala: { x: 1, y: 2 } },
      paneles: { derecho: 300 },
      chat: 1.4
    });
    t.guardarPanel("derecho", null);
    expect(t.leerTamanos().paneles).toEqual({});
  });
});

describe("una ventana guardada en una pantalla mayor", () => {
  const pantalla = { ancho: 1000, alto: 700 };

  it("no pasa del tamaño de la pantalla de ahora ni queda fuera de ella", () => {
    expect(t.limitarVentana({ x: 1500, y: 900, ancho: 1800, alto: 1200 }, pantalla)).toEqual({ x: 10, y: 10, ancho: 980, alto: 680 });
    expect(t.limitarVentana({ x: 800, y: 600, ancho: 400, alto: 300 }, pantalla)).toEqual({ x: 590, y: 390, ancho: 400, alto: 300 });
    expect(t.limitarVentana({ x: -50, y: -50 }, pantalla)).toEqual({ x: 10, y: 10 });
  });

  it("no baja del mínimo y lo que cabe se deja como estaba", () => {
    expect(t.limitarVentana({ ancho: 50, alto: 50 }, pantalla)).toEqual({ ancho: 220, alto: 120 });
    expect(t.limitarVentana({ x: 200, y: 100, ancho: 400, alto: 300 }, pantalla)).toEqual({ x: 200, y: 100, ancho: 400, alto: 300 });
  });
});

describe("anchos y escala", () => {
  it("limitarAncho y limitarEscala", () => {
    expect(t.limitarAncho(100, 160, 400)).toBe(160);
    expect(t.limitarAncho(900, 160, 400)).toBe(400);
    expect(t.limitarAncho(300.4, 160, 400)).toBe(300);
    expect(t.limitarAncho(300, 160, 100)).toBe(160); // un máximo menor que el mínimo manda el mínimo
    expect([0.1, 1.04, 1.26, 9, NaN].map(t.limitarEscala)).toEqual([0.7, 1, 1.3, 2.5, 1]);
  });
});

describe("las barras laterales", () => {
  it("de serie miden lo mismo que el clamp del CSS", () => {
    expect(paneles.anchoDeSerie("izquierdo", 1920)).toBe(225);
    expect(paneles.anchoDeSerie("izquierdo", 800)).toBe(180);
    expect(paneles.anchoDeSerie("derecho", 1920)).toBe(250);
    expect(paneles.anchoDeSerie("derecho", 1000)).toBe(200);
  });

  it("se pueden ensanchar sin dejar al tablero menos de 300 px, y se recuerdan", () => {
    paneles.panelesLaterales.poner("izquierdo", 5000, true, 1000);
    expect(paneles.panelesLaterales.izquierdo).toBe(400); // el 40 % de la ventana
    paneles.panelesLaterales.poner("derecho", 5000, true, 1000);
    expect(paneles.panelesLaterales.derecho).toBe(300); // 1000 − 400 − 300 del tablero
    expect(t.leerTamanos().paneles).toEqual({ izquierdo: 400, derecho: 300 });
    paneles.panelesLaterales.poner("izquierdo", 10, false, 1000);
    expect(paneles.panelesLaterales.izquierdo).toBe(160);
    paneles.panelesLaterales.restablecer("izquierdo");
    expect(paneles.panelesLaterales.izquierdo).toBeNull();
    expect(t.leerTamanos().paneles).toEqual({ derecho: 300 });
  });

  it("al achicarse la ventana, las barras se recortan en pantalla pero lo guardado sigue siendo lo elegido", () => {
    paneles.panelesLaterales.poner("izquierdo", 400, true, 1000);
    paneles.panelesLaterales.ajustarAVentana(600);
    expect(paneles.panelesLaterales.izquierdo).toBe(160); // 600 − 200 de la otra − 300 de tablero = 100, y no baja de 160
    expect(t.leerTamanos().paneles.izquierdo).toBe(400);
  });
});
