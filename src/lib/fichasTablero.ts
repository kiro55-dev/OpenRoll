// src/lib/fichasTablero.ts
// Fichas (instancias) en el tablero: cuáles hay en el mapa, cuál está bajo una casilla y cómo se
// dibujan. En el tablero todas son un cuadrado que ocupa justo las casillas de su cuerpo (girado si
// lo está), con un borde del color de su tipo (el mismo que la forma del banco y de «Fichas activas»).
// Las fichas con el foco dibujan además las formas de sus parámetros (rombo, círculo...).
import { originalesAnimados } from "$lib/animacion";
import { proporcionDeCuerpo, rectanguloVisible } from "$lib/recorteFoto";
import type { Casilla, DefinicionParametro, Forma, Instancia, TipoEntidad } from "$lib/partida.svelte";
import {
  extremos,
  extremosForma,
  ladosInstancia,
  mundoAPantalla,
  ocupa,
  rectanguloDe,
  type Camara,
  type Lados,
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
// Imágenes (a resolución completa: se ven grandes al hacer zoom)
// ---------------------------------------------------------------------------

const imagenes = new Map<string, HTMLImageElement>();

/** La imagen ya cargada de esa URL, o null mientras carga (al terminar se llama a `alCargar`). */
export function imagenDe(url: string, alCargar: () => void): HTMLImageElement | null {
  let img = imagenes.get(url);
  if (!img) {
    img = new Image();
    img.decoding = "async";
    img.onload = alCargar;
    img.src = url;
    imagenes.set(url, img);
  }
  return img.complete && img.naturalWidth > 0 ? img : null;
}

// ---------------------------------------------------------------------------
// Dibujo (en px de pantalla)
// ---------------------------------------------------------------------------

/** Rectángulo en pantalla de una ficha en su casilla. */
export function rectanguloFicha(cam: Camara, rejilla: RejillaTablero, ficha: FichaEnMapa) {
  const r = rectanguloDe(rejilla, ficha.casilla, ladosInstancia(ficha.instancia));
  const p = mundoAPantalla(cam, r.x, r.y);
  return { x: p.x, y: p.y, w: r.w * cam.zoom, h: r.h * cam.zoom };
}

/**
 * Dibuja una ficha. Por defecto en su casilla; con `en` (esquina superior izquierda en pantalla) en
 * otro sitio, p. ej. bajo el cursor mientras se arrastra (con `sombra`, como si se levantara).
 */
export function dibujarFicha(
  ctx: CanvasRenderingContext2D,
  cam: Camara,
  rejilla: RejillaTablero,
  ficha: FichaEnMapa,
  img: HTMLImageElement | null,
  opciones: {
    seleccionada?: boolean;
    /** Es el origen de la flecha del botón derecho: Enter la moverá. Se ve con el mismo contorno discontinuo de una ficha marcada. */
    marcadaParaMover?: boolean;
    focoAjeno?: boolean;
    apagada?: boolean;
    /** Instancia oculta (solo la ve el host): al 50 % de transparencia. */
    oculta?: boolean;
    /** Otro la está arrastrando: se ve semitransparente por donde pasa */
    fantasma?: boolean;
    en?: { x: number; y: number };
    sombra?: boolean;
  } = {}
) {
  const rect = rectanguloFicha(cam, rejilla, ficha);
  const { x, y } = opciones.en ?? rect;
  const { w, h } = rect;
  const borde = Math.max(2, Math.min(5, Math.min(w, h) * 0.06));
  const color = COLOR_TIPO[ficha.instancia.base.tipo] ?? "#a1a1aa";

  ctx.save();
  if (opciones.apagada) {
    // Sin vida: en gris
    ctx.globalAlpha = 0.45;
    ctx.filter = "grayscale(100%)";
  }
  if (opciones.fantasma) ctx.globalAlpha *= 0.65;
  if (opciones.oculta) ctx.globalAlpha *= 0.5;
  if (opciones.sombra) {
    ctx.shadowColor = "rgba(0, 0, 0, 0.55)";
    ctx.shadowBlur = 14;
    ctx.shadowOffsetX = 4;
    ctx.shadowOffsetY = 6;
  }
  ctx.fillStyle = "#18181b";
  ctx.fillRect(x, y, w, h);
  ctx.shadowColor = "transparent"; // la sombra, solo del cuadrado de fondo

  // La foto, girada como la ficha y recortada tipo "cover" dentro del cuadrado
  const giro = ((ficha.instancia.rotacion ?? 0) % 4) * (Math.PI / 2);
  const girada = (ficha.instancia.rotacion ?? 0) % 2 === 1;
  const [ancho, alto] = girada ? [h, w] : [w, h]; // tamaño antes de girar
  ctx.save();
  ctx.beginPath();
  ctx.rect(x, y, w, h);
  ctx.clip();
  ctx.translate(x + w / 2, y + h / 2);
  ctx.rotate(giro);
  // Espejo en el eje de la propia ficha (ya girada): la foto se ve de derecha a izquierda
  if (ficha.instancia.espejo) ctx.scale(-1, 1);
  const encuadre = ficha.instancia.base.foto_encuadre;
  if (img && encuadre && originalesAnimados.has(img)) {
    // Un GIF animado se dibuja entero (no su miniatura, que es un fotograma): con el encuadre que se le dio a la ficha
    const v = rectanguloVisible({ ancho: img.naturalWidth, alto: img.naturalHeight }, encuadre, proporcionDeCuerpo(ancho, alto));
    ctx.drawImage(img, v.sx, v.sy, v.ancho, v.alto, -ancho / 2, -alto / 2, ancho, alto);
  } else if (img) {
    const escala = Math.max(ancho / img.naturalWidth, alto / img.naturalHeight);
    const sw = ancho / escala;
    const sh = alto / escala;
    ctx.drawImage(img, (img.naturalWidth - sw) / 2, (img.naturalHeight - sh) / 2, sw, sh, -ancho / 2, -alto / 2, ancho, alto);
  } else {
    // Sin foto: la inicial del nombre
    ctx.fillStyle = color;
    ctx.font = `bold ${Math.round(Math.min(w, h) * 0.5)}px system-ui, sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(ficha.instancia.base.nombre.charAt(0).toUpperCase(), 0, 0);
  }
  ctx.restore();

  ctx.lineWidth = borde;
  ctx.strokeStyle = color;
  ctx.strokeRect(x + borde / 2, y + borde / 2, w - borde, h - borde);

  if (opciones.focoAjeno && !opciones.seleccionada && !opciones.marcadaParaMover) {
    // El foco de otro jugador: contorno violeta, distinto al blanco del propio
    ctx.lineWidth = 2;
    ctx.strokeStyle = "#a855f7";
    ctx.setLineDash([2, 3]);
    ctx.strokeRect(x - 3, y - 3, w + 6, h + 6);
  }
  if (opciones.seleccionada || opciones.marcadaParaMover) {
    ctx.lineWidth = 2;
    ctx.strokeStyle = "#fafafa";
    ctx.setLineDash([6, 4]);
    ctx.strokeRect(x - 3, y - 3, w + 6, h + 6);
  }
  ctx.restore();
}

/** Rectángulo amarillo donde caerá la ficha que se está arrastrando. */
export function dibujarDestino(ctx: CanvasRenderingContext2D, cam: Camara, rejilla: RejillaTablero, casilla: Casilla, lados: Lados) {
  const r = rectanguloDe(rejilla, casilla, lados);
  const p = mundoAPantalla(cam, r.x, r.y);
  const w = r.w * cam.zoom;
  const h = r.h * cam.zoom;
  ctx.save();
  ctx.fillStyle = "rgba(250, 204, 21, 0.18)";
  ctx.strokeStyle = "rgba(250, 204, 21, 0.9)";
  ctx.lineWidth = 2;
  ctx.fillRect(p.x, p.y, w, h);
  ctx.strokeRect(p.x + 1, p.y + 1, w - 2, h - 2);
  ctx.restore();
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
