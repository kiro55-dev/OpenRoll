// src/lib/mapaAbiertoGuardado.ts
//
// El mapa que el host tenía abierto en cada partida, para volver a abrirlo solo al arrancar la aplicación (o al cambiar de partida).
// Es una preferencia de este equipo, como los tamaños de las ventanas: no es parte de la partida (ni pasa por Rust ni es un delta) y vive
// en `localStorage`. Si no se puede leer o escribir, simplemente se abre el primer mapa como siempre.

const CLAVE = "openroll.mapaAbierto";

export interface MapaAbierto {
  zona: number;
  mapa: number;
}

const esId = (v: unknown): v is number => typeof v === "number" && Number.isInteger(v) && v >= 0;

function leerTodo(): Record<string, MapaAbierto> {
  try {
    const bruto = JSON.parse(localStorage.getItem(CLAVE) ?? "null");
    if (!bruto || typeof bruto !== "object") return {};
    const salida: Record<string, MapaAbierto> = {};
    for (const [nombre, v] of Object.entries<any>(bruto)) if (v && esId(v.zona) && esId(v.mapa)) salida[nombre] = { zona: v.zona, mapa: v.mapa };
    return salida;
  } catch {
    return {};
  }
}

/** El mapa guardado de esa partida (`null` si no hay). */
export function mapaAbiertoDe(partida: string): MapaAbierto | null {
  return partida ? (leerTodo()[partida] ?? null) : null;
}

/** Recuerda el mapa abierto de esa partida. */
export function guardarMapaAbierto(partida: string, abierto: MapaAbierto) {
  if (!partida) return;
  try {
    const todo = leerTodo();
    if (todo[partida]?.mapa === abierto.mapa && todo[partida]?.zona === abierto.zona) return;
    todo[partida] = abierto;
    localStorage.setItem(CLAVE, JSON.stringify(todo));
  } catch {
    // sin localStorage: no se recuerda, y ya
  }
}
