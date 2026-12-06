// src/lib/fichasTablero.ts
// Fichas (instancias) en el tablero: cuáles hay en el mapa, cuál está bajo una casilla y cómo se
// dibujan. En el tablero todas son un cuadrado que ocupa justo las casillas de su cuerpo (girado si
// lo está), con un borde del color de su tipo (el mismo que la forma del banco y de «Fichas activas»). Las fichas son elementos de la
// página (ver `vistaFicha`); las formas de los parámetros de las fichas con el foco (rombo, círculo...) se pintan en un lienzo debajo.
import { ZOOM_MAX, ZOOM_MIN, type Encuadre } from "$lib/recorteFoto";
import type { Casilla, DefinicionParametro, Forma, Instancia, TipoEntidad } from "$lib/partida.svelte";
import {
  extremos,
  extremosForma,
  ladosInstancia,
  mundoAPantalla,
  ocupa,
  rectanguloDe,
  type Camara,
  type RejillaTablero
} from "$lib/tablero";

/**
 * Color de cada tipo de ficha: Enemigo = cuadrado rojo, NPC = rombo azul, Jugador = círculo verde, Objeto = hexágono gris.
 * (En el tablero todas son un cuadrado; la forma del tipo se ve en el banco y en «Fichas activas».)
 */
export const COLOR_TIPO: Record<TipoEntidad, string> = {
  Enemigo: "#ef4444",
  NPC: "#3b82f6",
  Jugador: "#22c55e",
  Objeto: "#6D6B65"
};

/**
 * ¿Este tipo de ficha oculta este parámetro? Un Objeto no representa en el tablero los parámetros con forma visual
 * (cuadrado, rombo, círculo), así que tampoco se enseñan en la caja «Parámetros». Los de tipo «Resumen» y los
 * que no se representan (texto, etc.) se ven como en cualquier otra ficha.
 */
export function parametroOculto(tipo: TipoEntidad, d: DefinicionParametro): boolean {
  return tipo === "Objeto" && !!d.representar_mapa && !("Resumen" in d.representar_mapa);
}

/** Instancia colocada con su casilla central. */
export type FichaEnMapa = { instancia: Instancia; casilla: Casilla };

/**
 * Pone encima de cada ficha grande las pequeñas que quedan TAPADAS del todo por ella (todo su cuerpo dentro del de la grande y
 * el de la grande mayor), para que una ficha grande puesta sobre una pequeña no la esconda. Entre el resto (solape parcial,
 * mismo cuerpo, sin relación) manda el orden que llega (la `capa`). Es un orden topológico: de lo disponible, la de menos capa.
 */
export function pequenasSobreGrandes(fichas: FichaEnMapa[]): FichaEnMapa[] {
  const cajas = fichas.map((f) => extremos(f.casilla, ladosInstancia(f.instancia)));
  const area = (k: number) => (cajas[k].x1 - cajas[k].x0 + 1) * (cajas[k].y1 - cajas[k].y0 + 1);
  // contiene[g][p]: la grande g tapa del todo a la pequeña p
  const tapa = (g: number, p: number) =>
    area(g) > area(p) && cajas[g].x0 <= cajas[p].x0 && cajas[g].y0 <= cajas[p].y0 && cajas[g].x1 >= cajas[p].x1 && cajas[g].y1 >= cajas[p].y1;
  const n = fichas.length;
  const debajo = Array.from({ length: n }, (_, p) => Array.from({ length: n }, (_, g) => g !== p && tapa(g, p)));
  if (!debajo.some((fila) => fila.some(Boolean))) return fichas;
  const puesta = new Array<boolean>(n).fill(false);
  const salida: FichaEnMapa[] = [];
  while (salida.length < n) {
    // La primera (menor capa, porque ya vienen ordenadas) a la que no le falta ninguna grande por dibujar
    const k = puesta.findIndex((hecha, p) => !hecha && !debajo[p].some((tapada, g) => tapada && !puesta[g]));
    puesta[k] = true;
    salida.push(fichas[k]);
  }
  return salida;
}

/**
 * Las instancias que están en una casilla de ese mapa, en orden de dibujo (la última, encima): por su
 * `capa` (la última que se puso o movió, arriba) y, a igual capa, en el orden en que llegan; salvo que una ficha grande tape del
 * todo a una pequeña: entonces la pequeña va encima (`pequenasSobreGrandes`).
 */
