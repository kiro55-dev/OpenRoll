// src/lib/arrastreFicha.svelte.ts
//
// Arrastrar fichas entre el banco, el tablero y «Fichas activas». Va con eventos de puntero y no con
// el drag & drop HTML5: en Windows, Tauri se queda esos eventos para su drop de archivos.
//
// Cada panel que admite fichas lleva `data-destino="tablero" | "activas" | "banco"`; al soltar se
// mira qué hay bajo el cursor. El tablero, además, registra cómo pasar el cursor a una casilla, y
// las tarjetas de «Fichas activas» llevan `data-indice` para reordenarlas.
// Qué hacer en cada caso lo decide `accionAlSoltar` (pura, con tests); las reglas finas (ficha
// única, casilla encajada...) las aplica Rust.
import { partida, reordenarConOcultas, type Destino, type DestinoMapa, type Entidad, type Instancia } from "$lib/partida.svelte";
import { ladosInstancia, tamanoCuerpo, type Lados } from "$lib/tablero";
import { esJugador } from "$lib/modo";
import { grupoDe } from "$lib/batalla";

/**
 * Lo que se arrastra: una ficha del banco, varias (selección con Ctrl) o una instancia (y de dónde se
 * cogió). En el tablero, `grupo` son todas las seleccionadas de ese mapa que se arrastran con ella
 * (incluida ella): se mueven juntas conservando sus distancias.
 */
export type OrigenArrastre =
  | { entidad: Entidad }
  | { entidades: Entidad[] }
  | { instancia: Instancia; desde: "activas" | "tablero"; grupo?: Instancia[] };
/** `mapa`: la tarjeta de un mapa de la lista MAPAS (solo el host): lo soltado queda asignado a ese mapa sin casilla. */
export type ZonaDestino = "tablero" | "activas" | "banco" | "mapa";

export type AccionArrastre =
  | { tipo: "instanciar"; idEntidad: number; destino: Destino | DestinoMapa | null; oculto?: boolean }
  | { tipo: "instanciarVarias"; idsEntidades: number[]; destino: Destino | DestinoMapa | null; oculto?: boolean }
  | { tipo: "aMapa"; ids: number[]; idMapa: number }
  | { tipo: "mover"; idInstancia: number; destino: Destino }
  | { tipo: "moverVarias"; ids: number[]; idMapa: number; dx: number; dy: number }
  | { tipo: "quitarDelTablero"; idInstancia: number }
  | { tipo: "quitarVariasDelTablero"; ids: number[] }
  | { tipo: "borrar"; idInstancia: number }
  | { tipo: "borrarVarias"; ids: number[] }
  | { tipo: "reordenar"; ids: number[] }
  | { tipo: "aGrupo"; ids: number[]; idGrupo: number };

/** Las instancias que se arrastran juntas (solo una si no hay grupo). */
export function instanciasArrastradas(origen: OrigenArrastre): Instancia[] {
  if (!("instancia" in origen)) return [];
  return origen.grupo && origen.grupo.length > 1 ? origen.grupo : [origen.instancia];
}

/** Ids de «Fichas activas» con `id` movido a la posición `indice`. */
export function moverEnLista(ids: readonly number[], id: number, indice: number): number[] {
  const resto = ids.filter((x) => x !== id);
  const i = Math.max(0, Math.min(indice, resto.length));
  return [...resto.slice(0, i), id, ...resto.slice(i)];
}

/**
 * Qué pasa al soltar `origen` sobre `zona`. `casilla` es el destino en el tablero (null si el
 * cursor no está sobre el mapa abierto); `orden` (ids de «Fichas activas») e `indice` (posición
 * bajo el cursor en esa lista), para reordenar.
 *
 * | origen \ zona          | tablero              | activas                | banco        |
 * | ficha del banco        | instanciar ahí       | instanciar sin casilla | nada         |
 * | varias del banco       | en cuadrícula        | todas sin casilla      | nada         |
 * | instancia del tablero  | mover ahí            | quitar del tablero     | borrar       |
 * | grupo del tablero      | moverlas juntas      | quitarlas del tablero  | borrarlas    |
 *
 * Zona `mapa` (tarjeta de la lista MAPAS, `idMapa`): una o varias del banco → instanciar en ese mapa sin casilla; una
 * instancia o su grupo → `aMapa` (salen del tablero, siguen en la lista).
 * | instancia de activas   | mover ahí            | reordenar              | borrar       |
 *
 * Con un grupo, el desplazamiento es el de la ficha cogida: de su casilla a `casilla`.
 * `oculto` (solo el host, arrastrando desde el banco con el botón derecho): lo que se instancia nace oculto.
 */
