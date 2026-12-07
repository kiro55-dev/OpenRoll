// Decorados del modo creador (imágenes libres sobre el mapa): geometría pura de $lib/mazmorra, la búsqueda del banco y los stores
// (herramienta Decorado y banco de decoraciones) con el backend falso.
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  asaDeGiro,
  conDecorados,
  copiarSeleccion,
  desplazamientoParaPegar,
  seleccionDePegado,
  decoradoEnPunto,
  decoradosEnRectangulo,
  decoradosMovidos,
  escalarDecorado,
  esquinasDecorado,
  escalarLadoDecorado,
  ladosDecorado,
  girarDecorado,
  normalizarGiro,
  ordenDeDibujo,
  puntoEnDecorado,
  tamanoInicialDecorado,
  type Decorado,
  type Mazmorra
} from "$lib/mazmorra";
import { rejillaDe } from "$lib/tablero";
import { filtrarDecoraciones, nombreDeArchivo } from "$lib/decoraciones.svelte";
import { normalizarBusqueda } from "$lib/texto";

// 10 × 8 casillas de 50 px
const r = rejillaDe(500, 400, 50);
const deco = (o: Partial<Decorado> = {}): Decorado => ({ id: 1, ruta: "imagenes/a.webp", x: 2, y: 2, ancho: 2, alto: 1, rotacion: 0, opacidad: 255, orden: 0, ...o });
const mazmorra = (decorados: Decorado[]): Mazmorra => ({ suelo: [], oscuro: [], inicial: [], explorado: [], muros: [], luces: [], ocultar_fuera: false, decorados }) as unknown as Mazmorra;

