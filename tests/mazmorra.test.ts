// Mazmorras del modo creador: geometría pura ($lib/mazmorra, $lib/dibujoMazmorra) y el store del modo creador (un trazo = una
// sola edición a Rust, con el backend falso).
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  enLoDescubierto,
  puertaEn,
  tramosDePuertas,
  type Muro,
  bordeMasCercano,
  lineaRectaBordes,
  lineaRectaCasillas,
  bordesDentro,
  capaDeCasillas,
  capaDeDensa,
  claveBorde,
  claveCasilla,
  conEstilo,
  contar,
  densa,
  desempaquetar,
  empaquetar,
  estiloComun,
  hexDe,
  partesSeleccion,
  rangoDeMovimiento,
  seleccionMovida,
  soloTipo,
  perimetro,
  rejillaAdmiteMazmorra,
  type Mazmorra
} from "$lib/mazmorra";
import { cajaContenida, cajaSobreMiniatura } from "$lib/dibujoMazmorra";
import { rejillaDe } from "$lib/tablero";

/** 10×8 casillas de 50 px. */
const r = rejillaDe(500, 400, 50);

describe("capas en tramos", () => {
  it("las casillas se juntan en tramos por fila, como en Rust", () => {
    const capa = capaDeCasillas([[3, 1], [2, 1], [4, 1], [7, 1], [0, 2], [2, 1]]);
    expect(capa).toEqual([[1, 2, 4, 1], [1, 7, 7, 1], [2, 0, 0, 1]]);
    expect(contar(capa)).toBe(5);
    expect([...densa(capa).keys()]).toEqual(["2,1", "3,1", "4,1", "7,1", "0,2"]);
  });

  it("los colores se empaquetan como un u32 sin signo (igual que u32::from_be_bytes)", () => {
    const v = empaquetar([255, 128, 0, 200]);
    expect(v).toBe(0xff8000c8);
    expect(desempaquetar(v)).toEqual([255, 128, 0, 200]);
  });
});

describe("bordes", () => {
  it("el borde más cercano al puntero y a qué distancia está", () => {
    // Justo en la línea vertical x = 2 (100 px), a media altura de la fila 1
    const b = bordeMasCercano(r, 101, 75);
    expect(b?.borde).toEqual({ x: 2, y: 1, vertical: true });
    expect(b?.distancia).toBeCloseTo(0.02);
    // Cerca de la línea horizontal y = 3 (150 px), en la columna 4
    expect(bordeMasCercano(r, 225, 148)?.borde).toEqual({ x: 4, y: 3, vertical: false });
    // El borde derecho y el de abajo del mapa también cuentan
    expect(bordeMasCercano(r, 499, 20)?.borde).toEqual({ x: 10, y: 0, vertical: true });
    expect(bordeMasCercano(r, 20, 400)?.borde).toEqual({ x: 0, y: 8, vertical: false });
    expect(bordeMasCercano(r, -5, 10)).toBeNull();
  });

  it("con Mayús el trazo es una línea recta en el eje dominante", () => {
    expect(lineaRectaCasillas({ x: 1, y: 2 }, { x: 4, y: 3 })).toEqual([{ x: 1, y: 2 }, { x: 2, y: 2 }, { x: 3, y: 2 }, { x: 4, y: 2 }]);
    expect(lineaRectaCasillas({ x: 4, y: 2 }, { x: 3, y: 0 })).toEqual([{ x: 4, y: 0 }, { x: 4, y: 1 }, { x: 4, y: 2 }]);
    // Casillas de 50 px: de (60, 52) a (180, 70) = horizontal sobre la línea y = 1 (50 px), columnas 1 a 3
    expect(lineaRectaBordes(r, { x: 60, y: 52 }, { x: 180, y: 70 })).toEqual([
      { x: 1, y: 1, vertical: false },
      { x: 2, y: 1, vertical: false },
      { x: 3, y: 1, vertical: false }
    ]);
    // Vertical sobre la línea x = 2 (100 px), filas 1 a 3
    expect(lineaRectaBordes(r, { x: 98, y: 60 }, { x: 110, y: 180 }).map((b) => [b.x, b.y, b.vertical])).toEqual([
      [2, 1, true],
      [2, 2, true],
      [2, 3, true]
    ]);
  });

  it("al trazar solo cuenta el centro del borde: cerca de una esquina no toca los perpendiculares", () => {
    // Casillas de 50 px. Cerca de la esquina (100, 50): el borde vertical x = 2 sería el más cercano, pero está en su extremo
    expect(bordeMasCercano(r, 101, 52)).not.toBeNull();
    expect(bordeMasCercano(r, 101, 52, true)).toBeNull();
    // En el centro de la fila 1 sí
    expect(bordeMasCercano(r, 101, 75, true)?.borde).toEqual({ x: 2, y: 1, vertical: true });
    // Siguiendo la línea horizontal y = 50 con un pequeño temblor, solo salen bordes horizontales
    for (let x = 5; x < 245; x += 2) {
      const b = bordeMasCercano(r, x, 50 + (x % 6) - 3, true);
      if (b) expect(b.borde.vertical).toBe(false);
    }
  });

  it("perímetro y bordes de dentro de un rectángulo (esquinas en cualquier orden)", () => {
    const p = perimetro({ x: 3, y: 2 }, { x: 1, y: 1 }).map(claveBorde).sort();
    // 3×2: 2·(3+2) = 10 bordes
    expect(p).toHaveLength(10);
    expect(p).toContain("1,1,h");
    expect(p).toContain("4,2,v");
    expect(p).not.toContain("2,2,h");
    // Dentro: 3 filas de horizontales × 3 + 2 filas de verticales × 4
    expect(bordesDentro({ x: 1, y: 1 }, { x: 3, y: 2 })).toHaveLength(17);
  });
});

