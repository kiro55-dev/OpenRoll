// src/lib/decoraciones.svelte.ts
//
// El BANCO DE DECORACIONES (solo el host): las imágenes que se ponen como decorado en los mapas con la herramienta Decorado del modo
// creador (ver src-tauri/src/tablero_general/decoraciones.rs). Rust convierte cada imagen a WebP EN PARALELO y avisa de cada una en
// cuanto termina (evento `decoracion-importada`): mientras tanto el banco enseña una casilla «Procesando…» por archivo.
import { invoke, listen } from "$lib/backend";
import { esJugador } from "$lib/modo";
import { normalizarBusqueda } from "$lib/texto";

/** Una imagen del banco (espejo de `decoraciones::Decoracion`). */
export interface Decoracion {
  id: number;
  nombre: string;
  ruta: string;
  /** Tamaño en px de la imagen. */
  ancho: number;
  alto: number;
}

/** Lo que Rust dice de cada archivo de una importación (espejo de `ResultadoImportacion`). */
export interface ResultadoImportacion {
  lote: number;
  archivo: string;
  decoracion: Decoracion | null;
  repetida: boolean;
  error: string | null;
}

/** Una imagen que se está convirtiendo (su casilla «Procesando…»). */
export interface Pendiente {
  lote: number;
  archivo: string;
  nombre: string;
}

export const EXTENSIONES_DECORACION = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

/** El nombre de un archivo sin carpeta ni extensión. */
export function nombreDeArchivo(ruta: string): string {
  const base = ruta.split(/[\\/]/).pop() ?? ruta;
  const punto = base.lastIndexOf(".");
  return punto > 0 ? base.slice(0, punto) : base;
}

/** Las decoraciones cuyo nombre contiene lo buscado (sin mayúsculas ni tildes), en orden alfabético. */
export function filtrarDecoraciones(lista: readonly Decoracion[], busqueda: string): Decoracion[] {
  const q = normalizarBusqueda(busqueda);
  return lista
    .filter((d) => !q || normalizarBusqueda(d.nombre).includes(q))
    .sort((a, b) => a.nombre.localeCompare(b.nombre, "es", { sensitivity: "base" }) || a.id - b.id);
}

class Decoraciones {
  lista = $state<Decoracion[]>([]);
  pendientes = $state<Pendiente[]>([]);
  cargada = $state(false);
  /** La decoración «armada»: un clic en el tablero (herramienta Decorado) pone una copia (`null` = ninguna). */
  armada = $state<Decoracion | null>(null);
  #lote = 0;
  #escuchando = false;

  async cargar() {
    if (esJugador) return;
    this.#escuchar();
    try {
      this.lista = await invoke<Decoracion[]>("obtener_decoraciones");
      this.cargada = true;
      if (this.armada && !this.lista.some((d) => d.id === this.armada?.id)) this.armada = null;
    } catch (e) {
      console.error("[decoraciones]", e);
    }
  }

  /** Al cambiar de partida: el banco es de la partida. */
  limpiar() {
    this.lista = [];
    this.pendientes = [];
    this.armada = null;
    this.cargada = false;
  }

  #escuchar() {
    if (this.#escuchando) return;
    this.#escuchando = true;
    listen<ResultadoImportacion>("decoracion-importada", (e) => this.#alLlegar(e.payload)).catch((err) => {
      this.#escuchando = false;
      console.error("[decoraciones]", err);
    });
  }

  /** Una imagen terminada: sale de «Procesando…» y entra en el banco (o se va, si falló). */
  #alLlegar(r: ResultadoImportacion) {
    const i = this.pendientes.findIndex((p) => p.lote === r.lote && p.archivo === r.archivo);
    if (i >= 0) this.pendientes.splice(i, 1);
    const d = r.decoracion;
    if (d && !this.lista.some((x) => x.id === d.id)) this.lista.push(d);
  }

  /**
   * Importa esas imágenes (rutas del disco) de golpe. Cada una aparece en cuanto Rust la termina. Devuelve el resumen: cuántas
   * entraron, cuántas ya estaban y los fallos (`archivo: motivo`).
   */
  async importar(rutas: string[]): Promise<{ anadidas: number; repetidas: number; fallos: string[] }> {
    const validas = rutas.filter((r) => EXTENSIONES_DECORACION.includes((r.split(".").pop() ?? "").toLowerCase()));
    const fallos = rutas.filter((r) => !validas.includes(r)).map((r) => `${nombreDeArchivo(r)}: formato no admitido`);
    if (!validas.length) return { anadidas: 0, repetidas: 0, fallos };
    this.#escuchar();
    const lote = ++this.#lote;
    this.pendientes.push(...validas.map((archivo) => ({ lote, archivo, nombre: nombreDeArchivo(archivo) })));
    try {
      const resultados = await invoke<ResultadoImportacion[]>("importar_decoraciones", { rutas: validas, lote });
      // Por si algún aviso se perdió: lo que diga el resultado final manda
      for (const r of resultados) this.#alLlegar(r);
      return {
        anadidas: resultados.filter((r) => r.decoracion && !r.repetida).length,
        repetidas: resultados.filter((r) => r.repetida).length,
        fallos: [...fallos, ...resultados.filter((r) => r.error).map((r) => `${nombreDeArchivo(r.archivo)}: ${r.error}`)]
      };
    } catch (e) {
      return { anadidas: 0, repetidas: 0, fallos: [...fallos, String(e)] };
    } finally {
      this.pendientes = this.pendientes.filter((p) => p.lote !== lote);
    }
  }

  async renombrar(id: number, nombre: string): Promise<string | null> {
    try {
      const d = await invoke<Decoracion>("renombrar_decoracion", { id, nombre });
      const i = this.lista.findIndex((x) => x.id === id);
      if (i >= 0) this.lista[i] = d;
      if (this.armada?.id === id) this.armada = d;
      return null;
    } catch (e) {
      return String(e);
    }
  }

  async borrar(id: number) {
    await invoke("borrar_decoracion", { id });
    this.lista = this.lista.filter((d) => d.id !== id);
    if (this.armada?.id === id) this.armada = null;
  }

  armar(d: Decoracion | null) {
    this.armada = this.armada?.id === d?.id ? null : d;
  }
}

export const decoraciones = new Decoraciones();