describe("geometría de los decorados", () => {
  it("un punto cae dentro del rectángulo girado", () => {
    const d = deco(); // centro (100, 100), 100 × 50 px
    expect(puntoEnDecorado(d, r, 145, 100)).toBe(true);
    expect(puntoEnDecorado(d, r, 100, 130)).toBe(false);
    // Girado 90°: ahora es alto y estrecho
    const g = deco({ rotacion: 90 });
    expect(puntoEnDecorado(g, r, 145, 100)).toBe(false);
    expect(puntoEnDecorado(g, r, 100, 145)).toBe(true);
  });

  it("bajo el puntero se coge el de más arriba (orden, luego id)", () => {
    const abajo = deco({ id: 1, orden: 0 });
    const arriba = deco({ id: 2, orden: 5 });
    const m = mazmorra([arriba, abajo]);
    expect(decoradoEnPunto(m, r, 100, 100)?.id).toBe(2);
    expect(decoradoEnPunto(m, r, 400, 300)).toBeNull();
    expect(ordenDeDibujo([deco({ id: 3, orden: 1 }), deco({ id: 2, orden: 1 }), deco({ id: 9, orden: -1 })]).map((d) => d.id)).toEqual([9, 2, 3]);
  });

  it("esquinas en el sentido del reloj desde arriba a la izquierda", () => {
    const e = esquinasDecorado(deco(), r);
    expect(e.map((p) => [Math.round(p.x), Math.round(p.y)])).toEqual([
      [50, 75],
      [150, 75],
      [150, 125],
      [50, 125]
    ]);
  });

  it("el recuadro elige por el centro", () => {
    const m = mazmorra([deco({ id: 1, x: 2.5, y: 2.5 }), deco({ id: 2, x: 6.5, y: 6.5 })]);
    expect(decoradosEnRectangulo(m, 0, 0, 3, 3)).toEqual([1]);
    expect(decoradosEnRectangulo(m, 0, 0, 9, 7)).toEqual([1, 2]);
  });

  it("tamaño inicial: la proporción de la imagen con el lado largo de 2 casillas", () => {
    expect(tamanoInicialDecorado(400, 200)).toEqual({ ancho: 2, alto: 1 });
    expect(tamanoInicialDecorado(100, 300)).toEqual({ ancho: 0.667, alto: 2 });
    expect(tamanoInicialDecorado(1, 5000).ancho).toBe(0.1);
  });

  it("el giro se normaliza a [0, 360) con una décima", () => {
    expect(normalizarGiro(-90)).toBe(270);
    expect(normalizarGiro(720.04)).toBe(0);
    expect(normalizarGiro(359.97)).toBe(0);
    expect(normalizarGiro(45.26)).toBe(45.3);
  });

  it("arrastrar una esquina deja quieta la opuesta y conserva la proporción salvo con Mayús", () => {
    const d = deco(); // de (50, 75) a (150, 125)
    // Esquina de abajo a la derecha hasta (250, 125): el doble de ancho, y con la proporción también el doble de alto
    const prop = escalarDecorado(d, r, 2, { x: 250, y: 125 }, false);
    expect([prop.ancho, prop.alto]).toEqual([4, 2]);
    expect(esquinasDecorado(prop, r)[0]).toEqual({ x: 50, y: 75 });
    const libre = escalarDecorado(d, r, 2, { x: 250, y: 125 }, true);
    expect([libre.ancho, libre.alto]).toEqual([4, 1]);
    expect([libre.x, libre.y]).toEqual([3, 2]);
  });

  it("el asa del centro de un lado cambia solo ese eje y deja quieto el lado opuesto (también girado y con proporción)", () => {
    const d = deco(); // 100 × 50 px centrado en (100, 100)
    expect(ladosDecorado(d, r).map((p) => [Math.round(p.x), Math.round(p.y)])).toEqual([[100, 75], [150, 100], [100, 125], [50, 100]]);
    const ancho = escalarLadoDecorado(d, r, 1, { x: 250, y: 90 }, false);
    expect([ancho.ancho, ancho.alto, ancho.x, ancho.y]).toEqual([4, 1, 3, 2]);
    const alto = escalarLadoDecorado(d, r, 0, { x: 100, y: 25 }, false);
    expect([alto.ancho, alto.alto, alto.x, alto.y]).toEqual([2, 2, 2, 1.5]);
    const izquierda = escalarLadoDecorado(d, r, 3, { x: 0, y: 100 }, true);
    expect([izquierda.ancho, izquierda.alto]).toEqual([3, 1.5]);
    // Girado 90°: el lado «derecho» del decorado apunta hacia abajo en pantalla
    const g = escalarLadoDecorado(deco({ rotacion: 90 }), r, 1, { x: 100, y: 250 }, false);
    expect([g.ancho, g.alto, g.rotacion]).toEqual([4, 1, 90]);
  });

  it("arrastrar un lado o una esquina al otro lado de la imagen la da la vuelta (espejo) en vez de quedarse en 1 px", () => {
    const d = deco(); // de (50, 75) a (150, 125)
    // El lado derecho hasta pasar el izquierdo (x = 50): ahora ocupa de 0 a 50, con espejo horizontal
    const lado = escalarLadoDecorado(d, r, 1, { x: 0, y: 100 }, false);
    expect([lado.ancho, lado.alto, lado.x, lado.espejo_x, !!lado.espejo_y]).toEqual([1, 1, 0.5, true, false]);
    // Sin cruzar, sigue en espejo; cruzando otra vez (a la izquierda del lado fijo, x = 0), deja de estarlo
    expect(escalarLadoDecorado(lado, r, 1, { x: 200, y: 100 }, false).espejo_x).toBe(true);
    expect(escalarLadoDecorado(lado, r, 1, { x: -50, y: 100 }, false).espejo_x).toBe(false);
    // Esquina de abajo a la derecha pasando la de arriba a la izquierda: espejo en los dos ejes
    const esq = escalarDecorado(d, r, 2, { x: 0, y: 25 }, true);
    expect([esq.ancho, esq.alto, esq.espejo_x, esq.espejo_y]).toEqual([1, 1, true, true]);
    expect(esquinasDecorado(esq, r)[2]).toEqual({ x: 50, y: 75 });
  });

  it("el asa de giro está encima y girar apunta hacia el puntero (Mayús: de 15 en 15°)", () => {
    const d = deco();
    const asa = asaDeGiro(d, r, 20);
    expect([Math.round(asa.x), Math.round(asa.y)]).toEqual([100, 55]);
    expect(girarDecorado(d, r, { x: 200, y: 100 }, false).rotacion).toBe(90);
    expect(girarDecorado(d, r, { x: 200, y: 90 }, true).rotacion).toBe(90);
    expect(girarDecorado(d, r, { x: 100, y: 200 }, false).rotacion).toBe(180);
  });

  it("mover varios los desplaza juntos y ningún centro sale del mapa", () => {
    const ds = [deco({ id: 1, x: 1, y: 1 }), deco({ id: 2, x: 8, y: 5 }), deco({ id: 3, x: 5, y: 5 })];
    const movidos = decoradosMovidos(ds, new Set([1, 2]), 3.25, -0.5, r);
    // El 2 solo puede ir 2 casillas a la derecha (el mapa tiene 10 columnas): se mueven ambos 2
    expect(movidos.map((d) => [d.id, d.x, d.y])).toEqual([
      [1, 3, 0.5],
      [2, 10, 4.5]
    ]);
    const m = conDecorados(mazmorra(ds), movidos);
    expect(m.decorados?.find((d) => d.id === 3)?.x).toBe(5);
    expect(m.decorados?.find((d) => d.id === 2)?.x).toBe(10);
  });
});