export function fichasDelMapa(instancias: readonly Instancia[], idMapa: number | null): FichaEnMapa[] {
  if (idMapa === null) return [];
  return pequenasSobreGrandes(
    instancias
      .flatMap((instancia) =>
        instancia.id_mapa === idMapa && typeof instancia.coordenadas === "object"
          ? [{ instancia, casilla: instancia.coordenadas.Casilla }]
          : []
      )
      .sort((a, b) => (a.instancia.capa ?? 0) - (b.instancia.capa ?? 0)) // sort es estable
  );
}

/**
 * Las fichas que toca un recuadro (px del mapa, esquinas en cualquier orden), como al seleccionar
 * arrastrando en el escritorio: basta con que se solapen, no hace falta que queden dentro.
 */
export function fichasEnRectangulo(
  fichas: readonly FichaEnMapa[],
  rejilla: RejillaTablero,
  desde: { x: number; y: number },
  hasta: { x: number; y: number }
): Instancia[] {
  const [x0, x1] = [Math.min(desde.x, hasta.x), Math.max(desde.x, hasta.x)];
  const [y0, y1] = [Math.min(desde.y, hasta.y), Math.max(desde.y, hasta.y)];
  return fichas
    .filter((f) => {
      const r = rectanguloDe(rejilla, f.casilla, ladosInstancia(f.instancia));
      return r.x < x1 && r.x + r.w > x0 && r.y < y1 && r.y + r.h > y0;
    })
    .map((f) => f.instancia);
}

/** La ficha que cubre una casilla (la de encima si se solapan). */
export function fichaEnCasilla(fichas: readonly FichaEnMapa[], casilla: Casilla): Instancia | null {
  for (let i = fichas.length - 1; i >= 0; i--) {
    const f = fichas[i];
    if (ocupa(f.casilla, ladosInstancia(f.instancia), casilla)) return f.instancia;
  }
  return null;
}

/**
 * La ficha bajo un punto del mapa (px del mapa), la de encima primero. Mira el rectángulo de la
 * ficha, no su casilla: así se puede coger una que quedó fuera del mapa (p. ej. tras agrandar la
 * rejilla, hasta que Rust la reencaja al guardarla).
 */
export function fichaEnPunto(fichas: readonly FichaEnMapa[], rejilla: RejillaTablero, x: number, y: number): Instancia | null {
  for (let i = fichas.length - 1; i >= 0; i--) {
    const f = fichas[i];
    const r = rectanguloDe(rejilla, f.casilla, ladosInstancia(f.instancia));
    if (x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h) return f.instancia;
  }
  return null;
}

// ---------------------------------------------------------------------------
// Cómo se ve cada ficha. No se pinta en un lienzo: cada una es un elemento de la página con un <img> de su foto ORIGINAL
// (`FichaTablero.svelte`), dentro de una capa a la que se aplica la cámara con un transform de CSS. Así el navegador anima por sí
// solo una foto animada (GIF o WebP animado) sin que haya que saber si lo es, y mover o acercar la vista no repinta ninguna ficha.
// ---------------------------------------------------------------------------

/** Rectángulo en pantalla de una ficha en su casilla. */
export function rectanguloFicha(cam: Camara, rejilla: RejillaTablero, ficha: FichaEnMapa) {
  const r = rectanguloDe(rejilla, ficha.casilla, ladosInstancia(ficha.instancia));
  const p = mundoAPantalla(cam, r.x, r.y);
  return { x: p.x, y: p.y, w: r.w * cam.zoom, h: r.h * cam.zoom };
}

/**
 * ¿Esta foto es una animación? Rust guarda los WebP animados (los que salen de un GIF y los que ya venían así) como
 * `imagenes/<hash>.anim.webp` (`imagenes::EXTENSION_ANIMADA`): es la marca con la que el front lo sabe sin mirar el contenido, y vale
 * igual para el host y para un jugador, porque la ruta viaja con la ficha.
 */
export const fotoAnimada = (ruta: string | null | undefined): boolean => !!ruta && /\.anim\.webp$/i.test(ruta);

/**
 * El encuadre de la foto de la ficha (`foto_encuadre`, el de `CajaFoto`) como CSS del <img>: con `object-fit: cover` y `object-position: x% y%`
 * se ve justo lo de zoom 100, y escalar el <img> `zoom/100` con su origen en ese mismo punto da el rectángulo de `rectanguloVisible` (la
 * cuenta es la misma), sin tener que saber el tamaño de la foto. Con `aplastar`, la foto entera estirada a la caja.
 */