export function accionAlSoltar(
  origen: OrigenArrastre,
  zona: ZonaDestino | null,
  casilla: Destino | null,
  orden: readonly number[] = [],
  indice: number | null = null,
  oculto = false,
  /** Solo en una batalla con cajas: la caja bajo el cursor (`destino`; 0 = «No participa»), la de la ficha cogida (`origen`) y las
   *  que se llevan (`ids`). Soltar en otra caja cambia de grupo en vez de reordenar. */
  cajas: { destino: number | null; origen: number; ids: number[] } | null = null,
  /** Solo con la zona `mapa`: la tarjeta de mapa bajo el cursor. */
  idMapa: number | null = null
): AccionArrastre | null {
  if (zona === "mapa") {
    // Asignado a ese mapa sin casilla: del banco se crea así; una instancia (o su grupo) deja el tablero y se queda en la lista
    if (idMapa === null) return null;
    const sinCasilla: DestinoMapa = { id_mapa: idMapa, casilla: null };
    if ("entidad" in origen) return { tipo: "instanciar", idEntidad: origen.entidad.id, destino: sinCasilla, ...(oculto && { oculto }) };
    if ("entidades" in origen) return { tipo: "instanciarVarias", idsEntidades: origen.entidades.map((e) => e.id), destino: sinCasilla, ...(oculto && { oculto }) };
    return { tipo: "aMapa", ids: instanciasArrastradas(origen).map((i) => i.id_instancia), idMapa };
  }
  if ("entidad" in origen) {
    const idEntidad = origen.entidad.id;
    if (zona === "tablero") return casilla ? { tipo: "instanciar", idEntidad, destino: casilla, ...(oculto && { oculto }) } : null;
    if (zona === "activas") return { tipo: "instanciar", idEntidad, destino: null, ...(oculto && { oculto }) };
    return null;
  }
  if ("entidades" in origen) {
    const idsEntidades = origen.entidades.map((e) => e.id);
    if (zona === "tablero") return casilla ? { tipo: "instanciarVarias", idsEntidades, destino: casilla, ...(oculto && { oculto }) } : null;
    if (zona === "activas") return { tipo: "instanciarVarias", idsEntidades, destino: null, ...(oculto && { oculto }) };
    return null;
  }
  const { id_instancia: idInstancia, coordenadas } = origen.instancia;
  const grupo = instanciasArrastradas(origen);
  if (grupo.length > 1) {
    const ids = grupo.map((i) => i.id_instancia);
    if (zona === "banco") return { tipo: "borrarVarias", ids };
    if (zona === "activas") return { tipo: "quitarVariasDelTablero", ids };
    if (zona !== "tablero" || !casilla || typeof coordenadas !== "object") return null;
    const dx = casilla.casilla.x - coordenadas.Casilla.x;
    const dy = casilla.casilla.y - coordenadas.Casilla.y;
    return { tipo: "moverVarias", ids, idMapa: casilla.id_mapa, dx, dy };
  }
  if (zona === "tablero") return casilla ? { tipo: "mover", idInstancia, destino: casilla } : null;
  if (zona === "banco") return { tipo: "borrar", idInstancia };
  if (zona !== "activas") return null;

  if (origen.desde === "activas") {
    if (cajas && cajas.destino !== null && cajas.destino !== cajas.origen) return { tipo: "aGrupo", ids: cajas.ids, idGrupo: cajas.destino };
    if (indice === null) return null;
    const ids = moverEnLista(orden, idInstancia, indice);
    return ids.every((id, i) => id === orden[i]) ? null : { tipo: "reordenar", ids };
  }
  return coordenadas === "NoPuesto" ? null : { tipo: "quitarDelTablero", idInstancia };
}

/** La ficha que se ve al arrastrar (con varias, la primera). */
export function baseDe(origen: OrigenArrastre): Entidad {
  if ("entidad" in origen) return origen.entidad;
  if ("entidades" in origen) return origen.entidades[0];
  return origen.instancia.base;
}

/** Lados en el tablero de una ficha del banco: los de su cuerpo o, si es única y ya está en el tablero,
 *  los de su instancia (que se reutiliza con su giro), igual que hace Rust. */
export function ladosDeEntidad(entidad: Entidad): Lados {
  const existente = entidad.es_unico ? partida.instancias.find((i) => i.base.id === entidad.id) : undefined;
  return existente ? ladosInstancia(existente) : tamanoCuerpo(entidad.cuerpo);
}

