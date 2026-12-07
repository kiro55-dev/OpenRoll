// src/lib/texto.ts
// Utilidades de texto comunes.

/** Sin mayúsculas ni acentos y con los espacios de dentro reducidos a uno (para buscar: «Árbol» = «arbol»). */
export function normalizarBusqueda(texto: string): string {
  return texto.normalize("NFD").replace(/[\u0300-\u036f]/g, "").split(/\s+/).filter(Boolean).join(" ").toLowerCase();
}
