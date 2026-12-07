// src/lib/mazmorra.ts
// La MAZMORRA de un mapa (modo creador): tipos copiados de src-tauri/src/tablero_general/mazmorra.rs y la geometría pura que
// usa la pantalla (qué borde está bajo el ratón, el perímetro de un rectángulo, el estilo común de una selección...). Rust
// valida y resuelve cada edición (los muros automáticos del contorno del suelo los pone Rust): aquí solo se construye la
// petición y se dibuja.
import type { Casilla } from "$lib/partida.svelte";
import { casillasOcupadas, type Lados, type RejillaTablero } from "$lib/tablero";

/** Las casillas `x0..=x1` de la fila `y` con el valor `v`: `[y, x0, x1, v]`. */
export type Tramo = [number, number, number, number];
export type Capa = Tramo[];

/** El borde de ARRIBA de (x, y) o, si `vertical`, el de su IZQUIERDA. */
export interface Borde {
  x: number;
  y: number;
  vertical: boolean;
}

export interface Muro {
  borde: Borde;
  /** RGBA. Los muros son siempre opacos (Rust guarda A = 255): la opacidad es solo del suelo. */
  color: [number, number, number, number];
  grosor: number;
  automatico?: boolean;
  /** `true`/`false` (abierta/cerrada) si es una puerta. */
  puerta?: boolean | null;
  /** La puerta se puso sobre un muro: al quitarla con Puertas vuelve a ser ese muro (si no, desaparece). */
  sobre_muro?: boolean;
  /** Puerta cerrada: la hoja va arriba / a la izquierda de la línea (si no, abajo / a la derecha). */
  atras?: boolean;
  /** Puerta con candado: está cerrada y ningún jugador la abre; el host se lo quita pulsándola. */
  candado?: boolean;
}

export interface Luz {
  x: number;
  y: number;
  /** Metros (una casilla = un metro). */
  radio: number;
}

/**
 * Un DECORADO: una imagen libre sobre el mapa (no va por casillas). En casillas CON DECIMALES: `x`, `y` es su centro y
 * `ancho` × `alto` su tamaño sin girar; `rotacion` en grados (sentido del reloj, [0, 360)); `opacidad` 0..255. Se dibujan por
 * `(orden, id)` entre el suelo y la niebla. `ruta` es su imagen (`imagenes/…`).
 */
export interface Decorado {
  id: number;
  ruta: string;
  x: number;
  y: number;
  ancho: number;
  alto: number;
  rotacion: number;
  opacidad: number;
  orden: number;
  /** Vuelta como un espejo, en los ejes del propio decorado (ya girado): izquierda-derecha / arriba-abajo. */
  espejo_x?: boolean;
  espejo_y?: boolean;
}

export const MAX_LADO_DECORADO = 100;
export const MIN_LADO_DECORADO = 0.1;
/** Lado largo (casillas) con que nace un decorado puesto desde el banco. */
export const LADO_INICIAL_DECORADO = 2;

export interface Mazmorra {
  /** Valor = color RGBA empaquetado (`empaquetar`). */
  suelo?: Capa;
  oscuro?: Capa;
  inicial?: Capa;
  explorado?: Capa;
  muros?: Muro[];
  luces?: Luz[];
  /** En orden de dibujo (`(orden, id)`). */
  decorados?: Decorado[];
  /** Lo que no es mazmorra se ve negro, como si no existiera (dentro, el suelo con transparencia deja ver el fondo). */
  ocultar_fuera?: boolean;
  /** Solo en lo que recibe un jugador (derivado, ver `vision::vista_mazmorra`): lo que ven ahora las fichas de los jugadores. */
  visible?: Capa;
  /** Solo en lo que recibe un jugador: el suelo por descubrir (se pinta negro). Vacío con `ocultar_fuera`. */
  niebla?: Capa;
  /** Solo en lo que recibe un jugador: lo visible que toca algo que no se ve por estar A OSCURAS (no por un muro): a media luz. */
  penumbra?: Capa;
  /** Solo en lo que recibe un jugador: lo que se ve EN PARTE (el borde del cono que dejan las esquinas), `v` = % visto (1..99). */
  parcial?: Capa;
}

/** Opacidad de cada velo de la niebla de un jugador (`dibujoMazmorra` los pinta con ella). */
export const OPACIDAD_VELO = { explorado: 0.35, oscuro: 0.65, penumbra: 0.5 } as const;

/**
 * Los velos de la niebla de un jugador (mazmorra tal como la recibe, `vista_mazmorra`). Puro, para el dibujo; cada casilla lleva
 * como mucho UN velo (antes lo explorado y oscuro llevaba dos y quedaba casi negro):
 * - `atenuado`: el suelo explorado que no se ve ahora (sea claro u oscuro): velo suave, se recuerda.
 * - `oscuro`: lo oscuro que no se ve ahora y no es suelo explorado (fuera de la mazmorra, en general): velo fuerte.
 * - `penumbra`: la que calcula Rust (`vista_mazmorra`): lo visible que toca una casilla que la ficha tendría a la vista pero no
 *   ve por estar A OSCURAS (y que no se recuerda): a media luz, para que el borde de la oscuridad no sea un corte seco. El borde
 *   que corta un muro (una sala vista por un pasillo estrecho) no la lleva; por eso no se puede deducir aquí de la niebla.
 * - `parcial`: las casillas que se ven EN PARTE (fracción `f`, de Rust): `v` = opacidad del velo en %, `min(1 − f, el velo que
 *   tendría sin verse)` («sin verse» = suelo explorado 0,35, suelo sin explorar 1, oscuro que no es suelo 0,65, lo demás 0), y
 *   si además lleva media luz, el mayor de los dos. Así su claridad es la parte que se ve, y una casilla ya recordada nunca queda
 *   más oscura que sus vecinas recordadas. Esas casillas no llevan ninguno de los otros velos.
 */
export function velosDeNiebla(m: Mazmorra): { atenuado: Capa; oscuro: Capa; penumbra: Capa; parcial: Capa } {
  const visible = densa(m.visible);
  const explorado = densa(m.explorado);
  const suelo = densa(m.suelo);
  const oscuro = densa(m.oscuro);
  const atenuado = new Map<string, number>();
  for (const [k] of suelo) if (explorado.has(k) && !visible.has(k)) atenuado.set(k, 1);
  const aOscuras = new Map<string, number>();
  for (const [k] of oscuro) if (!visible.has(k) && !atenuado.has(k)) aOscuras.set(k, 1);

  const penumbra = new Map<string, number>();
  for (const [k] of densa(m.penumbra)) if (visible.has(k)) penumbra.set(k, 1);

  const parcial = new Map<string, number>();
  for (const [k, pct] of densa(m.parcial)) {
    const visto = Math.min(1, Math.max(0, pct / 100));
    const sinVerse = suelo.has(k) ? (explorado.has(k) ? OPACIDAD_VELO.explorado : 1) : oscuro.has(k) ? OPACIDAD_VELO.oscuro : 0;
    let velo = Math.min(1 - visto, sinVerse);
    if (penumbra.has(k)) velo = Math.max(velo, OPACIDAD_VELO.penumbra);
    atenuado.delete(k);
    aOscuras.delete(k);
    penumbra.delete(k);
    const v = Math.round(velo * 100);
    if (v > 0) parcial.set(k, v);
  }
  return { atenuado: capaDeDensa(atenuado), oscuro: capaDeDensa(aOscuras), penumbra: capaDeDensa(penumbra), parcial: capaDeDensa(parcial) };
}

