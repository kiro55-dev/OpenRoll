// src/lib/tamanosGuardados.ts
//
// Lo que el usuario ha elegido de tamaños y posiciones, solo de este equipo: el tamaño y el sitio de cada ventana flotante, el ancho de las
// barras laterales y el tamaño del texto del chat. No es parte de la partida (ni pasa por Rust ni son deltas): se recuerda en
// `localStorage`, y si no se puede (o está roto) se usan los valores de serie. Vale igual para el host y para un jugador en su navegador.

const CLAVE = "openroll.tamanos";
const MARGEN = 10;

export interface CajaVentana {
  x?: number;
  y?: number;
  ancho?: number;
  alto?: number;
}

export interface TamanosGuardados {
  ventanas: Record<string, CajaVentana>;
  paneles: { izquierdo?: number; derecho?: number };
  chat?: number;
}

export const ESCALA_CHAT_MIN = 0.7;
export const ESCALA_CHAT_MAX = 2.5;

const esNumero = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);

/** Lo guardado, saneado: lo que no es un número (o no cabe en el tipo) se ignora. */
export function leerTamanos(): TamanosGuardados {
  let bruto: any = null;
  try {
    bruto = JSON.parse(localStorage.getItem(CLAVE) ?? "null");
  } catch {
    bruto = null;
  }
  const salida: TamanosGuardados = { ventanas: {}, paneles: {} };
  if (!bruto || typeof bruto !== "object") return salida;
  if (bruto.ventanas && typeof bruto.ventanas === "object") {
    for (const [id, c] of Object.entries<any>(bruto.ventanas)) {
      if (!c || typeof c !== "object") continue;
      const caja: CajaVentana = {};
      for (const k of ["x", "y", "ancho", "alto"] as const) if (esNumero(c[k])) caja[k] = c[k];
      salida.ventanas[id] = caja;
    }
  }
  for (const k of ["izquierdo", "derecho"] as const) if (esNumero(bruto.paneles?.[k])) salida.paneles[k] = bruto.paneles[k];
  if (esNumero(bruto.chat)) salida.chat = limitarEscala(bruto.chat);
  return salida;
}

function escribir(cambiar: (t: TamanosGuardados) => void) {
  try {
    const t = leerTamanos();
    cambiar(t);
    localStorage.setItem(CLAVE, JSON.stringify(t));
  } catch {
    // sin localStorage: no se recuerda, y ya
  }
}

export const guardarVentana = (id: string, caja: CajaVentana) => escribir((t) => void (t.ventanas[id] = { ...t.ventanas[id], ...caja }));
export const guardarPanel = (lado: "izquierdo" | "derecho", ancho: number | null) =>
  escribir((t) => {
    if (ancho === null) delete t.paneles[lado];
    else t.paneles[lado] = ancho;
  });
export const guardarEscalaChat = (escala: number) => escribir((t) => void (t.chat = escala));

/**
 * Una ventana guardada, ajustada a la pantalla de ahora (puede ser menor que aquella en la que se guardó): su tamaño no pasa del de la
 * ventana de la app ni baja del mínimo, y su posición se reencaja para que quede entera a la vista (con el mismo margen que al moverla).
 */
export function limitarVentana(
  caja: CajaVentana,
  pantalla: { ancho: number; alto: number },
  minimo: { ancho: number; alto: number } = { ancho: 220, alto: 120 }
): CajaVentana {
  const salida: CajaVentana = {};
  const maxAncho = Math.max(minimo.ancho, pantalla.ancho - 2 * MARGEN);
  const maxAlto = Math.max(minimo.alto, pantalla.alto - 2 * MARGEN);
  if (esNumero(caja.ancho)) salida.ancho = Math.min(Math.max(caja.ancho, minimo.ancho), maxAncho);
  if (esNumero(caja.alto)) salida.alto = Math.min(Math.max(caja.alto, minimo.alto), maxAlto);
  // Sin tamaño guardado se cuenta con una ventana pequeña para no dejarla pegada al borde de la derecha
  const w = salida.ancho ?? minimo.ancho;
  const h = salida.alto ?? minimo.alto;
  if (esNumero(caja.x)) salida.x = Math.max(MARGEN, Math.min(pantalla.ancho - w - MARGEN, caja.x));
  if (esNumero(caja.y)) salida.y = Math.max(MARGEN, Math.min(pantalla.alto - h - MARGEN, caja.y));
  return salida;
}

/** La caja guardada de una ventana, ya ajustada a la pantalla de ahora (`{}` si no hay nada). */
export function ventanaGuardada(id: string): CajaVentana {
  const caja = leerTamanos().ventanas[id];
  if (!caja || typeof window === "undefined") return {};
  return limitarVentana(caja, { ancho: window.innerWidth, alto: window.innerHeight });
}

/** Un ancho de barra dentro de [min, max] (un máximo menor que el mínimo manda el mínimo). */
export function limitarAncho(v: number, min: number, max: number): number {
  return Math.round(Math.min(Math.max(v, min), Math.max(min, max)));
}

/** La escala del texto del chat, entre `ESCALA_CHAT_MIN` y `ESCALA_CHAT_MAX`, con un decimal. */
export function limitarEscala(v: number): number {
  if (!esNumero(v)) return 1;
  return Math.round(Math.min(ESCALA_CHAT_MAX, Math.max(ESCALA_CHAT_MIN, v)) * 10) / 10;
}
