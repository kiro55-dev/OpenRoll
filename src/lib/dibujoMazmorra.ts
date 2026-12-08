// src/lib/dibujoMazmorra.ts
// Dibuja la mazmorra de un mapa en el canvas del tablero (en px de pantalla) y en la miniatura de la lista de mapas. Solo pinta: lo que
// es cada cosa está en $lib/mazmorra.
//  * Siempre: el suelo con su color, los muros (opacos) con su grosor y las puertas (como en un plano: la hoja azul desplazada de
//    la línea del muro si está cerrada, girada con su arco si está abierta) y, si el
//    mapa lo pide (`ocultar_fuera`), negro todo lo que no es mazmorra: el canvas va encima del fondo, así que dentro de la
//    mazmorra el suelo con transparencia deja ver la imagen.
//  * Para un jugador (o el host en «Vista jugador»): la mazmorra ya filtrada por Rust; el suelo por descubrir en negro, lo
//    explorado que no se ve ahora atenuado y lo oscuro que no se ve, a oscuras.
//  * En el modo creador: la oscuridad, la zona inicial, las luces con su radio, lo seleccionado y lo que se está pintando; cada
//    capa se puede esconder («Capas visibles»).
// En el tablero el SUELO va en su propio canvas (`dibujarSuelo`), debajo de los decorados (que son `<img>`), y todo lo demás
// (`dibujarMazmorra`: negro de fuera, niebla, velos, muros, puertas y ayudas del creador) encima de ellos: así un decorado queda sobre
// el suelo y bajo la niebla y los muros.
import type { Camara, RejillaTablero } from "$lib/tablero";
import {
  asaDeGiro, claveBorde, claveCasilla, decoradoEnPx, desempaquetar, esquinasDecorado, ladosDecorado, extremosBorde, ordenDeDibujo, tramosDePuertas, velosDeNiebla,
  OPACIDAD_VELO, type Borde, type Mazmorra, type SeleccionMazmorra, type TramoPuerta
} from "$lib/mazmorra";
import type { CapaVisible, VistaTrazo } from "$lib/modoCreador.svelte";

export interface OpcionesDibujoMazmorra {
  creador: boolean;
  /** Se dibuja como lo ve un jugador (o el host en «Vista jugador»): la mazmorra ya viene filtrada, con su niebla. */
  jugador?: boolean;
  /** Capas que se ven en el modo creador (fuera de él, todas). */
  ver: Record<CapaVisible, boolean>;
  seleccion: SeleccionMazmorra | null;
  trazo: VistaTrazo | null;
  /** Con un solo decorado elegido y la herramienta Decorado: sus asas (tamaño y giro), con el asa de giro a `separacion` px del mapa. */
  asasDecorado?: { separacion: number } | null;
}

/** Lo negro de fuera de la mazmorra: del todo en el modo normal; en el modo creador deja ver algo de la imagen para trazar. */
const NEGRO_FUERA = "rgb(0, 0, 0)";
const NEGRO_FUERA_CREADOR = "rgba(0, 0, 0, 0.75)";
/** Lo explorado que los jugadores ya no ven (claro u oscuro): se ve el suelo, algo apagado. */
const VELO_EXPLORADO = `rgba(24, 24, 27, ${OPACIDAD_VELO.explorado})`;
/** Lo oscuro que los jugadores no ven ahora (fuera de la mazmorra se intuye la imagen). */
const VELO_OSCURO = `rgba(0, 0, 0, ${OPACIDAD_VELO.oscuro})`;
/** Lo que se ve justo al lado de una casilla a oscuras: a media luz (50 %). */
const VELO_PENUMBRA = `rgba(0, 0, 0, ${OPACIDAD_VELO.penumbra})`;

const css = ([r, g, b, a]: readonly number[], alfa = a / 255) => `rgba(${r}, ${g}, ${b}, ${alfa})`;
/** Los muros no tienen transparencia (aunque una partida vieja guarde otra A). */
const cssMuro = (c: readonly number[]) => css(c, 1);

/**
 * Pinta de negro el mapa entero menos las casillas de suelo (`ocultar_fuera`). Es un solo trazado con agujeros (regla par-impar), no
 * un borrado: en la miniatura, que lo pinta todo en un canvas, no se lleva por delante el suelo ni los decorados ya dibujados.
 */