export interface EstiloMuro {
  color: [number, number, number, number];
  grosor: number;
}

export interface CambioEstilo {
  color?: [number, number, number] | null;
  opacidad?: number | null;
  grosor?: number | null;
  radio?: number | null;
}

/** Lo que se pide a `editar_mazmorra` (enum de Rust). */
export type EdicionMazmorra =
  | { Suelo: { casillas: Capa; color: [number, number, number, number] | null; muro: EstiloMuro } }
  | { Muros: { bordes: Borde[]; estilo: EstiloMuro | null } }
  | { Puertas: { bordes: Borde[]; estilo: EstiloMuro; puerta: boolean; atras?: Borde[] } }
  | { Candado: { bordes: Borde[]; candado: boolean } }
  | { Oscuridad: { casillas: Capa; oscuro: boolean } }
  | { Inicial: { casillas: Capa; visible: boolean } }
  | { Luces: { casillas: Casilla[]; radio: number | null } }
  | { Estilo: { casillas: Capa; bordes: Borde[]; luces: Casilla[]; cambio: CambioEstilo } }
  | { Borrar: { casillas: Capa; oscuras: Capa; bordes: Borde[]; luces: Casilla[]; muro: EstiloMuro; decorados?: number[] } }
  | { Mover: { casillas: Capa; oscuras: Capa; bordes: Borde[]; luces: Casilla[]; dx: number; dy: number; muro: EstiloMuro; decorados?: number[] } }
  /** Pega lo copiado (`ContenidoCopiado`: datos, no ids) desplazado `dx`, `dy` casillas. */
  | { Pegar: ContenidoCopiado & { dx: number; dy: number; muro: EstiloMuro } }
  /** `id: 0` = uno nuevo (Rust le da el suyo). */
  | { Decorados: { poner: Decorado[] } }
  | { QuitarDecorados: { ids: number[] } }
  | { OcultarFuera: boolean }
  | "OlvidarExplorado";

export const MAX_GROSOR_MURO = 20;
export const MAX_RADIO_LUZ = 1000;
/** Lo que tiene que estar el puntero de un borde (en casillas) para que cuente al arrastrar o al seleccionar. */
export const TOLERANCIA_BORDE = 0.25;
/** Al trazar muros, a cada extremo del borde se ignora esta fracción de su largo: solo cuenta pasar por su centro. */
export const MARGEN_CENTRO_BORDE = 0.25;
/** Casillas como mucho de un mapa con mazmorra (igual que `MAX_CASILLAS_MAPA` de Rust). */
export const MAX_CASILLAS_MAPA = 250_000;

// ---------------------------------------------------------------------------
// Claves y capas
// ---------------------------------------------------------------------------

export const claveCasilla = (x: number, y: number) => `${x},${y}`;
export const claveBorde = (b: Borde) => `${b.x},${b.y},${b.vertical ? "v" : "h"}`;

/** Una capa como mapa «x,y» → valor. */
export function densa(capa: Capa | undefined): Map<string, number> {
  const d = new Map<string, number>();
  for (const [y, x0, x1, v] of capa ?? []) for (let x = x0; x <= x1; x++) d.set(claveCasilla(x, y), v);
  return d;
}

/** Casillas `[x, y]` → tramos por fila (valor 1), ordenados como los de Rust. */
export function capaDeCasillas(casillas: Iterable<readonly [number, number]>): Capa {
  const unicas = new Map<string, readonly [number, number]>();
  for (const c of casillas) unicas.set(claveCasilla(c[0], c[1]), c);
  const orden = [...unicas.values()].sort((a, b) => a[1] - b[1] || a[0] - b[0]);
  const capa: Capa = [];
  for (const [x, y] of orden) {
    const ultimo = capa[capa.length - 1];
    if (ultimo && ultimo[0] === y && ultimo[2] + 1 === x) ultimo[2] = x;
    else capa.push([y, x, x, 1]);
  }
  return capa;
}

/** Mapa «x,y» → valor de vuelta a tramos (juntando las casillas seguidas con el mismo valor). */
export function capaDeDensa(d: ReadonlyMap<string, number>): Capa {
  const orden = [...d.entries()].map(([k, v]) => [...k.split(",").map(Number), v] as [number, number, number]);
  orden.sort((a, b) => a[1] - b[1] || a[0] - b[0]);
  const capa: Capa = [];
  for (const [x, y, v] of orden) {
    const ultimo = capa[capa.length - 1];
    if (ultimo && ultimo[0] === y && ultimo[2] + 1 === x && ultimo[3] === v) ultimo[2] = x;
    else capa.push([y, x, x, v]);
  }
  return capa;
}

export function contar(capa: Capa | undefined): number {
  return (capa ?? []).reduce((n, [, x0, x1]) => n + Math.max(0, x1 - x0 + 1), 0);
}

/** RGBA → el `u32` de un tramo del suelo (igual que `empaquetar` de Rust). */
export function empaquetar([r, g, b, a]: readonly number[]): number {
  return ((r & 255) * 0x1000000 + ((g & 255) << 16) + ((b & 255) << 8) + (a & 255)) >>> 0;
}

export function desempaquetar(v: number): [number, number, number, number] {
  return [(v >>> 24) & 255, (v >>> 16) & 255, (v >>> 8) & 255, v & 255];
}

export const hexDe = (rgb: readonly number[]) => "#" + rgb.slice(0, 3).map((v) => v.toString(16).padStart(2, "0")).join("");

