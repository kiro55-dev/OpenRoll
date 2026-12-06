// src/lib/ajustesVista.svelte.ts
//
// Preferencias de cómo se ve la pantalla, solo de este equipo: no son parte de la partida, así que ni
// pasan por Rust ni son deltas. Se recuerdan en localStorage (si no se puede, se usan las de serie).

import { esJugador } from "$lib/modo";
import { colorAleatorio, esColor, limitarColor, type ColorMarca } from "$lib/colorMarca";
import { guardarEscalaChat, leerTamanos, limitarEscala } from "$lib/tamanosGuardados";

const CLAVE = "openroll.ajustesVista";

interface Guardado {
  edicionRejilla?: boolean;
  soloMapaActual?: boolean;
  tutoriales?: boolean;
  colorFlecha?: unknown;
  ruedaSinFoco?: boolean;
}

function leer(): Guardado {
  try {
    return JSON.parse(localStorage.getItem(CLAVE) ?? "{}") ?? {};
  } catch {
    return {};
  }
}

class AjustesVista {
  /** Si se ve la barra para editar la rejilla (arriba del tablero). La rejilla se dibuja igual. */
  edicionRejilla = $state(leer().edicionRejilla ?? true);
  /** «Fichas activas» solo enseña las instancias puestas en el tablero del mapa abierto. Un jugador siempre lo lleva
   *  activo y no lo puede cambiar (sus fichas de otros mapas no salen, pero puede poner la suya en el mapa que ve). */
  soloMapaActual = $state(esJugador || (leer().soloMapaActual ?? false));

  /** Si se enseñan los mensajes de ayuda al pasar el ratón por encima (host y jugadores lo eligen por separado). */
  tutoriales = $state(leer().tutoriales ?? true);

  /**
   * El color de MI flecha y de MI ping en el tablero (los demás los ven así). La primera vez se sortea y se recuerda en
   * este equipo, como el resto de preferencias de pantalla: el host y cada jugador tienen el suyo.
   */
  colorFlecha = $state<ColorMarca>(esColor(leer().colorFlecha) ? (leer().colorFlecha as ColorMarca) : colorAleatorio());

  /**
   * Si la rueda del ratón cambia los campos numéricos de la ventana de una ficha con solo pasar por encima. Por defecto NO: hace falta
   * hacer clic en el campo (tener el foco), así hacer scroll por la ventana no cambia ningún valor sin querer. Preferencia de este equipo.
   */
  ruedaSinFoco = $state(leer().ruedaSinFoco ?? false);

  /** El tamaño del texto del chat de dados (1 = el de serie), que se cambia con Ctrl + rueda sobre el chat. Se guarda con los demás tamaños. */
  escalaChat = $state(leerTamanos().chat ?? 1);

  /** Cambia la escala del chat en `pasos` décimas (positivo agranda). */
  cambiarEscalaChat(pasos: number) {
    this.#ponerEscalaChat(this.escalaChat + pasos / 10);
  }

  restablecerEscalaChat() {
    this.#ponerEscalaChat(1);
  }

  #ponerEscalaChat(v: number) {
    this.escalaChat = limitarEscala(v);
    guardarEscalaChat(this.escalaChat);
  }

  constructor() {
    // Recién sorteado: que se quede el mismo la próxima vez
    if (!esColor(leer().colorFlecha)) this.#guardar();
  }

  /** Cambia el color de mi flecha (cada canal se deja entre 0 y 255). */
  cambiarColorFlecha(c: readonly number[]) {
    this.colorFlecha = limitarColor(c);
    this.#guardar();
  }

  /** Sortea otro color. */
  colorFlechaAleatorio() {
    this.cambiarColorFlecha(colorAleatorio());
  }

  alternarRuedaSinFoco() {
    this.ruedaSinFoco = !this.ruedaSinFoco;
    this.#guardar();
  }

  alternarTutoriales() {
    this.tutoriales = !this.tutoriales;
    this.#guardar();
  }

  alternarEdicionRejilla() {
    this.edicionRejilla = !this.edicionRejilla;
    this.#guardar();
  }

  alternarSoloMapaActual() {
    if (esJugador) return;
    this.soloMapaActual = !this.soloMapaActual;
    this.#guardar();
  }

  #guardar() {
    try {
      const guardado: Guardado = {
        edicionRejilla: this.edicionRejilla,
        soloMapaActual: this.soloMapaActual,
        tutoriales: this.tutoriales,
        colorFlecha: [...this.colorFlecha],
        ruedaSinFoco: this.ruedaSinFoco
      };
      localStorage.setItem(CLAVE, JSON.stringify(guardado));
    } catch {
      // Sin almacenamiento (ventana privada, tests...): solo dura esta sesión
    }
  }
}

export const ajustesVista = new AjustesVista();

/** Para el atributo `title` de los mensajes de ayuda: sin tutoriales no hay mensaje. */
export function ayuda(texto: string | undefined): string | undefined {
  return ajustesVista.tutoriales ? texto : undefined;
}