describe("estilo común de lo seleccionado (como en Word)", () => {
  const m: Mazmorra = {
    suelo: [[0, 0, 1, empaquetar([255, 0, 0, 255])], [1, 0, 0, empaquetar([0, 0, 255, 128])]],
    muros: [
      { borde: { x: 0, y: 0, vertical: false }, color: [255, 0, 0, 255], grosor: 4 },
      { borde: { x: 1, y: 0, vertical: false }, color: [255, 0, 0, 255], grosor: 6 }
    ],
    luces: [{ x: 5, y: 5, radio: 9 }]
  };
  const sel = (casillas: string[], bordes: string[] = [], luces: string[] = [], oscuras: string[] = []) => ({ casillas: new Set(casillas), bordes: new Set(bordes), luces: new Set(luces), oscuras: new Set(oscuras), decorados: new Set<number>() });

  it("un valor si todo lo elegido lo comparte; null si hay varios", () => {
    expect(estiloComun(m, sel(["0,0", "1,0"], ["0,0,h"]))).toEqual({ color: "#ff0000", opacidad: 1, grosor: 4, radio: null });
    const mezcla = estiloComun(m, sel(["0,0", "0,1"], ["0,0,h", "1,0,h"], [claveCasilla(5, 5)]));
    expect(mezcla).toEqual({ color: null, opacidad: null, grosor: null, radio: 9 });
    // Una casilla sin suelo no cuenta
    expect(estiloComun(m, sel(["9,9"])).color).toBeNull();
  });

  it("cada tipo elegido tiene su propio estilo: soloTipo deja solo ese tipo", () => {
    const con: Mazmorra = { ...m, muros: [...(m.muros ?? []), { borde: { x: 2, y: 0, vertical: false }, color: [0, 0, 255, 255], grosor: 2, puerta: false }], oscuro: [[3, 0, 1, 1]] };
    const todo = sel(["0,0", "1,0", "9,9"], ["0,0,h", "1,0,h", "2,0,h"], [claveCasilla(5, 5)], ["0,3", "1,3", "5,5"]);
    expect([...soloTipo(con, todo, "suelo").casillas]).toEqual(["0,0", "1,0"]);
    expect([...soloTipo(con, todo, "muros").bordes]).toEqual(["0,0,h", "1,0,h"]);
    expect([...soloTipo(con, todo, "puertas").bordes]).toEqual(["2,0,h"]);
    expect([...soloTipo(con, todo, "luces").luces]).toEqual(["5,5"]);
    expect(estiloComun(con, soloTipo(con, todo, "puertas"))).toMatchObject({ color: "#0000ff", grosor: 2 });
    // Un cambio sobre las puertas no toca el suelo ni los muros
    const n = conEstilo(con, soloTipo(con, todo, "puertas"), { color: [0, 255, 0] });
    expect(n.muros?.map((w) => hexDe(w.color))).toEqual(["#ff0000", "#ff0000", "#00ff00"]);
    expect(densa(n.suelo).get("0,0")).toBe(empaquetar([255, 0, 0, 255]));
    // Y la parte que va a Rust incluye las casillas oscuras que existen
    expect(partesSeleccion(con, todo).oscuras).toEqual([[3, 0, 1, 1]]);
  });

  it("lo elegido se puede mover hasta el borde del mapa y la selección lo sigue", () => {
    const r = { columnas: 10, filas: 8 };
    const s = sel(["0,0", "1,0"], ["1,0,h"], [claveCasilla(5, 5)]);
    expect(rangoDeMovimiento(m, r, s)).toEqual({ dxMin: 0, dxMax: 4, dyMin: 0, dyMax: 2 });
    const movida = seleccionMovida(m, s, 2, 1);
    expect([...movida.casillas]).toEqual(["2,1", "3,1"]);
    expect([...movida.bordes]).toEqual(["3,1,h"]);
    expect([...movida.luces]).toEqual(["7,6"]);
  });

  it("la opacidad es solo del suelo: la de un muro no cuenta", () => {
    const viejo: Mazmorra = { ...m, muros: [{ borde: { x: 0, y: 0, vertical: false }, color: [255, 0, 0, 40], grosor: 4 }] };
    expect(estiloComun(viejo, sel(["0,0"], ["0,0,h"]))).toMatchObject({ color: "#ff0000", opacidad: 1 });
    expect(estiloComun(viejo, sel([], ["0,0,h"])).opacidad).toBeNull();
  });

  it("la vista previa cambia el suelo y los muros elegidos como Rust (los muros, opacos)", () => {
    const s = sel(["0,0"], ["0,0,h"], [claveCasilla(5, 5)]);
    const n = conEstilo(m, s, { color: [0, 255, 0], opacidad: 51 });
    expect(densa(n.suelo).get("0,0")).toBe(empaquetar([0, 255, 0, 51]));
    expect(densa(n.suelo).get("1,0")).toBe(empaquetar([255, 0, 0, 255]));
    expect(n.muros?.[0].color).toEqual([0, 255, 0, 255]);
    expect(n.muros?.[1].color).toEqual([255, 0, 0, 255]);
    expect(conEstilo(m, s, { grosor: 9, radio: 3 })).toMatchObject({ muros: [{ grosor: 9 }, { grosor: 6 }], luces: [{ radio: 3 }] });
    // El original no se toca
    expect(densa(m.suelo).get("0,0")).toBe(empaquetar([255, 0, 0, 255]));
  });

  it("de casillas sueltas a tramos, juntando solo las del mismo valor", () => {
    const d = new Map([["0,0", 5], ["1,0", 5], ["2,0", 7], ["0,1", 5]]);
    expect(capaDeDensa(d)).toEqual([[0, 0, 1, 5], [0, 2, 2, 7], [1, 0, 0, 5]]);
  });
});