/** Lados de lo que se arrastra (con varias, los de la primera: es la que cae bajo el cursor). */
export function ladosDe(origen: OrigenArrastre): Lados {
  if ("instancia" in origen) return ladosInstancia(origen.instancia);
  return ladosDeEntidad(baseDe(origen));
}

/** Lo que hay que hacer en el store para una acción. */
export function ejecutarAccion(accion: AccionArrastre) {
  switch (accion.tipo) {
    case "instanciar":
      return partida.instanciar(accion.idEntidad, accion.destino, accion.oculto);
    case "instanciarVarias":
      return partida.instanciarVarias(accion.idsEntidades, accion.destino, accion.oculto);
    case "aMapa":
      return partida.asignarAMapa(accion.ids, accion.idMapa);
    case "mover":
      return partida.moverInstancia(accion.idInstancia, accion.destino);
    case "moverVarias":
      return partida.moverInstancias(accion.ids, accion.idMapa, accion.dx, accion.dy);
    case "quitarDelTablero":
      return partida.quitarDelTablero(accion.idInstancia);
    case "quitarVariasDelTablero":
      return partida.quitarVariasDelTablero(accion.ids);
    case "borrar":
      return partida.borrarInstancia(accion.idInstancia);
    case "borrarVarias":
      return partida.borrarInstancias(accion.ids);
    case "reordenar":
      return partida.reordenarInstancias(accion.ids);
    case "aGrupo":
      return partida.moverAGrupoBatalla(accion.ids, accion.idGrupo);
  }
}

/** Píxeles que hay que mover el ratón para que una pulsación sea un arrastre y no un clic. */
export const UMBRAL_ARRASTRE_PX = 5;

export interface ArrastreEnCurso {
  origen: OrigenArrastre;
  foto: string | null;
  lados: Lados;
  /** Posición del puntero (px de la ventana) */
  x: number;
  y: number;
  zona: ZonaDestino | null;
  /** Posición bajo el cursor en «Fichas activas» (para reordenar) */
  indice: number | null;
  /** Punto por el que se cogió la ficha, en fracción de su ancho y alto (0..1). Sin él, el centro. */
  agarre: { x: number; y: number } | null;
  /** Se arrastra con el botón derecho desde el banco (solo el host): lo que se suelte nace oculto. */
  oculto: boolean;
  /** En una batalla con cajas: la caja bajo el cursor (`data-grupo-batalla`; 0 = «No participa»), o null. */
  grupoBatalla: number | null;
  /** Una instancia de «Fichas activas» llevada sobre una caja de grupo de la ventana «Empezar batalla» (`data-caja-conf`), o null. */
  cajaConf: number | null;
  /** Con la zona `mapa`: el mapa de la tarjeta bajo el cursor (`data-mapa-id`), o null. */
  idMapa: number | null;
}

type ResolverCasilla = (clientX: number, clientY: number, lados: Lados, agarre: ArrastreEnCurso["agarre"]) => Destino | null;

class ArrastreFicha {
  /** El arrastre en marcha (null si no hay). El tablero y «Fichas activas» lo leen para dibujarlo. */
  actual = $state<ArrastreEnCurso | null>(null);

  #resolverCasilla: ResolverCasilla | null = null;
  #ignorarClic = false;
  #quitar: (() => void) | null = null;