export function rgbDeHex(hex: string): [number, number, number] {
  const n = parseInt(hex.replace("#", "").padEnd(6, "0").slice(0, 6), 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** Color «#rrggbb» + opacidad 0..1 → RGBA 0..255. */
export function rgba(hex: string, opacidad: number): [number, number, number, number] {
  return [...rgbDeHex(hex), Math.round(Math.min(1, Math.max(0, opacidad)) * 255)];
}

// ---------------------------------------------------------------------------
// Bordes
// ---------------------------------------------------------------------------

export function bordeValido(r: Pick<RejillaTablero, "columnas" | "filas">, b: Borde): boolean {
  if (b.x < 0 || b.y < 0) return false;
  return b.vertical ? b.x <= r.columnas && b.y < r.filas : b.x < r.columnas && b.y <= r.filas;
}

/**
 * El borde más cercano a un punto del mapa (px del mapa) y a qué distancia está, en casillas (0 = encima de la línea,
 * 0,5 = en el centro de la casilla). `null` si el punto cae fuera del mapa.
 */
export function bordeMasCercano(
  r: RejillaTablero,
  px: number,
  py: number,
  soloCentro = false
): { borde: Borde; distancia: number } | null {
  if (!(px >= 0 && py >= 0 && px <= r.ancho && py <= r.alto)) return null;
  const fx = px / r.anchoCasilla;
  const fy = py / r.altoCasilla;
  const lineaX = Math.round(fx);
  const lineaY = Math.round(fy);
  const dx = Math.abs(fx - lineaX);
  const dy = Math.abs(fy - lineaY);
  const columna = Math.min(r.columnas - 1, Math.max(0, Math.floor(fx)));
  const fila = Math.min(r.filas - 1, Math.max(0, Math.floor(fy)));
  const vertical = dx <= dy;
  // Al trazar, solo vale la parte central del borde (a lo largo de él): cerca de las esquinas el pulso temblón
  // tocaría también los bordes perpendiculares
  if (soloCentro) {
    const a = vertical ? fy - Math.floor(fy) : fx - Math.floor(fx);
    if (a < MARGEN_CENTRO_BORDE || a > 1 - MARGEN_CENTRO_BORDE) return null;
  }
  const borde: Borde = vertical ? { x: lineaX, y: fila, vertical: true } : { x: columna, y: lineaY, vertical: false };
  return bordeValido(r, borde) ? { borde, distancia: Math.min(dx, dy) } : null;
}

/** Las casillas de una línea recta desde `a` hasta `b`, en el eje en el que más se ha movido (horizontal si empatan). */
export function lineaRectaCasillas(a: Casilla, b: Casilla): Casilla[] {
  const horizontal = Math.abs(b.x - a.x) >= Math.abs(b.y - a.y);
  const casillas: Casilla[] = [];
  if (horizontal) for (let x = Math.min(a.x, b.x); x <= Math.max(a.x, b.x); x++) casillas.push({ x, y: a.y });
  else for (let y = Math.min(a.y, b.y); y <= Math.max(a.y, b.y); y++) casillas.push({ x: a.x, y });
  return casillas;
}

/**
 * Los bordes de un muro recto desde el punto `a` hasta el `b` (px del mapa): sobre la línea de la rejilla más cercana a `a`,
 * en el eje en el que más se ha movido el puntero. Solo los que caben en el mapa.
 */
/** Si el puntero `p` (px del mapa) está del lado de arriba / izquierda de la línea de ese borde (donde sobresale la hoja de una puerta). */
export function ladoAtras(r: RejillaTablero, b: Borde, p: { x: number; y: number }): boolean {
  return b.vertical ? p.x < b.x * r.anchoCasilla : p.y < b.y * r.altoCasilla;
}

export function lineaRectaBordes(r: RejillaTablero, a: { x: number; y: number }, b: { x: number; y: number }): Borde[] {
  const [ax, ay] = [a.x / r.anchoCasilla, a.y / r.altoCasilla];
  const [bx, by] = [b.x / r.anchoCasilla, b.y / r.altoCasilla];
  const horizontal = Math.abs(bx - ax) >= Math.abs(by - ay);
  const bordes: Borde[] = [];
  if (horizontal) {
    const y = Math.round(ay);
    for (let x = Math.floor(Math.min(ax, bx)); x <= Math.floor(Math.max(ax, bx)); x++) bordes.push({ x, y, vertical: false });
  } else {
    const x = Math.round(ax);
    for (let y = Math.floor(Math.min(ay, by)); y <= Math.floor(Math.max(ay, by)); y++) bordes.push({ x, y, vertical: true });
  }
  return bordes.filter((e) => bordeValido(r, e));
}

/** Los bordes del contorno de un rectángulo de casillas (esquinas en cualquier orden). */
export function perimetro(a: Casilla, b: Casilla): Borde[] {
  const [x0, x1, y0, y1] = [Math.min(a.x, b.x), Math.max(a.x, b.x), Math.min(a.y, b.y), Math.max(a.y, b.y)];
  const bordes: Borde[] = [];
  for (let x = x0; x <= x1; x++) bordes.push({ x, y: y0, vertical: false }, { x, y: y1 + 1, vertical: false });
  for (let y = y0; y <= y1; y++) bordes.push({ x: x0, y, vertical: true }, { x: x1 + 1, y, vertical: true });
  return bordes;
}

/** Todos los bordes de un rectángulo de casillas, los de dentro y los del contorno. */
export function bordesDentro(a: Casilla, b: Casilla): Borde[] {
  const [x0, x1, y0, y1] = [Math.min(a.x, b.x), Math.max(a.x, b.x), Math.min(a.y, b.y), Math.max(a.y, b.y)];
  const bordes: Borde[] = [];
  for (let y = y0; y <= y1 + 1; y++) for (let x = x0; x <= x1; x++) bordes.push({ x, y, vertical: false });
  for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1 + 1; x++) bordes.push({ x, y, vertical: true });
  return bordes;
}

/** Las casillas `[x, y]` de un rectángulo (esquinas en cualquier orden). */
export function casillasDe(a: Casilla, b: Casilla): [number, number][] {
  const casillas: [number, number][] = [];
  for (let y = Math.min(a.y, b.y); y <= Math.max(a.y, b.y); y++)
    for (let x = Math.min(a.x, b.x); x <= Math.max(a.x, b.x); x++) casillas.push([x, y]);
  return casillas;
}

/** Los dos extremos de un borde, en coordenadas de casilla (líneas de la rejilla). */
export function extremosBorde(b: Borde): [number, number, number, number] {
  return b.vertical ? [b.x, b.y, b.x, b.y + 1] : [b.x, b.y, b.x + 1, b.y];
}

/**
 * Con «negro fuera», un JUGADOR solo pone sus fichas en lo descubierto: todo el cuerpo sobre el suelo que ha recibido (con «negro
 * fuera» Rust solo le manda el suelo explorado, de la zona inicial o visible ahora). Es lo mismo que comprueba el host
 * (`vision::en_lo_descubierto`); aquí sirve para no intentarlo (la ficha saltaría allí y volvería).
 */
export function enLoDescubierto(m: Mazmorra | null | undefined, centro: Casilla, lados: Lados): boolean {
  if (!m?.ocultar_fuera) return true;
  // Como `vision::en_lo_descubierto`: suelo explorado (con la zona inicial) o visible ahora. No basta con el suelo recibido:
  // también trae el de las casillas que solo se ven en parte (`parcial`), que no cuentan.
  const suelo = densa(m.suelo);
  const explorado = densa(m.explorado);
  const visible = densa(m.visible);
  return casillasOcupadas(centro, lados).every((c) => {
    const k = claveCasilla(c.x, c.y);
    return suelo.has(k) && (explorado.has(k) || visible.has(k));
  });
}

/** Una puerta entera para dibujarla: bordes de puerta seguidos en la misma línea y en el mismo estado (como `grupo_puerta` en Rust). */
export interface TramoPuerta {
  vertical: boolean;
  /** La línea de la rejilla: x de un borde vertical, y de uno horizontal. */
  linea: number;
  /** Las casillas que cubre a lo largo de la línea: `desde..=hasta`. */
  desde: number;
  hasta: number;
  abierta: boolean;
  /** El mayor grosor de sus bordes. */
  grosor: number;
  /** El color de la hoja (el de sus bordes: es propio de la puerta, no el del muro). */
  color: Muro["color"];
  /** La hoja cerrada va arriba / a la izquierda de la línea. */
  atras: boolean;
  /** Tiene candado (se dibuja uno en su centro). */
  candado: boolean;
}

/** ¿Tiene candado la puerta de ese borde? */
export function tieneCandado(m: Mazmorra | null | undefined, borde: Borde): boolean {
  const k = claveBorde(borde);
  return (m?.muros ?? []).some((w) => w.candado === true && claveBorde(w.borde) === k);
}

/**
 * Con la herramienta Puertas, un clic (un solo borde) sobre una puerta que YA existe pone o quita su candado (de la puerta entera:
 * Rust toma el grupo). `null` si no es ese caso (entonces es poner una puerta de siempre).
 */
export function candadoDeClic(m: Mazmorra | null | undefined, bordes: readonly Borde[]): EdicionMazmorra | null {
  if (bordes.length !== 1) return null;
  const k = claveBorde(bordes[0]);
  const muro = (m?.muros ?? []).find((w) => claveBorde(w.borde) === k);
  if (muro?.puerta == null) return null;
  return { Candado: { bordes: [bordes[0]], candado: !muro.candado } };
}

export function tramosDePuertas(muros: readonly Muro[] | undefined): TramoPuerta[] {
  const puertas = (muros ?? [])
    .filter((w) => w.puerta != null)
    .map((w) => ({
      vertical: w.borde.vertical,
      linea: w.borde.vertical ? w.borde.x : w.borde.y,
      pos: w.borde.vertical ? w.borde.y : w.borde.x,
      abierta: w.puerta === true,
      grosor: w.grosor,
      color: w.color,
      atras: w.atras === true,
      candado: w.candado === true
    }))
    .sort((a, b) => Number(a.vertical) - Number(b.vertical) || a.linea - b.linea || a.pos - b.pos);
  const tramos: TramoPuerta[] = [];
  for (const p of puertas) {
    const t = tramos[tramos.length - 1];
    if (t && t.vertical === p.vertical && t.linea === p.linea && t.hasta + 1 === p.pos && t.abierta === p.abierta && t.color.join() === p.color.join() && t.atras === p.atras && t.candado === p.candado) {
      t.hasta = p.pos;
      t.grosor = Math.max(t.grosor, p.grosor);
    } else {
      tramos.push({ vertical: p.vertical, linea: p.linea, desde: p.pos, hasta: p.pos, abierta: p.abierta, grosor: p.grosor, color: p.color, atras: p.atras, candado: p.candado });
    }
  }
  return tramos;
}

/**
 * La puerta que abre o cierra un clic en el modo normal: la de la línea bajo el punto (cerca de ella) o, si no, una de los
 * lados de la casilla pulsada (la más cercana al punto): basta con pulsar la casilla de al lado. `p` en px del mapa.
 */
export function puertaEn(m: Mazmorra | null | undefined, r: RejillaTablero, p: { x: number; y: number }): Borde | null {
  const puertas = new Set((m?.muros ?? []).filter((w) => w.puerta != null).map((w) => claveBorde(w.borde)));
  if (puertas.size === 0) return null;
  const cerca = bordeMasCercano(r, p.x, p.y);
  if (cerca && cerca.distancia <= TOLERANCIA_BORDE && puertas.has(claveBorde(cerca.borde))) return cerca.borde;
  if (!(p.x >= 0 && p.y >= 0 && p.x < r.ancho && p.y < r.alto)) return null;
  const fx = p.x / r.anchoCasilla;
  const fy = p.y / r.altoCasilla;
  const x = Math.floor(fx);
  const y = Math.floor(fy);
  const lados: [Borde, number][] = [
    [{ x, y, vertical: false }, fy - y],
    [{ x, y: y + 1, vertical: false }, y + 1 - fy],
    [{ x, y, vertical: true }, fx - x],
    [{ x: x + 1, y, vertical: true }, x + 1 - fx]
  ];
  const suyas = lados.filter(([b]) => puertas.has(claveBorde(b))).sort((a, b) => a[1] - b[1]);
  return suyas[0]?.[0] ?? null;
}

// ---------------------------------------------------------------------------
// Selección y estilo común (como el formato de un texto en Word)
// ---------------------------------------------------------------------------

export interface SeleccionMazmorra {
  /** Claves «x,y» de casillas de suelo. */
  casillas: ReadonlySet<string>;
  /** Claves de borde (`claveBorde`) de muros y puertas. */
  bordes: ReadonlySet<string>;
  /** Claves «x,y» de luces. */
  luces: ReadonlySet<string>;
  /** Claves «x,y» de casillas oscuras. */
  oscuras: ReadonlySet<string>;
  /** Ids de decorados. */
  decorados: ReadonlySet<number>;
}

export const seleccionVacia = (): SeleccionMazmorra => ({ casillas: new Set(), bordes: new Set(), luces: new Set(), oscuras: new Set(), decorados: new Set() });

export const haySeleccion = (s: SeleccionMazmorra) => s.casillas.size + s.bordes.size + s.luces.size + s.oscuras.size + s.decorados.size > 0;

/** Lo que tienen en común los elementos seleccionados: cada campo es `null` si hay varios valores distintos o ninguno. */
export interface EstiloComun {
  color: string | null;
  opacidad: number | null;
  grosor: number | null;
  radio: number | null;
}

const unico = <T>(valores: T[]): T | null => (valores.length > 0 && valores.every((v) => v === valores[0]) ? valores[0] : null);

/** El color comparte suelo y muros (solo RGB); la opacidad es solo del suelo (los muros son opacos). */
export function estiloComun(m: Mazmorra | null | undefined, s: SeleccionMazmorra): EstiloComun {
  const suelo = densa(m?.suelo);
  const delSuelo: number[][] = [];
  for (const k of s.casillas) {
    const v = suelo.get(k);
    if (v !== undefined) delSuelo.push(desempaquetar(v));
  }
  const muros = (m?.muros ?? []).filter((w) => s.bordes.has(claveBorde(w.borde)));
  const luces = (m?.luces ?? []).filter((l) => s.luces.has(claveCasilla(l.x, l.y)));
  const opacidad = unico(delSuelo.map((c) => c[3]));
  return {
    color: unico([...delSuelo, ...muros.map((w) => w.color)].map(hexDe)),
    opacidad: opacidad === null ? null : opacidad / 255,
    grosor: unico(muros.map((w) => w.grosor)),
    radio: unico(luces.map((l) => l.radio))
  };
}

/**
 * La mazmorra con un cambio de estilo aplicado a lo seleccionado, solo para verlo en pantalla mientras se arrastra un control
 * (lo mismo que hace `Estilo` en Rust: color y opacidad al suelo; color y grosor a los muros, que siguen opacos; radio a las luces).
 */
export function conEstilo(m: Mazmorra, s: SeleccionMazmorra, cambio: CambioEstilo): Mazmorra {
  const nueva: Mazmorra = { ...m };
  if (cambio.color != null || cambio.opacidad != null) {
    const suelo = densa(m.suelo);
    let cambia = false;
    for (const k of s.casillas) {
      const v = suelo.get(k);
      if (v === undefined) continue;
      const [r, g, b, a] = desempaquetar(v);
      const [nr, ng, nb] = cambio.color ?? [r, g, b];
      suelo.set(k, empaquetar([nr, ng, nb, cambio.opacidad ?? a]));
      cambia = true;
    }
    if (cambia) nueva.suelo = capaDeDensa(suelo);
  }
  if (cambio.color != null || cambio.grosor != null) {
    nueva.muros = (m.muros ?? []).map((w) =>
      s.bordes.has(claveBorde(w.borde))
        ? { ...w, color: [...(cambio.color ?? w.color.slice(0, 3)), 255] as Muro["color"], grosor: cambio.grosor ?? w.grosor }
        : w
    );
  }
  if (cambio.radio != null) {
    const radio = cambio.radio;
    nueva.luces = (m.luces ?? []).map((l) => (s.luces.has(claveCasilla(l.x, l.y)) ? { ...l, radio } : l));
  }
  return nueva;
}

/** Los tipos de cosa que tienen estilo propio (el panel de una selección enseña uno por cada tipo elegido). */
export type TipoEstilo = "suelo" | "muros" | "puertas" | "luces";

/** De la selección, solo lo que existe de ese tipo (así un cambio de estilo toca solo ese tipo). */
export function soloTipo(m: Mazmorra | null | undefined, s: SeleccionMazmorra, tipo: TipoEstilo): SeleccionMazmorra {
  const vacia = seleccionVacia();
  if (tipo === "suelo") {
    const suelo = densa(m?.suelo);
    return { ...vacia, casillas: new Set([...s.casillas].filter((k) => suelo.has(k))) };
  }
  if (tipo === "luces") {
    const hay = new Set((m?.luces ?? []).map((l) => claveCasilla(l.x, l.y)));
    return { ...vacia, luces: new Set([...s.luces].filter((k) => hay.has(k))) };
  }
  const puertas = tipo === "puertas";
  const bordes = (m?.muros ?? []).filter((w) => s.bordes.has(claveBorde(w.borde)) && (w.puerta != null) === puertas).map((w) => claveBorde(w.borde));
  return { ...vacia, bordes: new Set(bordes) };
}

/** Lo que hay de verdad de la selección en la mazmorra, para mandarlo a Rust. */
export function partesSeleccion(
  m: Mazmorra | null | undefined,
  s: SeleccionMazmorra
): { casillas: Capa; oscuras: Capa; bordes: Borde[]; luces: Casilla[]; decorados: number[] } {
  const suelo = densa(m?.suelo);
  const oscuro = densa(m?.oscuro);
  const celdas = (claves: Iterable<string>, en: Map<string, number>) =>
    [...claves].filter((k) => en.has(k)).map((k) => k.split(",").map(Number) as [number, number]);
  return {
    casillas: capaDeCasillas(celdas(s.casillas, suelo)),
    oscuras: capaDeCasillas(celdas(s.oscuras, oscuro)),
    bordes: (m?.muros ?? []).filter((w) => s.bordes.has(claveBorde(w.borde))).map((w) => w.borde),
    luces: (m?.luces ?? []).filter((l) => s.luces.has(claveCasilla(l.x, l.y))).map((l) => ({ x: l.x, y: l.y })),
    decorados: (m?.decorados ?? []).filter((d) => s.decorados.has(d.id)).map((d) => d.id)
  };
}

/** Cuánto se puede mover lo elegido sin salirse del mapa: `dx` en `[dxMin, dxMax]`, `dy` en `[dyMin, dyMax]`. */
export function rangoDeMovimiento(m: Mazmorra | null | undefined, r: Pick<RejillaTablero, "columnas" | "filas">, s: SeleccionMazmorra) {
  const rango = { dxMin: -Infinity, dxMax: Infinity, dyMin: -Infinity, dyMax: Infinity };
  const punto = (x: number, y: number, maxX: number, maxY: number) => {
    rango.dxMin = Math.max(rango.dxMin, 0 - x);
    rango.dxMax = Math.min(rango.dxMax, maxX - x);
    rango.dyMin = Math.max(rango.dyMin, 0 - y);
    rango.dyMax = Math.min(rango.dyMax, maxY - y);
  };
  const parte = partesSeleccion(m, s);
  for (const [x, y] of [...casillasDeCapa(parte.casillas), ...casillasDeCapa(parte.oscuras)]) punto(x, y, r.columnas - 1, r.filas - 1);
  for (const l of parte.luces) punto(l.x, l.y, r.columnas - 1, r.filas - 1);
  for (const b of parte.bordes) punto(b.x, b.y, b.vertical ? r.columnas : r.columnas - 1, b.vertical ? r.filas - 1 : r.filas);
  // Un decorado, por su centro (que no puede salir del mapa): en casillas enteras, como lo demás
  for (const d of (m?.decorados ?? []).filter((d) => s.decorados.has(d.id))) {
    rango.dxMin = Math.max(rango.dxMin, Math.ceil(-d.x));
    rango.dxMax = Math.min(rango.dxMax, Math.floor(r.columnas - d.x));
    rango.dyMin = Math.max(rango.dyMin, Math.ceil(-d.y));
    rango.dyMax = Math.min(rango.dyMax, Math.floor(r.filas - d.y));
  }
  return rango;
}

/** Las casillas `[x, y]` que cubre una capa. */
export function casillasDeCapa(capa: Capa): [number, number][] {
  const out: [number, number][] = [];
  for (const [y, x0, x1] of capa) for (let x = x0; x <= x1; x++) out.push([x, y]);
  return out;
}

/** La selección tras mover lo elegido `(dx, dy)` casillas (para que siga elegido en su sitio nuevo). */
export function seleccionMovida(m: Mazmorra | null | undefined, s: SeleccionMazmorra, dx: number, dy: number): SeleccionMazmorra {
  const parte = partesSeleccion(m, s);
  const claves = (celdas: [number, number][]) => new Set(celdas.map(([x, y]) => claveCasilla(x + dx, y + dy)));
  return {
    casillas: claves(casillasDeCapa(parte.casillas)),
    oscuras: claves(casillasDeCapa(parte.oscuras)),
    luces: claves(parte.luces.map((l) => [l.x, l.y] as [number, number])),
    bordes: new Set(parte.bordes.map((b) => claveBorde({ x: b.x + dx, y: b.y + dy, vertical: b.vertical }))),
    decorados: new Set(parte.decorados)
  };
}

/** ¿Cabe una mazmorra en esta rejilla? (igual que el tope de Rust). */
export const rejillaAdmiteMazmorra = (r: Pick<RejillaTablero, "columnas" | "filas">) => r.columnas * r.filas <= MAX_CASILLAS_MAPA;

// ---------------------------------------------------------------------------
// Decorados (imágenes libres)
// ---------------------------------------------------------------------------

/** Un decorado en px del mapa: centro, tamaño y giro (grados). La casilla puede no ser cuadrada: ancho y alto usan cada una la suya. */
export function decoradoEnPx(d: Decorado, r: Pick<RejillaTablero, "anchoCasilla" | "altoCasilla">) {
  return { cx: d.x * r.anchoCasilla, cy: d.y * r.altoCasilla, w: d.ancho * r.anchoCasilla, h: d.alto * r.altoCasilla, rot: d.rotacion };
}

/** ¿El punto (px del mapa) cae dentro del rectángulo girado del decorado? */
export function puntoEnDecorado(d: Decorado, r: Pick<RejillaTablero, "anchoCasilla" | "altoCasilla">, x: number, y: number): boolean {
  const p = decoradoEnPx(d, r);
  const a = (p.rot * Math.PI) / 180;
  const dx = x - p.cx;
  const dy = y - p.cy;
  // Al sistema del decorado (girar al revés)
  const lx = dx * Math.cos(a) + dy * Math.sin(a);
  const ly = -dx * Math.sin(a) + dy * Math.cos(a);
  return Math.abs(lx) <= p.w / 2 && Math.abs(ly) <= p.h / 2;
}

/** El decorado de más arriba bajo el punto (px del mapa), o `null`. */
export function decoradoEnPunto(m: Mazmorra | null | undefined, r: Pick<RejillaTablero, "anchoCasilla" | "altoCasilla">, x: number, y: number): Decorado | null {
  const ds = ordenDeDibujo(m?.decorados ?? []);
  for (let i = ds.length - 1; i >= 0; i--) if (puntoEnDecorado(ds[i], r, x, y)) return ds[i];
  return null;
}

/** Las cuatro esquinas (px del mapa) del decorado girado, en el sentido del reloj desde la de arriba a la izquierda. */
export function esquinasDecorado(d: Decorado, r: Pick<RejillaTablero, "anchoCasilla" | "altoCasilla">): { x: number; y: number }[] {
  const p = decoradoEnPx(d, r);
  const a = (p.rot * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [
    [-p.w / 2, -p.h / 2],
    [p.w / 2, -p.h / 2],
    [p.w / 2, p.h / 2],
    [-p.w / 2, p.h / 2]
  ].map(([lx, ly]) => ({ x: p.cx + lx * c - ly * s, y: p.cy + lx * s + ly * c }));
}

/** Orden de dibujo: `(orden, id)` (igual que Rust). */
export function ordenDeDibujo(ds: readonly Decorado[]): Decorado[] {
  return [...ds].sort((a, b) => a.orden - b.orden || a.id - b.id);
}

/** Los decorados cuyo CENTRO cae en el rectángulo (casillas `x0..=x1`, `y0..=y1`). */
export function decoradosEnRectangulo(m: Mazmorra | null | undefined, x0: number, y0: number, x1: number, y1: number): number[] {
  return (m?.decorados ?? []).filter((d) => d.x >= x0 && d.x <= x1 + 1 && d.y >= y0 && d.y <= y1 + 1).map((d) => d.id);
}

/** Tamaño (casillas) con que nace un decorado de una imagen de `ancho` × `alto` px: su proporción, con el lado largo `lado`. */
export function tamanoInicialDecorado(ancho: number, alto: number, lado = LADO_INICIAL_DECORADO): { ancho: number; alto: number } {
  const [w, h] = [Math.max(1, ancho), Math.max(1, alto)];
  const redondear = (v: number) => Math.max(MIN_LADO_DECORADO, Math.round(v * 1000) / 1000);
  return w >= h ? { ancho: lado, alto: redondear((lado * h) / w) } : { ancho: redondear((lado * w) / h), alto: lado };
}

/** El giro normalizado a [0, 360), con una décima. */
export function normalizarGiro(grados: number): number {
  const g = Math.round((((grados % 360) + 360) % 360) * 10) / 10;
  return g >= 360 ? 0 : g;
}

/** Lo que tienen en común los decorados elegidos (`null` = distintos o ninguno). */
export function estiloDecorados(ds: readonly Decorado[]): { ancho: number | null; alto: number | null; rotacion: number | null; opacidad: number | null } {
  return {
    ancho: unico(ds.map((d) => d.ancho)),
    alto: unico(ds.map((d) => d.alto)),
    rotacion: unico(ds.map((d) => d.rotacion)),
    opacidad: unico(ds.map((d) => d.opacidad))
  };
}

type RejillaPx = Pick<RejillaTablero, "anchoCasilla" | "altoCasilla">;

/** Un decorado a partir de su centro, tamaño y giro en px del mapa (lo inverso de `decoradoEnPx`), con los lados dentro de sus topes. */
function desdePx(d: Decorado, r: RejillaPx, cx: number, cy: number, w: number, h: number, rot: number): Decorado {
  const lado = (v: number) => Math.round(Math.min(MAX_LADO_DECORADO, Math.max(MIN_LADO_DECORADO, v)) * 1000) / 1000;
  return { ...d, x: Math.round((cx / r.anchoCasilla) * 1000) / 1000, y: Math.round((cy / r.altoCasilla) * 1000) / 1000, ancho: lado(w / r.anchoCasilla), alto: lado(h / r.altoCasilla), rotacion: normalizarGiro(rot) };
}

/** `nuevo` con los espejos de `original` cambiados donde se pide (dar la vuelta dos veces lo deja como estaba). */
function conEspejo(nuevo: Decorado, original: Decorado, cambiaX: boolean, cambiaY: boolean): Decorado {
  return { ...nuevo, espejo_x: !!original.espejo_x !== cambiaX, espejo_y: !!original.espejo_y !== cambiaY };
}

/**
 * El decorado al arrastrar su esquina `esquina` (0..3 en el sentido del reloj desde arriba a la izquierda, como `esquinasDecorado`)
 * hasta `p` (px del mapa): la esquina opuesta se queda quieta. Con `libre` cambian ancho y alto por separado; si no, conserva su
 * proporción.
 */
export function escalarDecorado(d: Decorado, r: RejillaPx, esquina: number, p: { x: number; y: number }, libre: boolean): Decorado {
  const e = esquinasDecorado(d, r);
  const fija = e[(esquina + 2) % 4];
  const { w, h, rot } = decoradoEnPx(d, r);
  const a = (rot * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  // El vector de la esquina fija al puntero, en los ejes del decorado
  const vx = (p.x - fija.x) * c + (p.y - fija.y) * s;
  const vy = -(p.x - fija.x) * s + (p.y - fija.y) * c;
  // Hacia dónde crece desde la esquina fija (la esquina arrastrada está a su derecha/abajo o a su izquierda/arriba)
  const sx = esquina === 1 || esquina === 2 ? 1 : -1;
  const sy = esquina >= 2 ? 1 : -1;
  // Si el puntero pasa al otro lado de la esquina fija, la imagen se da la vuelta (espejo) y crece hacia allí
  const dirx = Math.abs(vx) < 1 ? sx : Math.sign(vx);
  const diry = Math.abs(vy) < 1 ? sy : Math.sign(vy);
  let nw = Math.max(1, Math.abs(vx));
  let nh = Math.max(1, Math.abs(vy));
  if (!libre) {
    const k = Math.max(nw / w, nh / h);
    nw = w * k;
    nh = h * k;
  }
  // El centro nuevo: a medio camino de la esquina fija hacia la arrastrada
  const lx = (dirx * nw) / 2;
  const ly = (diry * nh) / 2;
  const nuevo = desdePx(d, r, fija.x + lx * c - ly * s, fija.y + lx * s + ly * c, nw, nh, rot);
  return conEspejo(nuevo, d, dirx !== sx, diry !== sy);
}

/** Los puntos medios de los cuatro lados (px del mapa): arriba, derecha, abajo, izquierda. */
export function ladosDecorado(d: Decorado, r: RejillaPx): { x: number; y: number }[] {
  const { cx, cy, w, h, rot } = decoradoEnPx(d, r);
  const a = (rot * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [
    [0, -h / 2],
    [w / 2, 0],
    [0, h / 2],
    [-w / 2, 0]
  ].map(([lx, ly]) => ({ x: cx + lx * c - ly * s, y: cy + lx * s + ly * c }));
}

/**
 * El decorado al arrastrar el centro de su lado `lado` (0 arriba, 1 derecha, 2 abajo, 3 izquierda, como `ladosDecorado`) hasta `p`:
 * el lado opuesto se queda quieto y solo cambia ese eje (el del decorado, ya girado). Con `mantener`, el otro eje se escala igual
 * alrededor de su centro.
 */
export function escalarLadoDecorado(d: Decorado, r: RejillaPx, lado: number, p: { x: number; y: number }, mantener: boolean): Decorado {
  const fijo = ladosDecorado(d, r)[(lado + 2) % 4];
  const { w, h, rot } = decoradoEnPx(d, r);
  const a = (rot * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  const horizontal = lado === 1 || lado === 3;
  // Eje del lado (hacia la derecha o hacia abajo del decorado) y hacia dónde crece desde el lado fijo
  const [ux, uy] = horizontal ? [c, s] : [-s, c];
  const signo = lado === 1 || lado === 2 ? 1 : -1;
  const punto = (p.x - fijo.x) * ux + (p.y - fijo.y) * uy;
  // Al pasar al otro lado del lado fijo, la imagen se da la vuelta (espejo) en ese eje y crece hacia allí
  const dir = Math.abs(punto) < 1 ? signo : Math.sign(punto);
  const n = Math.max(1, Math.abs(punto));
  const [nw, nh] = horizontal ? [n, mantener ? (h * n) / w : h] : [mantener ? (w * n) / h : w, n];
  const nuevo = desdePx(d, r, fijo.x + dir * (n / 2) * ux, fijo.y + dir * (n / 2) * uy, nw, nh, rot);
  return conEspejo(nuevo, d, horizontal && dir !== signo, !horizontal && dir !== signo);
}

/** El decorado girado para que su asa de giro (encima, en el centro de su lado de arriba) apunte a `p`. Con `pasos`, de 15 en 15°. */
export function girarDecorado(d: Decorado, r: RejillaPx, p: { x: number; y: number }, pasos: boolean): Decorado {
  const { cx, cy } = decoradoEnPx(d, r);
  let rot = (Math.atan2(p.y - cy, p.x - cx) * 180) / Math.PI + 90;
  if (pasos) rot = Math.round(rot / 15) * 15;
  return { ...d, rotacion: normalizarGiro(rot) };
}

/** Dónde está el asa de giro del decorado (px del mapa): encima de su lado de arriba, a `separacion` px. */
export function asaDeGiro(d: Decorado, r: RejillaPx, separacion: number): { x: number; y: number } {
  const { cx, cy, h, rot } = decoradoEnPx(d, r);
  const a = (rot * Math.PI) / 180;
  const dist = h / 2 + separacion;
  return { x: cx + dist * Math.sin(a), y: cy - dist * Math.cos(a) };
}

/** Los decorados `ids` desplazados `(dx, dy)` casillas (con decimales), con el centro dentro del mapa. */
export function decoradosMovidos(
  ds: readonly Decorado[],
  ids: ReadonlySet<number>,
  dx: number,
  dy: number,
  r: Pick<RejillaTablero, "columnas" | "filas">
): Decorado[] {
  const elegidos = ds.filter((d) => ids.has(d.id));
  if (!elegidos.length) return [];
  // El desplazamiento se recorta para que ningún centro salga del mapa (así se mueven todos juntos)
  const minX = Math.max(...elegidos.map((d) => -d.x));
  const maxX = Math.min(...elegidos.map((d) => r.columnas - d.x));
  const minY = Math.max(...elegidos.map((d) => -d.y));
  const maxY = Math.min(...elegidos.map((d) => r.filas - d.y));
  const [mx, my] = [Math.min(maxX, Math.max(minX, dx)), Math.min(maxY, Math.max(minY, dy))];
  const redondear = (v: number) => Math.round(v * 1000) / 1000;
  return elegidos.map((d) => ({ ...d, x: redondear(d.x + mx), y: redondear(d.y + my) }));
}

/** La mazmorra con esos decorados sustituidos (por id), para la vista previa. */
export function conDecorados(m: Mazmorra, cambiados: readonly Decorado[]): Mazmorra {
  if (!cambiados.length) return m;
  const por = new Map(cambiados.map((d) => [d.id, d]));
  return { ...m, decorados: ordenDeDibujo((m.decorados ?? []).map((d) => por.get(d.id) ?? d)) };
}

// ---------------------------------------------------------------------------
// Copiar y pegar
// ---------------------------------------------------------------------------

/** Lo copiado con Ctrl+C: los DATOS de lo elegido (no ids), así se puede pegar aunque el mapa cambie y en otro mapa. */
export interface ContenidoCopiado {
  /** Valor = color RGBA empaquetado. */
  suelo: Capa;
  /** Zona inicial (solo de casillas de suelo copiadas). */
  inicial: Capa;
  oscuras: Capa;
  muros: Muro[];
  luces: Luz[];
  decorados: Decorado[];
}

/** ¿No hay nada que pegar? */
export const copiadoVacio = (c: ContenidoCopiado) =>
  !c.suelo.length && !c.oscuras.length && !c.muros.length && !c.luces.length && !c.decorados.length;

/** Lo elegido, con sus datos (colores, estilo de muros, radios…), listo para pegar. */
export function copiarSeleccion(m: Mazmorra | null | undefined, s: SeleccionMazmorra): ContenidoCopiado {
  const suelo = densa(m?.suelo);
  const inicial = densa(m?.inicial);
  const oscuro = densa(m?.oscuro);
  const elegidasSuelo = [...s.casillas].filter((k) => suelo.has(k));
  return {
    suelo: capaDeDensa(new Map(elegidasSuelo.map((k) => [k, suelo.get(k) as number]))),
    inicial: capaDeDensa(new Map(elegidasSuelo.filter((k) => inicial.has(k)).map((k) => [k, 1]))),
    oscuras: capaDeDensa(new Map([...s.oscuras].filter((k) => oscuro.has(k)).map((k) => [k, 1]))),
    muros: (m?.muros ?? []).filter((w) => s.bordes.has(claveBorde(w.borde))).map((w) => ({ ...w, borde: { ...w.borde } })),
    luces: (m?.luces ?? []).filter((l) => s.luces.has(claveCasilla(l.x, l.y))).map((l) => ({ ...l })),
    decorados: (m?.decorados ?? []).filter((d) => s.decorados.has(d.id)).map((d) => ({ ...d }))
  };
}

/** La caja que ocupa lo copiado, en casillas (`x0..x1`, `y0..y1` incluidas; un decorado cuenta por su centro). `null` si no hay nada. */
export function cajaDeCopiado(c: ContenidoCopiado): { x0: number; y0: number; x1: number; y1: number } | null {
  const puntos: [number, number][] = [
    ...casillasDeCapa(c.suelo),
    ...casillasDeCapa(c.oscuras),
    ...c.muros.map((w) => [w.borde.x, w.borde.y] as [number, number]),
    ...c.luces.map((l) => [l.x, l.y] as [number, number]),
    ...c.decorados.map((d) => [Math.floor(d.x), Math.floor(d.y)] as [number, number])
  ];
  if (!puntos.length) return null;
  const xs = puntos.map((p) => p[0]);
  const ys = puntos.map((p) => p[1]);
  return { x0: Math.min(...xs), y0: Math.min(...ys), x1: Math.max(...xs), y1: Math.max(...ys) };
}

/**
 * Cuánto desplazar lo copiado al pegar: su centro cae en la casilla `objetivo` (sin ratón sobre el mapa, una casilla abajo a la derecha
 * del original), recortado para que nada salga del mapa. `null` si no cabe en el mapa.
 */
export function desplazamientoParaPegar(
  c: ContenidoCopiado,
  r: Pick<RejillaTablero, "columnas" | "filas">,
  objetivo: { x: number; y: number } | null
): { dx: number; dy: number } | null {
  const caja = cajaDeCopiado(c);
  if (!caja) return null;
  const rango = { dxMin: -Infinity, dxMax: Infinity, dyMin: -Infinity, dyMax: Infinity };
  const punto = (x: number, y: number, maxX: number, maxY: number) => {
    rango.dxMin = Math.max(rango.dxMin, 0 - x);
    rango.dxMax = Math.min(rango.dxMax, maxX - x);
    rango.dyMin = Math.max(rango.dyMin, 0 - y);
    rango.dyMax = Math.min(rango.dyMax, maxY - y);
  };
  for (const [x, y] of [...casillasDeCapa(c.suelo), ...casillasDeCapa(c.oscuras)]) punto(x, y, r.columnas - 1, r.filas - 1);
  for (const l of c.luces) punto(l.x, l.y, r.columnas - 1, r.filas - 1);
  for (const w of c.muros) punto(w.borde.x, w.borde.y, w.borde.vertical ? r.columnas : r.columnas - 1, w.borde.vertical ? r.filas - 1 : r.filas);
  for (const d of c.decorados) {
    rango.dxMin = Math.max(rango.dxMin, Math.ceil(-d.x));
    rango.dxMax = Math.min(rango.dxMax, Math.floor(r.columnas - d.x));
    rango.dyMin = Math.max(rango.dyMin, Math.ceil(-d.y));
    rango.dyMax = Math.min(rango.dyMax, Math.floor(r.filas - d.y));
  }
  if (rango.dxMin > rango.dxMax || rango.dyMin > rango.dyMax) return null;
  const pedido = objetivo
    ? { dx: objetivo.x - Math.round((caja.x0 + caja.x1) / 2), dy: objetivo.y - Math.round((caja.y0 + caja.y1) / 2) }
    : { dx: 1, dy: 1 };
  return { dx: Math.min(rango.dxMax, Math.max(rango.dxMin, pedido.dx)), dy: Math.min(rango.dyMax, Math.max(rango.dyMin, pedido.dy)) };
}

/** La selección de lo pegado con ese desplazamiento (sin decorados: sus ids los da Rust). */
export function seleccionDePegado(c: ContenidoCopiado, dx: number, dy: number): SeleccionMazmorra {
  const claves = (capa: Capa) => new Set(casillasDeCapa(capa).map(([x, y]) => claveCasilla(x + dx, y + dy)));
  return {
    casillas: claves(c.suelo),
    oscuras: claves(c.oscuras),
    luces: new Set(c.luces.map((l) => claveCasilla(l.x + dx, l.y + dy))),
    bordes: new Set(c.muros.map((w) => claveBorde({ x: w.borde.x + dx, y: w.borde.y + dy, vertical: w.borde.vertical }))),
    decorados: new Set()
  };
}