describe("miniatura del mapa", () => {
  it("con imagen: el mapa entero queda donde lo deja el doble recorte (16:9 y luego el cover)", () => {
    // Un mapa 16:9 en un hueco de 160×36: sobra alto, se recorta arriba y abajo
    const c = cajaSobreMiniatura(1600, 900, 160, 36);
    expect(c.w).toBeCloseTo(160);
    expect(c.h).toBeCloseTo(90);
    expect(c.y).toBeCloseTo(-27);
    expect(c.x).toBeCloseTo(0);
  });

  it("sin imagen: el mapa entero, centrado", () => {
    expect(cajaContenida(1000, 1000, 100, 36)).toEqual({ x: 32, y: 0, w: 36, h: 36 });
  });

  it("un mapa con demasiadas casillas no admite mazmorra", () => {
    expect(rejillaAdmiteMazmorra(r)).toBe(true);
    expect(rejillaAdmiteMazmorra(rejillaDe(16000, 16000, 5))).toBe(false);
  });
});

describe("modo creador", () => {
  let llamadas: { cmd: string; args: Record<string, unknown> }[] = [];

  beforeEach(() => {
    llamadas = [];
    vi.resetModules();
    vi.doMock("@tauri-apps/api/core", () => ({
      convertFileSrc: (s: string) => s,
      invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
        llamadas.push({ cmd, args });
        if (cmd === "editar_mazmorra") return { id: 3, id_zona: 1, ancho: 500, alto: 400, rejilla: 50, mazmorra: null };
        if (cmd === "obtener_dir_datos") return "";
        return [];
      }
    }));
    vi.doMock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
  });

  const cargar = async () => {
    const { partida } = await import("$lib/partida.svelte");
    const { modoCreador } = await import("$lib/modoCreador.svelte");
    await new Promise((res) => setTimeout(res, 20));
    partida.mapaActual = { id: 3, id_zona: 1, ancho: 500, alto: 400, rejilla: 50, mazmorra: null } as never;
    modoCreador.activo = true;
    return { partida, modoCreador };
  };
  const ediciones = () => llamadas.filter((l) => l.cmd === "editar_mazmorra").map((l) => l.args);
  // Centro de la casilla (x, y) en px del mapa
  const en = (x: number, y: number) => ({ x: x * 50 + 25, y: y * 50 + 25 });

  it("arrastrar pinta todas las casillas del camino y manda UNA edición al soltar", async () => {
    const { modoCreador } = await cargar();
    modoCreador.elegir("suelo");
    expect(modoCreador.presionar(en(1, 1), r, 0, false)).toBe(true);
    modoCreador.mover(en(4, 1), r);
    expect(modoCreador.vistaTrazo()?.casillas).toHaveLength(4);
    await modoCreador.soltar(en(4, 1), r);
    expect(ediciones()).toHaveLength(1);
    const e = ediciones()[0] as { idMapa: number; edicion: { Suelo: { casillas: unknown; color: number[] } } };
    expect(e.idMapa).toBe(3);
    expect(e.edicion.Suelo.casillas).toEqual([[1, 1, 4, 1]]);
    expect(e.edicion.Suelo.color).toEqual([0x6b, 0x5b, 0x45, 255]);
    expect(modoCreador.vistaTrazo()).toBeNull();
  });

  it("el derecho quita, y Ctrl + arrastrar con muros pone el contorno del rectángulo", async () => {
    const { modoCreador } = await cargar();
    modoCreador.elegir("oscuridad");
    modoCreador.presionar(en(0, 0), r, 2, false);
    await modoCreador.soltar(en(0, 0), r);
    expect(ediciones()[0]).toMatchObject({ edicion: { Oscuridad: { casillas: [[0, 0, 0, 1]], oscuro: false } } });

    modoCreador.elegir("muros");
    modoCreador.presionar(en(1, 1), r, 0, true);
    modoCreador.mover(en(2, 2), r);
    await modoCreador.soltar(en(2, 2), r);
    const muros = (ediciones()[1] as { edicion: { Muros: { bordes: unknown[]; estilo: unknown } } }).edicion.Muros;
    expect(muros.bordes).toHaveLength(8);
    expect(muros.estilo).not.toBeNull();
  });

  it("con varios valores elegidos, cambiar el color se aplica a toda la selección", async () => {
    const { partida, modoCreador } = await cargar();
    partida.mapaActual = {
      id: 3, id_zona: 1, ancho: 500, alto: 400, rejilla: 50,
      mazmorra: { suelo: [[0, 0, 0, empaquetar([1, 2, 3, 255])], [0, 1, 1, empaquetar([9, 9, 9, 255])]] }
    } as never;
    modoCreador.elegir("seleccion");
    modoCreador.presionar({ x: 2, y: 2 }, r, 0, false);
    modoCreador.mover(en(1, 0), r);
    await modoCreador.soltar(en(1, 0), r);
    expect([...modoCreador.seleccion.casillas]).toEqual(["0,0", "1,0"]);
    expect(modoCreador.controles.color).toBeNull();
    await modoCreador.cambiarColor("#ff0000");
    expect(ediciones()[0]).toMatchObject({ edicion: { Estilo: { casillas: [[0, 0, 1, 1]], cambio: { color: [255, 0, 0] } } } });
  });

  it("arrastrar la opacidad se ve al momento sin mandar nada; al soltarla se manda y la selección se queda", async () => {
    const { partida, modoCreador } = await cargar();
    const mazmorra = { suelo: [[0, 0, 1, empaquetar([1, 2, 3, 255])]] };
    partida.mapaActual = { id: 3, id_zona: 1, ancho: 500, alto: 400, rejilla: 50, mazmorra } as never;
    modoCreador.elegir("seleccion");
    modoCreador.presionar({ x: 2, y: 2 }, r, 0, false);
    await modoCreador.soltar({ x: 2, y: 2 }, r);
    expect([...modoCreador.seleccion.casillas]).toEqual(["0,0"]);

    modoCreador.previsualizar("opacidad", 0.2);
    expect(ediciones()).toHaveLength(0);
    expect(densa(modoCreador.mazmorra?.suelo).get("0,0")).toBe(empaquetar([1, 2, 3, 51]));
    expect(densa(modoCreador.mazmorra?.suelo).get("1,0")).toBe(empaquetar([1, 2, 3, 255]));
    expect(modoCreador.controles.opacidad).toBeCloseTo(0.2);

    await modoCreador.cambiar("opacidad", 0.2);
    expect(ediciones()[0]).toMatchObject({ edicion: { Estilo: { casillas: [[0, 0, 0, 1]], cambio: { opacidad: 51 } } } });
    expect(modoCreador.vistaPrevia).toBeNull();
    expect([...modoCreador.seleccion.casillas]).toEqual(["0,0"]);
    // Otro cambio detrás, sin volver a seleccionar (el backend falso devuelve el mapa sin mazmorra: se le vuelve a poner)
    partida.mapaActual = { id: 3, id_zona: 1, ancho: 500, alto: 400, rejilla: 50, mazmorra } as never;
    await modoCreador.cambiarColor("#00ff00");
    expect(ediciones()[1]).toMatchObject({ edicion: { Estilo: { casillas: [[0, 0, 0, 1]], cambio: { color: [0, 255, 0] } } } });
  });

  it("sin selección, los controles cambian el estilo de la herramienta; los muros nuevos son opacos", async () => {
    const { modoCreador } = await cargar();
    modoCreador.elegir("suelo");
    modoCreador.previsualizar("opacidad", 0.5);
    expect(modoCreador.estiloSuelo.opacidad).toBeCloseTo(0.502, 2);
    modoCreador.elegir("muros");
    expect(modoCreador.controles.ver.opacidad).toBe(false);
    modoCreador.previsualizar("color", "#102030");
    expect(modoCreador.estiloDeMuro.color).toEqual([16, 32, 48, 255]);
    expect(ediciones()).toHaveLength(0);
  });

  it("negro fuera de la mazmorra es una edición del mapa", async () => {
    const { modoCreador } = await cargar();
    await modoCreador.cambiarOcultarFuera(true);
    expect(ediciones()[0]).toMatchObject({ idMapa: 3, edicion: { OcultarFuera: true } });
  });
});

