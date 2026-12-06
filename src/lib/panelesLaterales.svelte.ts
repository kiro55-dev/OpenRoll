// src/lib/panelesLaterales.svelte.ts
//
// El ancho de las dos barras laterales (la izquierda: zonas, mapas y banco; la derecha: «Fichas activas», parámetros y chat), que el usuario
// cambia arrastrando su borde (`DivisorPanel.svelte`). Es una preferencia de pantalla de este equipo: se recuerda en `localStorage`
// (`tamanosGuardados.ts`) y no es parte de la partida. `null` = el ancho de serie (el `clamp(...)` del CSS de cada barra).
import { guardarPanel, leerTamanos, limitarAncho } from "$lib/tamanosGuardados";

export type LadoPanel = "izquierdo" | "derecho";

export const ANCHO_MIN_PANEL = 160;
/** Lo que se le deja al tablero como mínimo cuando se ensanchan las barras. */
export const ANCHO_MIN_TABLERO = 300;
/** Ninguna barra pasa de esta parte de la ventana. */
export const FRACCION_MAX_PANEL = 0.4;

/** El ancho de serie de cada barra para una ventana de `ventana` px: el mismo `clamp(...)` que tienen en CSS. */
export function anchoDeSerie(lado: LadoPanel, ventana: number): number {
  const [min, vw, max] = lado === "izquierdo" ? [180, 0.14, 225] : [200, 0.16, 250];
  return Math.round(Math.min(max, Math.max(min, ventana * vw)));
}

/** El mayor ancho que puede tener una barra en una ventana de `ventana` px, dado el ancho `otra` de la otra. */
export function anchoMaximo(ventana: number, otra: number): number {
  return Math.max(ANCHO_MIN_PANEL, Math.min(ventana * FRACCION_MAX_PANEL, ventana - otra - ANCHO_MIN_TABLERO));
}

class PanelesLaterales {
  izquierdo = $state<number | null>(leerTamanos().paneles.izquierdo ?? null);
  derecho = $state<number | null>(leerTamanos().paneles.derecho ?? null);
  /** Se está arrastrando un borde (para que el tablero no se lleve el ratón mientras tanto). */
  arrastrando = $state(false);

  ancho(lado: LadoPanel, ventana = window.innerWidth): number {
    return this[lado] ?? anchoDeSerie(lado, ventana);
  }

  /** Pone el ancho de una barra, dentro de lo que permite la ventana. `guardar`: al soltar (mientras se arrastra no se escribe). */
  poner(lado: LadoPanel, px: number, guardar = false, ventana = window.innerWidth) {
    const otra = this.ancho(lado === "izquierdo" ? "derecho" : "izquierdo", ventana);
    this[lado] = limitarAncho(px, ANCHO_MIN_PANEL, anchoMaximo(ventana, otra));
    if (guardar) guardarPanel(lado, this[lado]);
  }

  /** Vuelve al ancho de serie. */
  restablecer(lado: LadoPanel) {
    this[lado] = null;
    guardarPanel(lado, null);
  }

  /** La ventana se ha hecho más pequeña: que las barras no se coman el tablero. */
  ajustarAVentana(ventana = window.innerWidth) {
    for (const lado of ["izquierdo", "derecho"] as const) {
      if (this[lado] === null) continue;
      const otra = this.ancho(lado === "izquierdo" ? "derecho" : "izquierdo", ventana);
      const ajustado = limitarAncho(this[lado]!, ANCHO_MIN_PANEL, anchoMaximo(ventana, otra));
      if (ajustado !== this[lado]) this[lado] = ajustado; // solo en pantalla: lo guardado sigue siendo lo que eligió
    }
  }
}

export const panelesLaterales = new PanelesLaterales();
