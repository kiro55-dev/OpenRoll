// src/lib/vistaJugador.svelte.ts
//
// «Vista jugador» (solo el host, botón abajo a la izquierda junto a ⚙): un modo VISUAL. El host ve el tablero y las listas como
// los ve un jugador cualquiera: solo los mapas compartidos, la niebla y la oscuridad de las mazmorras y sin las instancias que los
// jugadores no tienen a la vista. No cambia de identidad ni de permisos: sigue pudiendo mover fichas, tirar, abrir puertas…, y
// ve al momento cómo cambia lo que verían los jugadores. Solo pantalla: no se guarda.
//
// Los datos salen de Rust (`obtener_vista_jugadores`, lo mismo que se envía a los jugadores, para un jugador sin fichas). `partida`
// llama a `refrescar` cada vez que relee mapas o instancias.
import { invoke } from "$lib/backend";
import { esJugador } from "$lib/modo";
import type { Mapa } from "$lib/partida.svelte";

export interface VistaJugadores {
  zonas: number[];
  mapas: Mapa[];
  instancias: number[];
}

class VistaJugador {
  activa = $state(false);
  zonas = $state.raw<Set<number>>(new Set());
  mapas = $state.raw<Mapa[]>([]);
  instancias = $state.raw<Set<number>>(new Set());
  /** Una relectura en curso: si llega otra petición mientras, se repite al acabar (siempre gana la última). */
  #leyendo: Promise<void> | null = null;
  #otraVez = false;

  async alternar() {
    if (esJugador) return;
    this.activa = !this.activa;
    if (this.activa) await this.refrescar();
  }

  apagar() {
    this.activa = false;
  }

  /** El mapa tal como lo ven los jugadores (`undefined` si no lo ven). */
  mapa(id: number | null | undefined): Mapa | undefined {
    return id == null ? undefined : this.mapas.find((m) => m.id === id);
  }

  async refrescar(): Promise<void> {
    if (!this.activa || esJugador) return;
    if (this.#leyendo) {
      this.#otraVez = true;
      return this.#leyendo;
    }
    this.#leyendo = (async () => {
      do {
        this.#otraVez = false;
        try {
          const v = await invoke<VistaJugadores>("obtener_vista_jugadores");
          this.zonas = new Set(v.zonas);
          this.mapas = v.mapas;
          this.instancias = new Set(v.instancias);
        } catch (e) {
          console.error("obtener_vista_jugadores:", e);
        }
      } while (this.#otraVez);
    })();
    try {
      await this.#leyendo;
    } finally {
      this.#leyendo = null;
    }
  }
}

export const vistaJugador = new VistaJugador();

/** Se dibuja y se lista como un jugador: lo es, o es el host en «Vista jugador». */
export const comoJugador = () => esJugador || vistaJugador.activa;