function negroFuera(ctx: CanvasRenderingContext2D, cam: Camara, r: RejillaTablero, m: Mazmorra, estilo: string) {
  const { px, py } = lineas(cam, r);
  ctx.beginPath();
  // El margene es para que la imagen de fondo no sobresalga por los bordes
  const margen = 2;
  ctx.rect(px(0) - margen, py(0) - margen, px(r.columnas) - px(0) + margen * 2, py(r.filas) - py(0) + margen * 2);
  for (const [y, x0, x1] of m.suelo ?? []) {
    if (y >= r.filas || x0 >= r.columnas) continue;
    const fin = Math.min(x1, r.columnas - 1);
    ctx.rect(px(x0), py(y), px(fin + 1) - px(x0), py(y + 1) - py(y));
  }
  ctx.fillStyle = estilo;
  ctx.fill("evenodd");
}

/** Coordenadas de pantalla de las líneas de la rejilla (redondeadas: las filas de suelo se tocan sin huecos ni solapes). */
function lineas(cam: Camara, r: RejillaTablero) {
  return {
    px: (columna: number) => Math.round(cam.x + columna * r.anchoCasilla * cam.zoom),
    py: (fila: number) => Math.round(cam.y + fila * r.altoCasilla * cam.zoom)
  };
}

/** Rellena tramos de casillas. */
function rellenarTramos(ctx: CanvasRenderingContext2D, cam: Camara, r: RejillaTablero, tramos: Iterable<readonly number[]>, estilo: (v: number) => string) {
  const { px, py } = lineas(cam, r);
  for (const [y, x0, x1, v] of tramos) {
    if (y >= r.filas || x0 >= r.columnas) continue;
    const fin = Math.min(x1, r.columnas - 1);
    ctx.fillStyle = estilo(v);
    ctx.fillRect(px(x0), py(y), px(fin + 1) - px(x0), py(y + 1) - py(y));
  }
}

function trazarBorde(ctx: CanvasRenderingContext2D, cam: Camara, r: RejillaTablero, b: Borde, dx = 0, dy = 0) {
  const [x0, y0, x1, y1] = extremosBorde(b);
  ctx.moveTo(cam.x + x0 * r.anchoCasilla * cam.zoom + dx, cam.y + y0 * r.altoCasilla * cam.zoom + dy);
  ctx.lineTo(cam.x + x1 * r.anchoCasilla * cam.zoom + dx, cam.y + y1 * r.altoCasilla * cam.zoom + dy);
}

/** Dentro de la rejilla actual (lo que queda fuera tras cambiarla no se dibuja). */
const dentro = (r: RejillaTablero, b: Borde) => (b.vertical ? b.x <= r.columnas && b.y < r.filas : b.x < r.columnas && b.y <= r.filas);

/** Grosor en pantalla de un muro (su grosor es en px de la imagen del mapa). */
const anchoDe = (grosor: number, cam: Camara) => Math.max(1.5, grosor * cam.zoom);

/**
 * Una puerta entera, como en un plano. Cerrada: la hoja ocupa el hueco del muro, más fina y DESPLAZADA de su línea (abajo o a la
 * derecha), así se ve que no es un muro más. Abierta: la línea del muro, discontinua.
 */
/** Un candado cerrado centrado en `(x, y)` (px de pantalla), de tamaño fijo: blanco con borde oscuro para verse sobre cualquier suelo. */
function dibujarCandado(ctx: CanvasRenderingContext2D, x: number, y: number) {
  const ancho = 12;
  const alto = 9;
  const arco = 3.6;
  ctx.save();
  ctx.setLineDash([]);
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  // El arco (asa)
  ctx.beginPath();
  ctx.arc(x, y - alto / 2, arco, Math.PI, 0);
  ctx.strokeStyle = "#18181b";
  ctx.lineWidth = 4;
  ctx.stroke();
  ctx.strokeStyle = "#f4f4f5";
  ctx.lineWidth = 2;
  ctx.stroke();
  // El cuerpo
  ctx.beginPath();
  ctx.roundRect(x - ancho / 2, y - alto / 2, ancho, alto, 2);
  ctx.fillStyle = "#f4f4f5";
  ctx.fill();
  ctx.strokeStyle = "#18181b";
  ctx.lineWidth = 1.5;
  ctx.stroke();
  // El ojo de la cerradura
  ctx.beginPath();
  ctx.arc(x, y - 0.5, 1.3, 0, Math.PI * 2);
  ctx.fillStyle = "#18181b";
  ctx.fill();
  ctx.restore();
}

