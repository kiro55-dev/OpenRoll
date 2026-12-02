// Cuenta del recorte de la miniatura (src/lib/recorteFoto.ts): lo que ve el editor y lo que se guarda.
import { describe, expect, it } from "vitest";
import { cajaDeProporcion, cuadradoVisible, tamanoEnCaja, encuadreCentrado, proporcionDeCuerpo, rectanguloVisible, PROPORCION_MAX, ZOOM_MAX } from "$lib/recorteFoto";

const apaisada = { ancho: 400, alto: 200 };

describe("cuadradoVisible", () => {
  it("con zoom 100 se ve el lado corto entero y el encuadre elige dónde", () => {
    expect(cuadradoVisible(apaisada, { x: 0, y: 50, zoom: 100 })).toEqual({ sx: 0, sy: 0, lado: 200 });
    expect(cuadradoVisible(apaisada, { x: 50, y: 50, zoom: 100 })).toEqual({ sx: 100, sy: 0, lado: 200 });
    expect(cuadradoVisible(apaisada, { x: 100, y: 50, zoom: 100 })).toEqual({ sx: 200, sy: 0, lado: 200 });
  });

  it("con más zoom se ve menos de la foto y el centro sigue siendo el centro", () => {
    const c = cuadradoVisible(apaisada, { x: 50, y: 50, zoom: 200 });
    expect(c).toEqual({ sx: 150, sy: 50, lado: 100 });
    const max = cuadradoVisible(apaisada, { x: 0, y: 0, zoom: ZOOM_MAX });
    expect(max).toEqual({ sx: 0, sy: 0, lado: 50 });
  });

  it("acota el zoom y el encuadre a sus rangos", () => {
    expect(cuadradoVisible(apaisada, { x: 500, y: -5, zoom: 9000 })).toEqual({ sx: 350, sy: 0, lado: 50 });
    expect(cuadradoVisible(apaisada, { x: 50, y: 50, zoom: 1 }).lado).toBe(200);
  });

  it("la foto por defecto sale centrada", () => {
    expect(encuadreCentrado()).toEqual({ x: 50, y: 50, zoom: 100, aplastar: false });
  });
});

describe("tamanoEnCaja", () => {
  it("cubre la caja con el zoom 100 y escala con el zoom", () => {
    const t100 = tamanoEnCaja(apaisada, 110, 100);
    expect(t100.ancho).toBeCloseTo(220);
    expect(t100.alto).toBeCloseTo(110);
    const t200 = tamanoEnCaja(apaisada, 110, 200);
    expect(t200.ancho).toBeCloseTo(440);
    expect(t200.alto).toBeCloseTo(220);
  });
});

describe("la caja con la proporción del cuerpo", () => {
  it("la proporción sigue al cuerpo y se acota a 1:10 – 10:1", () => {
    expect(proporcionDeCuerpo(1, 1)).toBe(1);
    expect(proporcionDeCuerpo(50, 20)).toBe(2.5); // dentro del rango: tal cual
    expect(proporcionDeCuerpo(1, 4)).toBe(0.25);
    expect(proporcionDeCuerpo(255, 1)).toBe(PROPORCION_MAX);
    expect(proporcionDeCuerpo(1, 255)).toBe(1 / PROPORCION_MAX);
    expect(proporcionDeCuerpo(255, 10)).toBe(PROPORCION_MAX);
    expect(proporcionDeCuerpo(0, 0)).toBe(1);
  });

  it("la caja mide 180 px en su lado largo y el otro, proporcional", () => {
    expect(cajaDeProporcion(1)).toEqual({ ancho: 180, alto: 180 });
    expect(cajaDeProporcion(2)).toEqual({ ancho: 180, alto: 90 });
    expect(cajaDeProporcion(0.5)).toEqual({ ancho: 90, alto: 180 });
    const larga = cajaDeProporcion(proporcionDeCuerpo(255, 1));
    expect([larga.ancho, larga.alto]).toEqual([180, 18]);
    expect(cajaDeProporcion(2, 128)).toEqual({ ancho: 128, alto: 64 });
  });

  it("tamanoEnCaja cubre una caja rectangular con el zoom 100", () => {
    const t = tamanoEnCaja(apaisada, { ancho: 180, alto: 90 }, 100); // 400×200 en una caja 2:1: la cubre justo
    expect([t.ancho, t.alto]).toEqual([180, 90]);
    const alta = tamanoEnCaja(apaisada, { ancho: 90, alto: 180 }, 100); // una caja vertical: sobra por los lados
    expect([alta.ancho, alta.alto]).toEqual([360, 180]);
  });

  it("rectanguloVisible: con proporción 1 es lo de siempre y con otra, el mayor rectángulo que cabe", () => {
    const cuadrado = rectanguloVisible(apaisada, { x: 50, y: 50, zoom: 100 }, 1);
    expect(cuadrado).toEqual({ sx: 100, sy: 0, ancho: 200, alto: 200 });
    // 400×200 con caja 2:1: cabe entera
    expect(rectanguloVisible(apaisada, { x: 50, y: 50, zoom: 100 }, 2)).toEqual({ sx: 0, sy: 0, ancho: 400, alto: 200 });
    // caja vertical 1:2: un rectángulo de 100×200 y el encuadre elige dónde
    expect(rectanguloVisible(apaisada, { x: 0, y: 50, zoom: 100 }, 0.5)).toEqual({ sx: 0, sy: 0, ancho: 100, alto: 200 });
    expect(rectanguloVisible(apaisada, { x: 100, y: 50, zoom: 100 }, 0.5)).toEqual({ sx: 300, sy: 0, ancho: 100, alto: 200 });
    // más zoom: ve la mitad, centrado
    expect(rectanguloVisible(apaisada, { x: 50, y: 50, zoom: 200 }, 2)).toEqual({ sx: 100, sy: 50, ancho: 200, alto: 100 });
  });

  it("«aplastar» usa la foto entera, y desmarcarlo recupera el encuadre de antes", () => {
    const enc = { x: 20, y: 80, zoom: 250, aplastar: true };
    expect(rectanguloVisible(apaisada, enc, 0.5)).toEqual({ sx: 0, sy: 0, ancho: 400, alto: 200 });
    const sin = rectanguloVisible(apaisada, { ...enc, aplastar: false }, 0.5);
    expect(sin.ancho).toBeLessThan(400); // x, y y zoom no se perdieron
    expect(encuadreCentrado().aplastar).toBe(false);
  });
});