describe("banco de decoraciones: búsqueda", () => {
  it("sin mayúsculas ni tildes, en orden alfabético", () => {
    const lista = [
      { id: 1, nombre: "Árbol grande", ruta: "", ancho: 1, alto: 1 },
      { id: 2, nombre: "barril", ruta: "", ancho: 1, alto: 1 },
      { id: 3, nombre: "Arbusto", ruta: "", ancho: 1, alto: 1 }
    ];
    expect(filtrarDecoraciones(lista, "arbol").map((d) => d.id)).toEqual([1]);
    expect(filtrarDecoraciones(lista, " AR ").map((d) => d.id)).toEqual([1, 3, 2]);
    expect(filtrarDecoraciones(lista, "").map((d) => d.id)).toEqual([1, 3, 2]);
    expect(normalizarBusqueda("  Ñandú   Rojo ")).toBe("nandu rojo");
  });

  it("el nombre de un archivo, sin carpeta ni extensión", () => {
    expect(nombreDeArchivo("C:\\imagenes\\Mesa de roble.png")).toBe("Mesa de roble");
    expect(nombreDeArchivo("/home/x/antorcha.anim.gif")).toBe("antorcha.anim");
    expect(nombreDeArchivo(".oculto")).toBe(".oculto");
  });
});

describe("stores con el backend falso", () => {
  let llamadas: { cmd: string; args: Record<string, unknown> }[] = [];
  let oyentes: ((e: { payload: unknown }) => void)[] = [];
  let mazmorraGuardada: Mazmorra;
  const mapa = () => ({ id: 3, id_zona: 1, ancho: 500, alto: 400, rejilla: 50, mazmorra: mazmorraGuardada });

  beforeEach(() => {
    llamadas = [];
    oyentes = [];
    mazmorraGuardada = mazmorra([deco({ id: 7, x: 2, y: 2 })]);
    vi.resetModules();
    vi.doMock("@tauri-apps/api/core", () => ({
      convertFileSrc: (s: string) => s,
      invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
        llamadas.push({ cmd, args });
        if (cmd === "editar_mazmorra") {
          const ed = args.edicion as { Decorados?: { poner: Decorado[] }; Pegar?: { decorados: Decorado[]; dx: number; dy: number } };
          for (const d of ed.Pegar?.decorados ?? []) {
            const id = Math.max(0, ...(mazmorraGuardada.decorados ?? []).map((x) => x.id)) + 1;
            mazmorraGuardada = { ...mazmorraGuardada, decorados: [...(mazmorraGuardada.decorados ?? []), { ...d, id, x: d.x + ed.Pegar!.dx, y: d.y + ed.Pegar!.dy }] };
          }
          for (const d of ed.Decorados?.poner ?? []) {
            const ds = (mazmorraGuardada.decorados ?? []).filter((x) => x.id !== d.id);
            const id = d.id || Math.max(0, ...ds.map((x) => x.id)) + 1;
            mazmorraGuardada = { ...mazmorraGuardada, decorados: [...ds, { ...d, id }] };
          }
          return mapa();
        }
        if (cmd === "obtener_decoraciones") return [{ id: 1, nombre: "Mesa", ruta: "imagenes/mesa.webp", ancho: 400, alto: 200 }];
        if (cmd === "importar_decoraciones") {
          // Rust avisa de cada una en cuanto termina
          const rutas = args.rutas as string[];
          const lote = args.lote as number;
          const resultados = rutas.map((archivo, i) =>
            archivo.includes("roto")
              ? { lote, archivo, decoracion: null, repetida: false, error: "no es una imagen" }
              : { lote, archivo, decoracion: { id: 10 + i, nombre: archivo, ruta: `imagenes/${i}.webp`, ancho: 10, alto: 10 }, repetida: false, error: null }
          );
          await new Promise((res) => setTimeout(res, 5));
          for (const res of resultados) for (const o of oyentes) o({ payload: res });
          return resultados;
        }
        if (cmd === "obtener_dir_datos") return "";
        return [];
      }
    }));
    vi.doMock("@tauri-apps/api/event", () => ({
      listen: async (_: string, f: (e: { payload: unknown }) => void) => {
        oyentes.push(f);
        return () => {};
      }
    }));
  });

  const cargar = async () => {
    const { partida } = await import("$lib/partida.svelte");
    const { modoCreador } = await import("$lib/modoCreador.svelte");
    const { decoraciones } = await import("$lib/decoraciones.svelte");
    await new Promise((res) => setTimeout(res, 20));
    partida.mapaActual = mapa() as never;
    modoCreador.activo = true;
    modoCreador.elegir("decorado");
    return { partida, modoCreador, decoraciones };
  };
  const ediciones = () => llamadas.filter((l) => l.cmd === "editar_mazmorra").map((l) => (l.args as { edicion: Record<string, unknown> }).edicion);

  it("clic elige un decorado y arrastrarlo manda UNA edición con su sitio nuevo (con decimales)", async () => {
    const { modoCreador } = await cargar();
    expect(modoCreador.presionar({ x: 100, y: 100 }, r, 0, false)).toBe(true);
    expect([...modoCreador.seleccion.decorados]).toEqual([7]);
    modoCreador.mover({ x: 135, y: 110 }, r);
    // Se ve en su sitio nuevo antes de soltar
    expect(modoCreador.mazmorra?.decorados?.[0].x).toBe(2.7);
    await modoCreador.soltar({ x: 135, y: 110 }, r);
    expect(ediciones()).toEqual([{ Decorados: { poner: [expect.objectContaining({ id: 7, x: 2.7, y: 2.2 })] } }]);
    expect(modoCreador.vistaPrevia).toBeNull();
  });

  it("un clic sin mover no manda nada; Supr borra lo elegido", async () => {
    const { modoCreador } = await cargar();
    modoCreador.presionar({ x: 100, y: 100 }, r, 0, false);
    await modoCreador.soltar({ x: 100, y: 100 }, r);
    expect(ediciones()).toEqual([]);
    await modoCreador.borrarSeleccion();
    expect(ediciones()[0]).toMatchObject({ Borrar: { decorados: [7] } });
  });

  it("la esquina del elegido cambia su tamaño y el panel cambia la opacidad", async () => {
    const { modoCreador } = await cargar();
    modoCreador.presionar({ x: 100, y: 100 }, r, 0, false);
    await modoCreador.soltar({ x: 100, y: 100 }, r);
    // Esquina de abajo a la derecha (150, 125) hasta (250, 125): sin Mayús ni la casilla de proporción, ancho y alto van libres
    modoCreador.presionar({ x: 150, y: 125 }, r, 0, false);
    await modoCreador.soltar({ x: 250, y: 125 }, r);
    expect(ediciones()[0]).toEqual({ Decorados: { poner: [expect.objectContaining({ id: 7, ancho: 4, alto: 1 })] } });
    await modoCreador.cambiarDecorado("opacidad", 0.5);
    expect(ediciones()[1]).toEqual({ Decorados: { poner: [expect.objectContaining({ id: 7, opacidad: 128 })] } });
  });

  it("una decoración armada se pone con un clic en vacío, encima de las demás, y queda elegida", async () => {
    const { modoCreador, decoraciones } = await cargar();
    await decoraciones.cargar();
    decoraciones.armar(decoraciones.lista[0]);
    modoCreador.presionar({ x: 375, y: 325 }, r, 0, false);
    await new Promise((res) => setTimeout(res, 0));
    expect(ediciones()[0]).toEqual({
      Decorados: { poner: [{ id: 0, ruta: "imagenes/mesa.webp", x: 7.5, y: 6.5, ancho: 2, alto: 1, rotacion: 0, opacidad: 255, orden: 1 }] }
    });
    expect([...modoCreador.seleccion.decorados]).toEqual([8]);
    // El clic derecho la desarma
    modoCreador.presionar({ x: 375, y: 325 }, r, 2, false);
    expect(decoraciones.armada).toBeNull();
  });

  it("copiar y pegar manda UNA edición Pegar desplazada bajo el puntero y deja lo pegado elegido", async () => {
    const { modoCreador } = await cargar();
    // Sin nada elegido no se copia nada
    expect(modoCreador.copiar()).toBe(false);
    modoCreador.presionar({ x: 100, y: 100 }, r, 0, false);
    await modoCreador.soltar({ x: 100, y: 100 }, r);
    expect(modoCreador.copiar()).toBe(true);
    modoCreador.punteroMapa = { x: 375, y: 325 }; // casilla (7, 6)
    await modoCreador.pegar(r);
    const e = ediciones().at(-1) as { Pegar: { decorados: Decorado[]; dx: number; dy: number } };
    expect(ediciones()).toHaveLength(1);
    // El decorado estaba en (2, 2): su centro (casilla 2, 2) pasa a la casilla (7, 6)
    expect([e.Pegar.dx, e.Pegar.dy]).toEqual([5, 4]);
    expect(e.Pegar.decorados.map((d) => d.id)).toEqual([7]);
    // Con otra herramienta no se pega
    modoCreador.elegir("suelo");
    expect(await modoCreador.pegar(r)).toBe(false);
  });

  it("importar muchas: «Procesando…» por cada una y aparecen al terminar; un fallo se informa", async () => {
    const { decoraciones } = await cargar();
    await decoraciones.cargar();
    const promesa = decoraciones.importar(["C:/a/uno.png", "C:/a/roto.png", "C:/a/dos.gif", "C:/a/nota.txt"]);
    expect(decoraciones.pendientes.map((p) => p.nombre)).toEqual(["uno", "roto", "dos"]);
    const r = await promesa;
    expect(r.anadidas).toBe(2);
    expect(r.fallos).toEqual(["nota: formato no admitido", "roto: no es una imagen"]);
    expect(decoraciones.pendientes).toEqual([]);
    expect(decoraciones.lista.map((d) => d.id)).toEqual([1, 10, 12]);
  });
});