function dibujarPuerta(ctx: CanvasRenderingContext2D, cam: Camara, r: RejillaTablero, t: TramoPuerta) {
  const fuera = t.vertical ? t.linea > r.columnas || t.desde >= r.filas : t.linea > r.filas || t.desde >= r.columnas;
  if (fuera) return;
  const hasta = Math.min(t.hasta, (t.vertical ? r.filas : r.columnas) - 1);
  const ancho = anchoDe(t.grosor, cam);
  const hoja = Math.max(2, ancho * 0.55);
  // A pantalla: a lo largo de la línea y en la línea
  const a = (pos: number) => (t.vertical ? cam.y + pos * r.altoCasilla * cam.zoom : cam.x + pos * r.anchoCasilla * cam.zoom);
  const l = t.vertical ? cam.x + t.linea * r.anchoCasilla * cam.zoom : cam.y + t.linea * r.altoCasilla * cam.zoom;
  const punto = (largo: number, perp: number): [number, number] => (t.vertical ? [perp, largo] : [largo, perp]);
  const [ini, fin] = [a(t.desde), a(hasta + 1)];
  ctx.lineCap = "butt";
  ctx.strokeStyle = cssMuro(t.color);
  ctx.lineWidth = hoja;
  ctx.beginPath();
  if (!t.abierta) {
    const desplazada = l + (t.atras ? -1 : 1) * Math.max(2, ancho * 0.45);
    ctx.moveTo(...punto(ini, desplazada));
    ctx.lineTo(...punto(fin, desplazada));
    ctx.stroke();
    if (t.candado) dibujarCandado(ctx, ...punto((ini + fin) / 2, l));
    return;
  }
  // Abierta: la misma línea, discontinua (sin hoja girada)
  const trazo = Math.max(4, hoja * 2.5);
  ctx.setLineDash([trazo, trazo]);
  ctx.moveTo(...punto(ini, l));
  ctx.lineTo(...punto(fin, l));
  ctx.stroke();
  ctx.setLineDash([]);
}

/** El suelo de la mazmorra (su propio canvas, debajo de los decorados). */
export function dibujarSuelo(ctx: CanvasRenderingContext2D, cam: Camara, r: RejillaTablero, m: Mazmorra | null | undefined, o: Pick<OpcionesDibujoMazmorra, "creador" | "ver">) {
  if (m && (!o.creador || o.ver.suelo)) rellenarTramos(ctx, cam, r, m.suelo ?? [], (v) => css(desempaquetar(v)));
}

