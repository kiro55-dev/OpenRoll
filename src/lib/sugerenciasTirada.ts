// Autocompletado de la caja de tiradas: dado lo que se escribe y dónde está el cursor, qué parámetros visuales (`@velocidad`) o
// variables (`f`, `acro`) pueden ser. Es lógica pura (la caja solo la pinta y maneja el teclado). Las reglas de qué es cada término son
// las de Rust (`dados::valor_de_parametro`, `variables::parece_variable`): aquí solo se ayuda a escribirlas, Rust sigue validando.
import type { DefinicionParametro, DefinicionVariable } from "$lib/partida.svelte";
import { etiquetaVariable } from "$lib/variables";

/** El término que se está escribiendo: de `inicio` a `fin` del texto (`fin` ≤ cursor: sin los espacios finales). */
export interface TerminoEnCursor {
  inicio: number;
  fin: number;
  /** Lo escrito del nombre (sin la `@`). */
  consulta: string;
  tipo: "parametro" | "variable";
}

export interface Sugerencia {
  etiqueta: string;
  detalle: string;
  /** Lo que se escribe en el comando en lugar del término. */
  insertar: string;
}

export const MAX_SUGERENCIAS = 50;

/** Sin mayúsculas ni acentos y con los espacios de dentro reducidos a uno. */
function normalizar(texto: string): string {
  return texto.normalize("NFD").replace(/[̀-ͯ]/g, "").split(/\s+/).filter(Boolean).join(" ").toLowerCase();
}

/**
 * El término bajo el cursor: lo que hay desde el último operador (`+ - * < > =` o la palabra suelta `vs`) hasta el cursor. Con `@` es un
 * parámetro; solo letras y espacios (al menos una letra) es una variable; un dado, un número o nada: `null` (no hay nada que sugerir).
 */
export function terminoEnCursor(texto: string, cursor: number): TerminoEnCursor | null {
  const hasta = texto.slice(0, Math.max(0, Math.min(cursor, texto.length)));
  let inicio = Math.max(...["+", "-", "*", "<", ">", "="].map((o) => hasta.lastIndexOf(o))) + 1;
  // «vs» suelto (azúcar de `<=`): lo que va después de él
  const base = inicio;
  for (const m of hasta.slice(base).matchAll(/(?:^|\s)vs(?=\s)/gi)) inicio = base + (m.index ?? 0) + m[0].length;
  // La palabra `Batalla` del principio (`Batalla @ve`, `Batalla 1d20 + @ve`) no es parte de ningún término
  const palabra = /^\s*batalla(?=\s)/i.exec(hasta);
  if (palabra && inicio < palabra[0].length) inicio = palabra[0].length;
  while (inicio < hasta.length && /\s/.test(hasta[inicio])) inicio++;
  const crudo = hasta.slice(inicio);
  if (crudo.startsWith("@")) {
    const consulta = crudo.slice(1).trimEnd();
    return { inicio, fin: inicio + 1 + consulta.length, consulta, tipo: "parametro" };
  }
  const consulta = crudo.trimEnd();
  if (/^[\p{L} ]*\p{L}[\p{L} ]*$/u.test(consulta)) return { inicio, fin: inicio + consulta.length, consulta, tipo: "variable" };
  return null;
}

/** Letras, cifras y `_`: lo que puede llevar el nombre de un `@parámetro` o una `.variable` en una macro (lexico.rs, `es_de_nombre`). */
const DE_NOMBRE = /[\p{L}\p{N}_]/u;

/**
 * El término bajo el cursor al escribir una MACRO (un texto de varias líneas, ver docs/macros.md): `@param`, `@param.max` y `.variable`
 * (también `ENTITIES@param` y `ENTITIES.variable`). Los nombres son UNA palabra, sin espacios. Dentro de un comentario (`#`) o de un
 * texto entre comillas no se sugiere nada. `fin` es el cursor.
 */