  /** El tablero dice cómo pasar el cursor a una casilla del mapa abierto. Devuelve cómo dejar de hacerlo. */
  registrarTablero(resolver: ResolverCasilla) {
    this.#resolverCasilla = resolver;
    return () => {
      if (this.#resolverCasilla === resolver) this.#resolverCasilla = null;
    };
  }

  /**
   * Llamar en el `pointerdown` de algo que se puede arrastrar. Si el ratón se mueve más del umbral
   * empieza el arrastre; si se suelta antes, es un clic y se llama a `alClic` (si se da).
   * Con el botón DERECHO solo se arrastra una ficha (o varias) del banco, y solo el host: al soltarla nace oculta.
   */
  preparar(e: PointerEvent, pedido: OrigenArrastre, alClic?: () => void, agarre: ArrastreEnCurso["agarre"] = null) {
    const oculto = e.button === 2 && !esJugador && ("entidad" in pedido || "entidades" in pedido);
    if ((e.button !== 0 && !oculto) || this.actual) return;
    // El host quitó a los jugadores las acciones visuales: nada se arrastra, pero un clic sigue siendo un clic
    if (!partida.puedeAccionVisual) {
      const alSoltar = () => {
        window.removeEventListener("pointerup", alSoltar);
        alClic?.();
      };
      window.addEventListener("pointerup", alSoltar);
      return;
    }
    let origen = pedido;
    if (esJugador && "instancia" in pedido) {
      if (!partida.controla(pedido.instancia)) {
        // Una ficha de otro: no se puede llevar a ningún sitio, pero un clic sigue siendo un clic (foco)
        const alSoltar = () => {
          window.removeEventListener("pointerup", alSoltar);
          alClic?.();
        };
        window.addEventListener("pointerup", alSoltar);
        return;
      }
      // En un grupo, solo van las suyas
      origen = { ...pedido, grupo: pedido.grupo?.filter((i) => partida.controla(i)) };
    }
    this.#terminar();
    const inicio = { x: e.clientX, y: e.clientY };
    const base = baseDe(origen);
    const lados = ladosDe(origen);
    let empezado = false;

    const mover = (ev: PointerEvent) => {
      if (!empezado) {
        if (Math.hypot(ev.clientX - inicio.x, ev.clientY - inicio.y) <= UMBRAL_ARRASTRE_PX) return;
        empezado = true;
      }
      this.#actualizar(origen, base.foto_url, lados, agarre, ev.clientX, ev.clientY, oculto);
    };
    // Con el botón derecho, al soltar el navegador abriría su menú: se tapa un instante
    const sinMenu = (ev: Event) => ev.preventDefault();
    if (oculto) window.addEventListener("contextmenu", sinMenu);
    const soltar = (_ev: PointerEvent) => {
      this.#terminar();
      if (oculto) setTimeout(() => window.removeEventListener("contextmenu", sinMenu), 150);
      if (!empezado) return oculto ? undefined : alClic?.(); // un clic derecho suelto no hace nada
      this.#completar(origen, oculto);
    };
    const cancelar = (ev: Event) => {
      if (ev instanceof KeyboardEvent && ev.key !== "Escape") return;
      this.#terminar();
      if (oculto) setTimeout(() => window.removeEventListener("contextmenu", sinMenu), 150);
      this.actual = null;
    };

    window.addEventListener("pointermove", mover);
    window.addEventListener("pointerup", soltar);
    window.addEventListener("pointercancel", cancelar);
    window.addEventListener("keydown", cancelar);
    this.#quitar = () => {
      window.removeEventListener("pointermove", mover);
      window.removeEventListener("pointerup", soltar);
      window.removeEventListener("pointercancel", cancelar);
      window.removeEventListener("keydown", cancelar);
    };
  }