describe("puertas y lo descubierto", () => {
  // 10×8 casillas de 50 px
  const r = rejillaDe(500, 400, 50);
  const pared = (x: number, y: number, puerta?: boolean): Muro => ({ borde: { x, y, vertical: true }, color: [0, 0, 0, 255], grosor: 4, puerta: puerta ?? null });

  it("los bordes de puerta seguidos en la misma línea y en el mismo estado son una sola puerta", () => {
    const muros = [pared(5, 0), pared(5, 2, false), pared(5, 3, false), pared(5, 4, true), pared(7, 3, false)];
    expect(tramosDePuertas(muros)).toEqual([
      { vertical: true, linea: 5, desde: 2, hasta: 3, abierta: false, grosor: 4, color: [0, 0, 0, 255], atras: false, candado: false },
      { vertical: true, linea: 5, desde: 4, hasta: 4, abierta: true, grosor: 4, color: [0, 0, 0, 255], atras: false, candado: false },
      { vertical: true, linea: 7, desde: 3, hasta: 3, abierta: false, grosor: 4, color: [0, 0, 0, 255], atras: false, candado: false }
    ]);
  });

  it("un clic en la línea o en una casilla de al lado elige la puerta; en otra casilla, ninguna", () => {
    const m: Mazmorra = { muros: [pared(5, 2, false)] };
    const puerta = { x: 5, y: 2, vertical: true };
    expect(puertaEn(m, r, { x: 251, y: 125 })).toEqual(puerta);
    expect(puertaEn(m, r, { x: 210, y: 110 })).toEqual(puerta);
    expect(puertaEn(m, r, { x: 290, y: 140 })).toEqual(puerta);
    expect(puertaEn(m, r, { x: 160, y: 125 })).toBeNull();
    expect(puertaEn({ muros: [pared(5, 2)] }, r, { x: 251, y: 125 })).toBeNull();
  });

  it("con «negro fuera», un jugador solo pone fichas sobre el suelo descubierto (explorado o visible)", () => {
    // Fila 0 explorada, fila 1 visible ahora; (3,0) solo se ve en parte: llega su suelo pero no cuenta
    const m: Mazmorra = {
      suelo: [[0, 0, 3, 1], [1, 0, 2, 1]],
      explorado: [[0, 0, 2, 1]],
      visible: [[1, 0, 2, 1]],
      parcial: [[0, 3, 3, 40]],
      ocultar_fuera: true
    };
    expect(enLoDescubierto(m, { x: 3, y: 0 }, [1, 1])).toBe(false);
    expect(enLoDescubierto(m, { x: 1, y: 0 }, [1, 1])).toBe(true);
    expect(enLoDescubierto(m, { x: 0, y: 0 }, [2, 2])).toBe(true);
    expect(enLoDescubierto(m, { x: 2, y: 1 }, [2, 2])).toBe(false);
    expect(enLoDescubierto(m, { x: 5, y: 5 }, [1, 1])).toBe(false);
    expect(enLoDescubierto({ ...m, ocultar_fuera: false }, { x: 5, y: 5 }, [1, 1])).toBe(true);
    expect(enLoDescubierto(null, { x: 5, y: 5 }, [1, 1])).toBe(true);
  });
});