export function terminoDeMacro(texto: string, cursor: number): TerminoEnCursor | null {
  const hasta = texto.slice(0, Math.max(0, Math.min(cursor, texto.length)));
  const linea = hasta.slice(hasta.lastIndexOf("\n") + 1);
  if (linea.includes("#") || (linea.match(/"/g)?.length ?? 0) % 2 === 1) return null;
  const palabraAntes = (fin: number) => {
    let i = fin;
    while (i > 0 && DE_NOMBRE.test(hasta[i - 1])) i--;
    return i;
  };
  const inicioNombre = palabraAntes(hasta.length);
  const consulta = hasta.slice(inicioNombre);
  const previo = hasta[inicioNombre - 1];
  if (previo === "@") return { inicio: inicioNombre - 1, fin: hasta.length, consulta, tipo: "parametro" };
  if (previo !== ".") return null;
  // `@vida.ma`: el sufijo `.max` de un parámetro
  const inicioParametro = palabraAntes(inicioNombre - 1);
  if (inicioParametro < inicioNombre - 1 && hasta[inicioParametro - 1] === "@") {
    return { inicio: inicioParametro - 1, fin: hasta.length, consulta: `${hasta.slice(inicioParametro, inicioNombre - 1)}.${consulta}`, tipo: "parametro" };
  }
  // `.variable`: tras espacio, operador, `(`, el principio o la palabra ENTITIES (no tras un número ni otra palabra)
  const antes = hasta.slice(0, inicioNombre - 1);
  if (antes === "" || /[\s(+\-*/<>=!,;\[]$/.test(antes) || /(^|[^\p{L}\p{N}_])entities$/iu.test(antes)) {
    return { inicio: inicioNombre, fin: hasta.length, consulta, tipo: "variable" };
  }
  return null;
}

/** 0 = empieza por la consulta, 1 = empieza una palabra, 2 = la contiene, `null` = no coincide. */
function puntuar(candidato: string, consulta: string): number | null {
  const c = normalizar(candidato);
  if (!consulta) return 0;
  if (c.startsWith(consulta)) return 0;
  if (c.includes(" " + consulta) || c.includes("." + consulta)) return 1;
  return c.includes(consulta) ? 2 : null;
}

/** Los parámetros o variables que encajan con lo escrito, los mejores primero. Una lista vacía = no abrir nada. */
export function sugerencias(
  termino: TerminoEnCursor,
  parametros: readonly DefinicionParametro[],
  variables: readonly DefinicionVariable[],
  /** En una macro los nombres son una palabra (sin espacios), valen también los parámetros de texto y `@nombre`/`@tipo`, y `.` abre todas las variables. */
  enMacro = false
): Sugerencia[] {
  const q = enMacro ? termino.consulta.replaceAll(/\s/g, "").toLowerCase() : normalizar(termino.consulta);
  const junto = (t: string) => (enMacro ? t.replaceAll(/\s/g, "") : t);
  const candidatos: { s: Sugerencia; nombres: string[] }[] = [];
  if (termino.tipo === "parametro") {
    for (const p of parametros) {
      const clave = junto(p.clave);
      const numerico = typeof p.valor_por_defecto === "object" && "Numero" in p.valor_por_defecto;
      // Un parámetro de texto no se puede tirar (en una macro sí se compara: `@raza = "elfo"`)
      if (!numerico && !enMacro) continue;
      candidatos.push({ s: { etiqueta: `@${clave}`, detalle: !numerico ? "texto" : p.tiene_maximo ? "valor actual" : "valor", insertar: `@${clave}` }, nombres: [clave] });
      if (numerico && p.tiene_maximo) candidatos.push({ s: { etiqueta: `@${clave}.max`, detalle: "máximo", insertar: `@${clave}.max` }, nombres: [`${clave}.max`] });
    }
    if (enMacro) {
      for (const f of ["nombre", "tipo"]) candidatos.push({ s: { etiqueta: `@${f}`, detalle: "texto de la ficha", insertar: `@${f}` }, nombres: [f] });
    }
  } else {
    if (!q && !enMacro) return [];
    // Una variable se escribe por su abreviatura (o por su nombre si no tiene): solo cuenta lo que EMPIEZA igual que eso
    for (const v of variables) {
      const etiqueta = junto(etiquetaVariable(v));
      candidatos.push({ s: { etiqueta, detalle: v.abreviatura ? v.nombre : "", insertar: etiqueta }, nombres: [etiqueta] });
    }
  }
  const soloPrefijo = termino.tipo === "variable";
  const puntuados = candidatos
    .map((c, orden) => ({ c, orden, punto: Math.min(...c.nombres.map((n) => puntuar(n, q) ?? 9)) }))
    .filter((x) => (soloPrefijo ? x.punto === 0 : x.punto < 9))
    // Primero la que se escribe exactamente igual, luego por coincidencia y por el orden de las definiciones
    .sort((a, b) => Number(normalizar(b.c.s.insertar) === q) - Number(normalizar(a.c.s.insertar) === q) || a.punto - b.punto || a.orden - b.orden)
    .slice(0, MAX_SUGERENCIAS)
    .map((x) => x.c.s);
  // Ya está escrito entero y no hay más que elegir: nada que ofrecer
  const escrito = termino.tipo === "parametro" ? `@${termino.consulta}` : termino.consulta;
  if (puntuados.length === 1 && normalizar(puntuados[0].insertar) === normalizar(junto(escrito))) return [];
  return puntuados;
}

/** Escribe `insertar` en lugar del término, conservando lo que hay antes y después. Devuelve el texto nuevo y dónde queda el cursor. */
export function aplicarSugerencia(texto: string, termino: TerminoEnCursor, insertar: string): { texto: string; cursor: number } {
  const nuevo = texto.slice(0, termino.inicio) + insertar + texto.slice(termino.fin);
  return { texto: nuevo, cursor: termino.inicio + insertar.length };
}