  // Pone el arrastre en (x, y) (px de la ventana): qué zona hay debajo y, en «Fichas activas», qué posición
  #actualizar(origen: OrigenArrastre, foto: string | null, lados: Lados, agarre: ArrastreEnCurso["agarre"], x: number, y: number, oculto: boolean) {
    const zona = zonaEn(x, y);
    this.actual = { origen, foto, lados, x, y, zona, indice: zona === "activas" ? indiceEn(x, y) : null, agarre, oculto, grupoBatalla: zona === "activas" ? grupoBatallaEn(x, y) : null, cajaConf: "instancia" in origen && origen.desde === "activas" ? cajaConfEn(x, y) : null, idMapa: zona === "mapa" ? mapaEn(x, y) : null };
  }

  // Termina el arrastre en curso: hace lo que toque donde se soltó
  #completar(origen: OrigenArrastre, oculto: boolean) {
    const a = this.actual;
    this.actual = null;
    if (!a) return;
    // El clic que el navegador manda al soltar sobre el elemento de origen no debe abrir nada
    this.#ignorarClic = true;
    setTimeout(() => (this.#ignorarClic = false), 0);

    // Soltada sobre un grupo de la ventana «Empezar batalla»: se asigna (todas las del foco si la cogida está en él); si ya estaba en
    // otro grupo, se cambia. La ventana escucha este evento.
    if (a.cajaConf !== null && "instancia" in origen && !esJugador) {
      const cogida = origen.instancia.id_instancia;
      const ids = partida.idsSeleccionados.includes(cogida) ? [...partida.idsSeleccionados] : [cogida];
      window.dispatchEvent(new CustomEvent("batalla-asignar", { detail: { ids, clave: a.cajaConf } }));
      return;
    }
    const casilla = a.zona === "tablero" ? (this.#resolverCasilla?.(a.x, a.y, a.lados, a.agarre) ?? null) : null;
    // `indice` es la posición en la lista que se VE (con el filtro de mapa puede faltar alguna): se reordena
    // ahí y luego se pasa al orden completo, que es el que guarda Rust
    const orden = partida.instanciasVisibles.map((i) => i.id_instancia);
    // En una batalla con cajas, soltar en otra caja cambia de grupo: se lleva el foco entero si la ficha cogida está en él
    let cajas: { destino: number | null; origen: number; ids: number[] } | null = null;
    if (partida.batallaActual && "instancia" in origen && origen.desde === "activas") {
      const cogida = origen.instancia.id_instancia;
      const enFoco = partida.idsSeleccionados.includes(cogida);
      const ids = enFoco ? partida.instanciasVisibles.filter((i) => partida.idsSeleccionados.includes(i.id_instancia)).map((i) => i.id_instancia) : [cogida];
      cajas = { destino: a.grupoBatalla, origen: grupoDe(partida.batallaActual, cogida)?.id ?? 0, ids };
    }
    const accion = accionAlSoltar(origen, a.zona, casilla, orden, a.indice, oculto, cajas, a.idMapa);
    // El orden de «Fichas activas» y los grupos de la batalla son del host
    if (esJugador && (accion?.tipo === "reordenar" || accion?.tipo === "aGrupo")) return;
    // Al llevar una instancia que tiene el foco a la tarjeta de un mapa, van todas las que lo tienen (como en las cajas de una batalla)
    if (accion?.tipo === "aMapa" && "instancia" in origen && partida.idsSeleccionados.includes(origen.instancia.id_instancia)) {
      const existentes = new Set(partida.instancias.map((i) => i.id_instancia));
      accion.ids = [...new Set([...accion.ids, ...partida.idsSeleccionados.filter((id) => existentes.has(id))])];
    }
    if (accion?.tipo === "reordenar") {
      accion.ids = reordenarConOcultas(partida.instanciasOrdenadas.map((i) => i.id_instancia), accion.ids);
    }
    if (accion) void ejecutarAccion(accion);
  }

  /** Para el `onclick` de lo que se arrastra: true si ese clic es el final de un arrastre y hay que ignorarlo. */
  esClicDeArrastre() {
    return this.#ignorarClic;
  }

  /** Casilla bajo el cursor durante el arrastre (para el resaltado del tablero). */
  casillaActual(): Destino | null {
    const a = this.actual;
    if (!a || a.zona !== "tablero") return null;
    return this.#resolverCasilla?.(a.x, a.y, a.lados, a.agarre) ?? null;
  }

  /** ¿Se está arrastrando esta instancia, sola o en su grupo? (el tablero no la dibuja en su sitio mientras tanto) */
  arrastrando(idInstancia: number) {
    const o = this.actual?.origen;
    return !!o && instanciasArrastradas(o).some((i) => i.id_instancia === idInstancia);
  }

  #terminar() {
    this.#quitar?.();
    this.#quitar = null;
  }
}

/** Zona que admite fichas bajo un punto de la ventana. */
function zonaEn(x: number, y: number): ZonaDestino | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-destino]");
  const zona = el?.dataset.destino;
  return zona === "tablero" || zona === "activas" || zona === "banco" || zona === "mapa" ? zona : null;
}

/** El mapa de la tarjeta de la lista MAPAS bajo un punto (`data-destino="mapa"` + `data-mapa-id`), si la hay. */
function mapaEn(x: number, y: number): number | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-destino="mapa"]');
  const id = el?.dataset.mapaId;
  return id === undefined ? null : Number(id);
}

/** La caja de grupo de la ventana «Empezar batalla» bajo el cursor (0 = «No participa»), si la hay. */
function cajaConfEn(x: number, y: number): number | null {
  const caja = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-caja-conf]");
  return caja?.dataset.cajaConf === undefined ? null : Number(caja.dataset.cajaConf);
}

/** La caja de la batalla bajo el cursor (`data-grupo-batalla`; 0 = «No participa»), si la hay. */
function grupoBatallaEn(x: number, y: number): number | null {
  const caja = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-grupo-batalla]");
  return caja?.dataset.grupoBatalla === undefined ? null : Number(caja.dataset.grupoBatalla);
}

/** Posición en «Fichas activas» (en la lista que se ve) bajo el cursor: la de la tarjeta que hay debajo, o el final. */
function indiceEn(x: number, y: number): number {
  const tarjeta = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-indice]");
  if (tarjeta?.dataset.indice !== undefined) return Number(tarjeta.dataset.indice);
  return partida.instanciasVisibles.length;
}

export const arrastre = new ArrastreFicha();
