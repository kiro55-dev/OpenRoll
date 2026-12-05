// Mazmorras, fase 2 (front): los velos de la niebla de un jugador ($lib/mazmorra) y «Vista jugador» del host
// ($lib/vistaJugador.svelte, con el backend falso): lee de Rust lo que ven los jugadores y filtra INSTANCIAS con ello.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { velosDeNiebla, type Mazmorra } from "$lib/mazmorra";

describe("niebla de un jugador", () => {
  it("lo explorado que no se ve se atenúa y lo oscuro que no se ve queda a oscuras", () => {
    const m: Mazmorra = {
      metros_casilla: 1.5,
      // Suelo en (0,0) y (1,0), los dos explorados; ahora solo se ve (0,0)
      suelo: [[0, 0, 1, 0x808080ff]],
      explorado: [[0, 0, 1, 1]],
      visible: [[0, 0, 0, 1]],
      // Oscuro: (0,0), que se ve (con visión nocturna), y (5,5), fuera y sin ver
      oscuro: [
        [0, 0, 0, 1],
        [5, 5, 5, 1]
      ]
    };
    const v = velosDeNiebla(m);
    expect(v.atenuado).toEqual([[0, 1, 1, 1]]);
    expect(v.oscuro).toEqual([[5, 5, 5, 1]]);
    // (0,0) solo toca lo explorado (que se recuerda): no está a media luz
    expect(v.penumbra).toEqual([]);
  });

  it("lo explorado y oscuro lleva solo el velo suave, no los dos", () => {
    const v = velosDeNiebla({
      metros_casilla: 1.5,
      suelo: [[0, 0, 1, 1]],
      explorado: [[0, 0, 1, 1]],
      oscuro: [[0, 0, 1, 1]]
    });
    expect(v.atenuado).toEqual([[0, 0, 1, 1]]);
    expect(v.oscuro).toEqual([]);
  });

  it("lo que se ve junto a una casilla a oscuras queda a media luz, salvo con un muro o una puerta cerrada en medio", () => {
    // Fila 0: (0..2) visibles; (3,0) oscura sin ver, (0,1) niebla bajo (0,0), (1,1) niebla con muro encima, (2,1) con puerta abierta
    const m: Mazmorra = {
      metros_casilla: 1.5,
      suelo: [[0, 0, 2, 1]],
      visible: [[0, 0, 2, 1]],
      oscuro: [[0, 3, 3, 1]],
      niebla: [[1, 0, 2, 1]],
      muros: [
        { borde: { x: 1, y: 1, vertical: false }, color: [0, 0, 0, 255], grosor: 2 },
        { borde: { x: 2, y: 1, vertical: false }, color: [0, 0, 0, 255], grosor: 2, puerta: true }
      ]
    };
    // (0,0) por la niebla de abajo, (2,0) por la oscura de la derecha y por la puerta abierta; (1,0) tiene un muro debajo
    expect(velosDeNiebla(m).penumbra).toEqual([
      [0, 0, 0, 1],
      [0, 2, 2, 1]
    ]);
    // Cerrada, la puerta tapa (y sin la oscura de la derecha, (2,0) ya no toca nada a oscuras)
    m.muros![1].puerta = false;
    m.oscuro = [];
    expect(velosDeNiebla(m).penumbra).toEqual([[0, 0, 0, 1]]);
  });

  it("sin nada visible, todo lo explorado se atenúa", () => {
    const v = velosDeNiebla({ metros_casilla: 1.5, suelo: [[2, 0, 3, 1]], explorado: [[2, 0, 3, 1]] });
    expect(v.atenuado).toEqual([[2, 0, 3, 1]]);
    expect(v.oscuro).toEqual([]);
  });
});

describe("Vista jugador (host)", () => {
  let vista = { zonas: [1], mapas: [{ id: 3, id_zona: 1, compartido: true }], instancias: [1] };
  let pedidas = 0;

  beforeEach(() => {
    pedidas = 0;
    vista = { zonas: [1], mapas: [{ id: 3, id_zona: 1, compartido: true }], instancias: [1] };
    vi.resetModules();
    vi.doMock("@tauri-apps/api/core", () => ({
      convertFileSrc: (p: string) => p,
      invoke: async (cmd: string) => {
        if (cmd === "obtener_vista_jugadores") {
          pedidas++;
          return structuredClone(vista);
        }
        if (cmd === "obtener_dir_datos") return "";
        return [];
      }
    }));
    vi.doMock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
  });

  const cargar = async () => {
    const { partida } = await import("$lib/partida.svelte");
    const { vistaJugador } = await import("$lib/vistaJugador.svelte");
    await new Promise((res) => setTimeout(res, 20));
    const inst = (id: number) => ({ id_instancia: id, id_mapa: 3, orden: id, coordenadas: { Casilla: { x: id, y: 0 } }, base: {} });
    partida.instancias = [inst(1), inst(2)] as never;
    return { partida, vistaJugador };
  };

  it("al activarla lee lo que ven los jugadores y solo deja en INSTANCIAS lo que tienen a la vista", async () => {
    const { partida, vistaJugador } = await cargar();
    expect(partida.instanciasVisibles.map((i) => i.id_instancia)).toEqual([1, 2]);
    await vistaJugador.alternar();
    expect(vistaJugador.activa).toBe(true);
    expect(vistaJugador.mapa(3)?.id).toBe(3);
    expect(vistaJugador.mapa(4)).toBeUndefined();
    expect(partida.instanciasVisibles.map((i) => i.id_instancia)).toEqual([1]);
    // Cambia lo que ven (la ficha 2 entra en su vista): al refrescar se ve
    vista.instancias = [1, 2];
    await vistaJugador.refrescar();
    expect(partida.instanciasVisibles.map((i) => i.id_instancia)).toEqual([1, 2]);
    // Apagada, vuelve a todo y no pide nada más
    await vistaJugador.alternar();
    const antes = pedidas;
    await vistaJugador.refrescar();
    expect(pedidas).toBe(antes);
    expect(partida.instanciasVisibles).toHaveLength(2);
  });

  it("mover una ficha vuelve a leer lo que ven los jugadores (la niebla cambia al momento)", async () => {
    const { partida, vistaJugador } = await cargar();
    await vistaJugador.alternar();
    const antes = pedidas;
    await partida.moverInstancia(1, { id_mapa: 3, casilla: { x: 4, y: 0 } });
    await new Promise((res) => setTimeout(res, 0));
    expect(pedidas).toBeGreaterThan(antes);
  });

  it("varias relecturas a la vez acaban con la última", async () => {
    const { vistaJugador } = await cargar();
    await vistaJugador.alternar();
    vista.instancias = [7];
    await Promise.all([vistaJugador.refrescar(), vistaJugador.refrescar(), vistaJugador.refrescar()]);
    expect([...vistaJugador.instancias]).toEqual([7]);
  });
});