describe("candado de las puertas", () => {
  const muro = (x: number, y: number, extra: object = {}) => ({ borde: { x, y, vertical: true }, color: [0, 0, 0, 255] as [number, number, number, number], grosor: 3, ...extra });

  it("tramosDePuertas no une tramos con y sin candado", async () => {
    const { tramosDePuertas } = await import("../src/lib/mazmorra");
    const t = tramosDePuertas([muro(5, 1, { puerta: false, candado: true }), muro(5, 2, { puerta: false, candado: true }), muro(5, 3, { puerta: false })]);
    expect(t.map((x) => [x.desde, x.hasta, x.candado])).toEqual([[1, 2, true], [3, 3, false]]);
  });

  it("un clic con Puertas sobre una puerta existente alterna su candado; en otro sitio no", async () => {
    const { candadoDeClic, tieneCandado } = await import("../src/lib/mazmorra");
    const sin = { muros: [muro(5, 1, { puerta: false }), muro(5, 2)] } as any;
    const con = { muros: [muro(5, 1, { puerta: false, candado: true })] } as any;
    const b = (y: number) => ({ x: 5, y, vertical: true });
    expect(candadoDeClic(sin, [b(1)])).toEqual({ Candado: { bordes: [b(1)], candado: true } });
    expect(candadoDeClic(con, [b(1)])).toEqual({ Candado: { bordes: [b(1)], candado: false } });
    expect(candadoDeClic(sin, [b(2)])).toBeNull(); // un muro, no una puerta
    expect(candadoDeClic(sin, [b(7)])).toBeNull(); // nada
    expect(candadoDeClic(sin, [b(1), b(2)])).toBeNull(); // varios bordes: poner puertas
    expect(tieneCandado(con, b(1))).toBe(true);
    expect(tieneCandado(sin, b(1))).toBe(false);
  });
});