/** Todo lo de la mazmorra que va ENCIMA de los decorados (el suelo lo pinta `dibujarSuelo`, debajo). */
export function dibujarMazmorra(ctx: CanvasRenderingContext2D, cam: Camara, r: RejillaTablero, m: Mazmorra | null | undefined, o: OpcionesDibujoMazmorra) {
  ctx.save();
  if (m) {
    // 0. Lo que no es mazmorra, negro (tapa también los decorados que caen fuera)
    if (m.ocultar_fuera) negroFuera(ctx, cam, r, m, o.creador ? NEGRO_FUERA_CREADOR : NEGRO_FUERA);
    // Un jugador: el suelo por descubrir, negro del todo (con «negro fuera» ya lo es: Rust no lo manda)
    if (o.jugador) rellenarTramos(ctx, cam, r, m.niebla ?? [], () => NEGRO_FUERA);
    // 1. (El suelo va en su canvas, debajo de los decorados.) Un jugador: lo explorado que ahora no ve, atenuado; lo oscuro que no ve, a oscuras
    if (o.jugador) {
      const velos = velosDeNiebla(m);
      rellenarTramos(ctx, cam, r, velos.atenuado, () => VELO_EXPLORADO);
      rellenarTramos(ctx, cam, r, velos.oscuro, () => VELO_OSCURO);
      rellenarTramos(ctx, cam, r, velos.penumbra, () => VELO_PENUMBRA);
      // Lo que se ve en parte (el borde del cono): tan claro como la parte que se ve
      rellenarTramos(ctx, cam, r, velos.parcial, (v) => `rgba(0, 0, 0, ${v / 100})`);
    }
    // 2. Ayudas del modo creador: oscuridad y zona inicial
    if (o.creador && o.ver.oscuridad) rellenarTramos(ctx, cam, r, m.oscuro ?? [], () => "rgba(8, 8, 35, 0.55)");
    if (o.creador && o.ver.inicial) {
      rellenarTramos(ctx, cam, r, m.inicial ?? [], () => "rgba(56, 189, 248, 0.22)");
    }
    // 3. Muros y, en su hueco, las puertas
    if (!o.creador || o.ver.muros) {
      ctx.lineCap = "square";
      for (const w of m.muros ?? []) {
        if (w.puerta != null || !dentro(r, w.borde)) continue;
        ctx.beginPath();
        trazarBorde(ctx, cam, r, w.borde);
        ctx.strokeStyle = cssMuro(w.color);
        ctx.lineWidth = anchoDe(w.grosor, cam);
        ctx.stroke();
      }
      for (const t of tramosDePuertas(m.muros)) dibujarPuerta(ctx, cam, r, t);
    }
    // 4. Luces (modo creador): el radio que alcanza y un sol en su casilla
    if (o.creador && o.ver.luces) {
      for (const l of m.luces ?? []) {
        if (l.x >= r.columnas || l.y >= r.filas) continue;
        const cx = cam.x + (l.x + 0.5) * r.anchoCasilla * cam.zoom;
        const cy = cam.y + (l.y + 0.5) * r.altoCasilla * cam.zoom;
        // Una casilla = un metro
        const radio = l.radio * r.anchoCasilla * cam.zoom;
        ctx.beginPath();
        ctx.arc(cx, cy, radio, 0, Math.PI * 2);
        ctx.fillStyle = "rgba(250, 204, 21, 0.07)";
        ctx.fill();
        ctx.setLineDash([6, 5]);
        ctx.strokeStyle = "rgba(250, 204, 21, 0.75)";
        ctx.lineWidth = 1.5;
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.beginPath();
        ctx.arc(cx, cy, Math.max(3, Math.min(r.anchoCasilla, r.altoCasilla) * cam.zoom * 0.22), 0, Math.PI * 2);
        ctx.fillStyle = "rgba(250, 204, 21, 0.95)";
        ctx.fill();
      }
    }
  }
  // 5. Lo seleccionado
  const s = o.seleccion;
  if (o.creador && s && m) {
    const { px, py } = lineas(cam, r);
    ctx.fillStyle = "rgba(56, 189, 248, 0.3)";
    ctx.strokeStyle = "rgba(125, 211, 252, 0.95)";
    ctx.lineWidth = 1;
    for (const k of [...s.casillas, ...s.oscuras]) {
      const [x, y] = k.split(",").map(Number);
      ctx.fillRect(px(x), py(y), px(x + 1) - px(x), py(y + 1) - py(y));
    }
    for (const w of m.muros ?? []) {
      if (!s.bordes.has(claveBorde(w.borde))) continue;
      ctx.beginPath();
      trazarBorde(ctx, cam, r, w.borde);
      ctx.lineWidth = anchoDe(w.grosor, cam) + 5;
      ctx.strokeStyle = "rgba(56, 189, 248, 0.55)";
      ctx.stroke();
    }
    for (const l of m.luces ?? []) {
      if (!s.luces.has(claveCasilla(l.x, l.y))) continue;
      ctx.beginPath();
      ctx.arc(px(l.x) + (px(l.x + 1) - px(l.x)) / 2, py(l.y) + (py(l.y + 1) - py(l.y)) / 2, Math.min(r.anchoCasilla, r.altoCasilla) * cam.zoom * 0.42, 0, Math.PI * 2);
      ctx.lineWidth = 3;
      ctx.strokeStyle = "rgba(56, 189, 248, 0.95)";
      ctx.stroke();
    }
    // Los decorados elegidos: su contorno (girado) y, con uno solo, sus asas
    const aPantalla = (q: { x: number; y: number }): [number, number] => [cam.x + q.x * cam.zoom, cam.y + q.y * cam.zoom];
    const elegidos = (m.decorados ?? []).filter((d) => s.decorados.has(d.id));
    for (const d of elegidos) {
      const esquinas = esquinasDecorado(d, r).map(aPantalla);
      ctx.beginPath();
      esquinas.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
      ctx.closePath();
      ctx.setLineDash([6, 4]);
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = "rgba(125, 211, 252, 0.95)";
      ctx.stroke();
      ctx.setLineDash([]);
    }
    if (o.asasDecorado && elegidos.length === 1) {
      const d = elegidos[0];
      const esquinas = esquinasDecorado(d, r).map(aPantalla);
      const giro = aPantalla(asaDeGiro(d, r, o.asasDecorado.separacion));
      const { cx, cy, h, rot } = decoradoEnPx(d, r);
      const a = (rot * Math.PI) / 180;
      // El palito que une el borde de arriba con el asa de giro
      ctx.beginPath();
      ctx.moveTo(...aPantalla({ x: cx + Math.sin(a) * (h / 2), y: cy - Math.cos(a) * (h / 2) }));
      ctx.lineTo(...giro);
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = "rgba(125, 211, 252, 0.95)";
      ctx.stroke();
      ctx.fillStyle = "#f0f9ff";
      ctx.strokeStyle = "#0284c7";
      for (const [x, y] of esquinas) {
        ctx.fillRect(x - 4.5, y - 4.5, 9, 9);
        ctx.strokeRect(x - 4.5, y - 4.5, 9, 9);
      }
      for (const [x, y] of ladosDecorado(d, r).map(aPantalla)) {
        ctx.fillRect(x - 3.5, y - 3.5, 7, 7);
        ctx.strokeRect(x - 3.5, y - 3.5, 7, 7);
      }
      ctx.beginPath();
      ctx.arc(giro[0], giro[1], 5.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
  }
  // 6. Lo que se está pintando: verde lo que se pone, rojo lo que se quita
  const t = o.trazo;
  if (t) {
    const { px, py } = lineas(cam, r);
    ctx.fillStyle = t.borrar ? "rgba(239, 68, 68, 0.35)" : "rgba(34, 197, 94, 0.35)";
    for (const [x, y] of t.casillas) ctx.fillRect(px(x), py(y), px(x + 1) - px(x), py(y + 1) - py(y));
    ctx.strokeStyle = t.borrar ? "rgba(239, 68, 68, 0.9)" : "rgba(34, 197, 94, 0.95)";
    ctx.lineWidth = 4;
    ctx.beginPath();
    // Las puertas sobresalen de la línea, del lado del ratón (también al borrarlas)
    const desvio = t.puertas ? Math.max(2, anchoDe(t.puertas.grosor, cam) * 0.45) : 0;
    for (const b of t.bordes) {
      if (!dentro(r, b)) continue;
      const d = (t.puertas?.atras.has(claveBorde(b)) ? -1 : 1) * desvio;
      ctx.moveTo(0, 0);
      trazarBorde(ctx, cam, r, b, b.vertical ? d : 0, b.vertical ? 0 : d);
    }
    ctx.stroke();
    // Luces que se arrastran: su círculo en el sitio nuevo
    for (const [x, y] of t.luces ?? []) {
      ctx.beginPath();
      ctx.arc((px(x) + px(x + 1)) / 2, (py(y) + py(y + 1)) / 2, Math.min(r.anchoCasilla, r.altoCasilla) * cam.zoom * 0.42, 0, Math.PI * 2);
      ctx.lineWidth = 3;
      ctx.stroke();
    }
    if (t.rect) {
      const x0 = Math.min(t.rect.desde.x, t.rect.hasta.x);
      const y0 = Math.min(t.rect.desde.y, t.rect.hasta.y);
      const x1 = Math.max(t.rect.desde.x, t.rect.hasta.x) + 1;
      const y1 = Math.max(t.rect.desde.y, t.rect.hasta.y) + 1;
      ctx.setLineDash([5, 4]);
      ctx.lineWidth = 1;
      ctx.strokeStyle = "rgba(250, 250, 250, 0.9)";
      ctx.strokeRect(px(x0) + 0.5, py(y0) + 0.5, px(x1) - px(x0), py(y1) - py(y0));
      ctx.setLineDash([]);
    }
  }
  ctx.restore();
}

/** Proporción de la miniatura de un mapa que hace Rust (`miniaturas.rs`, 256×144, recortada al centro). */
export const PROPORCION_MINIATURA_MAPA = 256 / 144;

type Caja = { x: number; y: number; w: number; h: number };

/** Región centrada de `w`×`h` con la proporción `p` (el recorte de un `cover`). */
function recorteCentrado(w: number, h: number, p: number): Caja {
  return w / h > p ? { x: (w - h * p) / 2, y: 0, w: h * p, h } : { x: 0, y: (h - w / p) / 2, w, h: w / p };
}

/**
 * Dónde cae el mapa entero (`ancho`×`alto`) dentro de un hueco de `cw`×`ch` que enseña su miniatura con `object-fit: cover`: la
 * miniatura ya es el centro del mapa recortado a 16:9, y el `cover` vuelve a recortar su centro. Así la mazmorra se dibuja encima
 * justo donde va.
 */
export function cajaSobreMiniatura(ancho: number, alto: number, cw: number, ch: number): Caja {
  const r1 = recorteCentrado(ancho, alto, PROPORCION_MINIATURA_MAPA);
  const r2 = recorteCentrado(r1.w, r1.h, cw / ch);
  const escala = cw / r2.w;
  return { x: -(r1.x + r2.x) * escala, y: -(r1.y + r2.y) * escala, w: ancho * escala, h: alto * escala };
}

/** El mapa entero centrado dentro de un hueco de `cw`×`ch` (sin recortar: un mapa sin imagen enseña toda su mazmorra). */
export function cajaContenida(ancho: number, alto: number, cw: number, ch: number): Caja {
  const escala = Math.min(cw / ancho, ch / alto);
  return { x: (cw - ancho * escala) / 2, y: (ch - alto * escala) / 2, w: ancho * escala, h: alto * escala };
}

/**
 * La mazmorra a escala dentro de un rectángulo (la miniatura del mapa en la lista): el suelo y los muros. `caja` es el rectángulo del
 * canvas donde cae el mapa entero (con el recorte de un `object-fit: cover` ya aplicado).
 */
export function dibujarMazmorraEn(
  ctx: CanvasRenderingContext2D,
  m: Mazmorra,
  r: RejillaTablero,
  caja: { x: number; y: number; w: number; h: number },
  /** Las imágenes ya cargadas de los decorados (por ruta); los que aún no tienen la suya no se dibujan. */
  imagenes?: ReadonlyMap<string, CanvasImageSource>
) {
  const cam: Camara = { x: caja.x, y: caja.y, zoom: caja.w / r.ancho };
  rellenarTramos(ctx, cam, r, m.suelo ?? [], (v) => css(desempaquetar(v)));
  // Los decorados, entre el suelo y lo negro de fuera (como en el tablero)
  for (const d of ordenDeDibujo(m.decorados ?? [])) {
    const img = imagenes?.get(d.ruta);
    if (!img) continue;
    const { cx, cy, w, h, rot } = decoradoEnPx(d, r);
    ctx.save();
    ctx.globalAlpha = d.opacidad / 255;
    ctx.translate(cam.x + cx * cam.zoom, cam.y + cy * cam.zoom);
    ctx.rotate((rot * Math.PI) / 180);
    ctx.scale(d.espejo_x ? -1 : 1, d.espejo_y ? -1 : 1);
    ctx.drawImage(img, (-w / 2) * cam.zoom, (-h / 2) * cam.zoom, w * cam.zoom, h * cam.zoom);
    ctx.restore();
  }
  if (m.ocultar_fuera) negroFuera(ctx, cam, r, m, NEGRO_FUERA);
  ctx.save();
  ctx.lineWidth = 1;
  for (const w of m.muros ?? []) {
    if (!dentro(r, w.borde)) continue;
    ctx.beginPath();
    trazarBorde(ctx, cam, r, w.borde);
    ctx.strokeStyle = cssMuro(w.color);
    ctx.stroke();
  }
  ctx.restore();
}