describe("copiar y pegar", () => {
  const seleccion = (o: Partial<Record<"casillas" | "bordes" | "luces" | "oscuras" | "decorados", (string | number)[]>>) => ({
    casillas: new Set((o.casillas ?? []) as string[]),
    bordes: new Set((o.bordes ?? []) as string[]),
    luces: new Set((o.luces ?? []) as string[]),
    oscuras: new Set((o.oscuras ?? []) as string[]),
    decorados: new Set((o.decorados ?? []) as number[])
  });
  const m = {
    suelo: [[1, 1, 2, 7]],
    inicial: [[1, 1, 1, 1]],
    oscuro: [],
    explorado: [],
    muros: [{ borde: { x: 1, y: 1, vertical: false }, color: [0, 0, 0, 255], grosor: 3, puerta: false }],
    luces: [{ x: 2, y: 1, radio: 5 }],
    decorados: [deco({ id: 4, x: 1.5, y: 1.5 }), deco({ id: 5, x: 8, y: 6 })],
    ocultar_fuera: false
  } as unknown as Mazmorra;

  it("copia los datos de lo elegido (color, estilo de muros, radio, decorados), no los ids", () => {
    const c = copiarSeleccion(m, seleccion({ casillas: ["1,1", "2,1", "9,9"], bordes: ["1,1,h"], luces: ["2,1"], decorados: [4] }));
    expect(c.suelo).toEqual([[1, 1, 2, 7]]);
    expect(c.inicial).toEqual([[1, 1, 1, 1]]);
    expect(c.muros).toHaveLength(1);
    expect(c.luces).toEqual([{ x: 2, y: 1, radio: 5 }]);
    expect(c.decorados.map((d) => d.id)).toEqual([4]);
  });

  it("el centro de lo copiado cae en la casilla del puntero; sin puntero, una casilla abajo a la derecha", () => {
    const c = copiarSeleccion(m, seleccion({ casillas: ["1,1", "2,1"] }));
    expect(desplazamientoParaPegar(c, r, { x: 6, y: 4 })).toEqual({ dx: 4, dy: 3 });
    expect(desplazamientoParaPegar(c, r, null)).toEqual({ dx: 1, dy: 1 });
  });

  it("se recorta para no salir del mapa y es null si no cabe", () => {
    const c = copiarSeleccion(m, seleccion({ casillas: ["1,1", "2,1"], decorados: [5] }));
    // El decorado del (8, 6): como mucho 2 a la derecha y 2 abajo (el mapa tiene 10 × 8)
    expect(desplazamientoParaPegar(c, r, { x: 9, y: 7 })).toEqual({ dx: 2, dy: 2 });
    expect(desplazamientoParaPegar(c, r, { x: 0, y: 0 })).toEqual({ dx: -1, dy: -1 });
    expect(desplazamientoParaPegar(c, rejillaDe(100, 100, 50), null)).toBeNull();
  });

  it("lo pegado queda elegido en su sitio nuevo", () => {
    const c = copiarSeleccion(m, seleccion({ casillas: ["1,1", "2,1"], bordes: ["1,1,h"], luces: ["2,1"] }));
    const s = seleccionDePegado(c, 3, 2);
    expect([...s.casillas]).toEqual(["4,3", "5,3"]);
    expect([...s.bordes]).toEqual(["4,3,h"]);
    expect([...s.luces]).toEqual(["5,3"]);
  });
});