export function estiloEncuadre(encuadre: Encuadre | null | undefined): { ajuste: "cover" | "fill"; posicion: string; escala: number } {
  if (!encuadre) return { ajuste: "cover", posicion: "50% 50%", escala: 1 };
  if (encuadre.aplastar) return { ajuste: "fill", posicion: "50% 50%", escala: 1 };
  const pct = (v: number) => Math.min(100, Math.max(0, Number.isFinite(v) ? v : 50));
  const zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, Number.isFinite(encuadre.zoom) ? encuadre.zoom : ZOOM_MIN));
  return { ajuste: "cover", posicion: `${pct(encuadre.x)}% ${pct(encuadre.y)}%`, escala: zoom / 100 };
}

export interface OpcionesFicha {
  seleccionada?: boolean;
  /** Es el origen de la flecha del botón derecho: Enter la moverá. Se ve con el mismo contorno discontinuo de una ficha marcada. */
  marcadaParaMover?: boolean;
  focoAjeno?: boolean;
  /** Sin vida: en gris y medio transparente. */
  apagada?: boolean;
  /** Instancia oculta (solo la ve el host): al 50 % de transparencia. */
  oculta?: boolean;
  /** Otro la está arrastrando: se ve semitransparente por donde pasa. */
  fantasma?: boolean;
  /** Esquina superior izquierda (px del mapa) en otro sitio que su casilla, p. ej. bajo el cursor mientras se arrastra. */
  en?: { x: number; y: number };
  /** Cogida: con sombra, como si se levantara. */
  sombra?: boolean;
  /**
   * La imagen que se enseña es la FOTO (una animación, que no tiene miniatura de un solo fotograma) y no la miniatura: se le aplica el
   * encuadre de la ficha. La miniatura ya viene recortada (la propia, encuadrada en el editor) o es el centro de la foto.
   */
  foto?: boolean;
}

/** Todo lo que hace falta para enseñar una ficha en el tablero, en px del mapa (la cámara la pone la capa). */
export interface VistaFicha {
  x: number;
  y: number;
  w: number;
  h: number;
  color: string;
  opacidad: number;
  gris: boolean;
  /** La foto antes de girarla (con el cuerpo tumbado, ancho y alto cambiados), su giro en grados y si va en espejo. */
  foto: { ancho: number; alto: number; giro: number; espejo: boolean };
  /** La URL de la foto original ("" sin foto: se ve la inicial). */
  url: string;
  encuadre: ReturnType<typeof estiloEncuadre>;
  inicial: string;
  /** Contorno discontinuo: el blanco del foco propio (o de la ficha que moverá la flecha) o el violeta del de otro. */
  contorno: "propio" | "ajeno" | null;
  sombra: boolean;
}

export function vistaFicha(rejilla: RejillaTablero, ficha: FichaEnMapa, url: string, opciones: OpcionesFicha = {}): VistaFicha {
  const r = rectanguloDe(rejilla, ficha.casilla, ladosInstancia(ficha.instancia));
  const { x, y } = opciones.en ?? r;
  const rotacion = ficha.instancia.rotacion ?? 0;
  const girada = rotacion % 2 === 1;
  const base = ficha.instancia.base;
  const propio = !!(opciones.seleccionada || opciones.marcadaParaMover);
  return {
    x,
    y,
    w: r.w,
    h: r.h,
    color: COLOR_TIPO[base.tipo] ?? "#a1a1aa",
    opacidad: (opciones.apagada ? 0.45 : 1) * (opciones.fantasma ? 0.65 : 1) * (opciones.oculta ? 0.5 : 1),
    gris: !!opciones.apagada,
    foto: { ancho: girada ? r.h : r.w, alto: girada ? r.w : r.h, giro: (rotacion % 4) * 90, espejo: !!ficha.instancia.espejo },
    url,
    encuadre: estiloEncuadre(opciones.foto ? base.foto_encuadre : null),
    inicial: base.nombre.charAt(0).toUpperCase(),
    contorno: propio ? "propio" : opciones.focoAjeno ? "ajeno" : null,
    sombra: !!opciones.sombra
  };
}

// ---------------------------------------------------------------------------
// Formas de los parámetros (fichas con el foco)
// ---------------------------------------------------------------------------

const colorDe = (rgba: number[], alfa?: number) =>
  `rgba(${rgba[0] ?? 0}, ${rgba[1] ?? 0}, ${rgba[2] ?? 0}, ${alfa ?? (rgba[3] ?? 255) / 255})`;

/**
 * Dibuja, alrededor de la ficha, la forma de cada parámetro que la tenga. `valorDe(definicion)`
 * da el número que se usa (el actual si tiene máximo); `maximoDe` el máximo, para la.
 *  - Cuadrado: el rectángulo cuyos lados están a `n` casillas de los bordes del cuerpo.
 *  - Rombo: une los cuatro puntos a `n` casillas (izquierda, arriba, derecha, abajo).
 *  - Círculo: la elipse (círculo con cuerpo cuadrado) que pasa por esos cuatro puntos.
 * Los cuatro puntos de referencia caen siempre en la rejilla; el resto de la figura, donde caiga.
 */
export function dibujarFormas(
  ctx: CanvasRenderingContext2D,
  cam: Camara,
  rejilla: RejillaTablero,
  ficha: FichaEnMapa,
  definiciones: readonly DefinicionParametro[],
  valorDe: (d: DefinicionParametro) => number,
  maximoDe: (d: DefinicionParametro) => number
) {
  // Un Objeto no dibuja los parámetros visuales en el tablero (rangos): solo su cuerpo
  if (ficha.instancia.base.tipo === "Objeto") return;
  const lados = ladosInstancia(ficha.instancia);

  for (const d of definiciones) {
    const forma = d.representar_mapa;
    if (!forma || "Resumen" in forma) continue;
    const [tipo, rgba] = Object.entries(forma)[0] as [keyof Forma & string, number[]];

    if (tipo === "BarraVida") {
      dibujarBarra(ctx, rectanguloFicha(cam, rejilla, ficha), valorDe(d), maximoDe(d), rgba);
      continue;
    }

    const n = valorDe(d);
    if (!(n > 0)) continue;
    if (tipo !== "Cuadrado" && tipo !== "Rombo" && tipo !== "Circulo") continue;
    dibujarZona(ctx, cam, rejilla, tipo, extremosForma(ficha.casilla, lados, n), rgba, Math.min(0.25, (rgba[3] ?? 90) / 255));
  }
}

/** Las formas que puede dibujar una zona: las de los parámetros y las del `AREA` de una macro. */
export type FormaZona = "Cuadrado" | "Rombo" | "Circulo";

/**
 * Dibuja una forma inscrita en la caja `e` (líneas de la rejilla, con su centro `cx`/`cy`): el rectángulo, el rombo que une los puntos
 * medios de los lados o la elipse. La usan las formas de los parámetros y la vista previa del `AREA` de una macro.
 */
export function dibujarZona(
  ctx: CanvasRenderingContext2D,
  cam: Camara,
  rejilla: RejillaTablero,
  forma: FormaZona,
  e: { izquierda: number; derecha: number; arriba: number; abajo: number; cx: number; cy: number },
  rgba: number[],
  relleno: number
) {
  const px = (columna: number) => cam.x + columna * rejilla.anchoCasilla * cam.zoom;
  const py = (fila: number) => cam.y + fila * rejilla.altoCasilla * cam.zoom;
  const [izq, der, arr, abj, cx, cy] = [px(e.izquierda), px(e.derecha), py(e.arriba), py(e.abajo), px(e.cx), py(e.cy)];
  ctx.save();
  ctx.beginPath();
  if (forma === "Cuadrado") {
    ctx.rect(izq, arr, der - izq, abj - arr);
  } else if (forma === "Rombo") {
    ctx.moveTo(izq, cy);
    ctx.lineTo(cx, arr);
    ctx.lineTo(der, cy);
    ctx.lineTo(cx, abj);
    ctx.closePath();
  } else {
    ctx.ellipse(cx, cy, Math.max(0, (der - izq) / 2), Math.max(0, (abj - arr) / 2), 0, 0, Math.PI * 2);
  }
  ctx.fillStyle = colorDe(rgba, relleno);
  ctx.fill();
  ctx.lineWidth = 2;
  ctx.strokeStyle = colorDe(rgba, 0.95);
  ctx.stroke();
  ctx.restore();
}

function dibujarBarra(
  ctx: CanvasRenderingContext2D,
  ficha: { x: number; y: number; w: number; h: number },
  valor: number,
  maximo: number,
  rgba: number[]
) {
  const alto = Math.max(4, Math.min(10, ficha.h * 0.12));
  const y = ficha.y - alto - 3;
  const proporcion = maximo > 0 ? Math.min(1, Math.max(0, valor / maximo)) : 0;
  ctx.save();
  ctx.fillStyle = "rgba(0, 0, 0, 0.7)";
  ctx.fillRect(ficha.x, y, ficha.w, alto);
  ctx.fillStyle = colorDe(rgba, 1);
  ctx.fillRect(ficha.x + 1, y + 1, Math.max(0, (ficha.w - 2) * proporcion), alto - 2);
  ctx.restore();
}
