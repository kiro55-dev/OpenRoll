// src/lib/imagenes.ts
//
// En la partida, la imagen de fondo de un mapa se guarda como RUTA RELATIVA al directorio de
// datos de la app (p. ej. "imagenes/ab12...f3.png"), que es lo que devuelve el comando
// `importar_imagen`. Para mostrarla hay que convertirla en una URL que entienda el webview:
// eso es lo único que hace este módulo.
import { invoke, convertFileSrc } from "$lib/backend";
import { esJugador } from "$lib/modo";
import { conexion } from "$lib/red/conexion.svelte";

/** Para qué se importa una imagen: decide qué formatos valen (igual que `imagenes::Uso` en Rust). */
export type UsoImagen = "mapa" | "ficha" | "adjunto";

/**
 * Formatos por uso.
 *  - mapa: el tablero se divide en casillas según el tamaño en píxeles de la imagen, así que solo
 *    valen los que se pueden medir (sin SVG ni AVIF).
 *  - ficha: la foto va en un contenedor que ya fija el tamaño, así que valen todos.
 *  - adjunto: una imagen que se adjunta a una ficha para verla en su visor. Lo que SUBE un jugador son las rasterizadas de siempre (nada
 *    de SVG); el host, que suelta rutas, puede adjuntar también SVG y AVIF (se copian tal cual y se ven igual).
 */
export const EXTENSIONES_IMAGEN: Record<UsoImagen, string[]> = {
  mapa: ["png", "jpg", "jpeg", "webp", "gif", "bmp"],
  ficha: ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "svg"],
  adjunto: ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "svg"]
};

/** Lo que sube un jugador como imagen adjunta (rasterizadas: lo comprueba Rust por el contenido). */
const EXTENSIONES_SUBIDA = EXTENSIONES_IMAGEN.mapa;
const PARA = { mapa: "un mapa", ficha: "una ficha", adjunto: "un adjunto" } as const;

const extension = (ruta: string) => /\.([^./\\]+)$/.exec(ruta.trim())?.[1].toLowerCase() ?? "";

/** ¿Es un formato admitido para ese uso? */
export function esImagen(ruta: string, uso: UsoImagen): boolean {
  return EXTENSIONES_IMAGEN[uso].includes(extension(ruta));
}

let dirDatos = "";
/** La carpeta de datos de la partida abierta (vacía en un jugador): sirve para distinguir una partida de otra en lo que se guarda en este equipo. */
export const carpetaDePartida = () => dirDatos;

/** Llamar UNA vez al arrancar, antes de pintar ningún mapa. */
export async function iniciarImagenes(): Promise<void> {
  if (esJugador) return; // las imágenes del jugador las sirve el host (ver `urlDeImagen`)
  dirDatos = await invoke<string>("obtener_dir_datos");
}

// Valores que ya son una URL completa (mapas creados con versiones anteriores de la app).
const YA_ES_URL = /^(https?:|data:|blob:|asset:)/i;

/**
 * Copia una imagen del sistema a la carpeta de datos de la app. Devuelve la ruta relativa a guardar. Un jugador
 * (que no tiene rutas del disco del host) pasa el archivo que eligió en su navegador y se SUBE al host, que
 * comprueba que es una imagen de verdad (solo formatos rasterizados: nada de SVG).
 */
export async function importarImagen(origen: string | File, uso: UsoImagen): Promise<string> {
  if (typeof origen !== "string") {
    if (!esJugador || !conexion) throw "Solo un jugador sube archivos desde el navegador";
    if (!EXTENSIONES_SUBIDA.includes(extension(origen.name))) throw `Formato de imagen no admitido: ${origen.name}`;
    const subida = await conexion.subirImagen(origen);
    for (const cb of alImportar) cb(subida);
    return subida;
  }
  // Se rechaza aquí, antes de copiar nada: Rust lo vuelve a comprobar
  if (!esImagen(origen, uso)) {
    throw `Formato de imagen no admitido para ${PARA[uso]}: ${origen}`;
  }
  // Un adjunto del host no pasa por `imagenes/`: se copia a la carpeta de la ficha con `importar_archivo` (ver `EditorFicha.importarArchivos`)
  if (uso === "adjunto") throw "Una imagen adjunta se importa con la ficha, no con importar_imagen";
  const ruta = await invoke<string>("importar_imagen", { origen, uso });
  // Si esta imagen se borró antes y vuelve a importarse, su miniatura se borró con ella:
  // quien tenga cacheada su miniatura debe olvidarla para pedirla de nuevo.
  for (const cb of alImportar) cb(ruta);
  return ruta;
}

const alImportar: Array<(ruta: string) => void> = [];
/** Registra un aviso que se ejecuta cada vez que se importa una imagen. */
export function alImportarImagen(cb: (ruta: string) => void) {
  alImportar.push(cb);
}

/**
 * Ruta guardada en el mapa -> URL que el <img>/canvas puede cargar. "" si no hay imagen.
 * En el host es el archivo de su disco; en el jugador, la misma ruta pedida al host por el túnel
 * (`/imagen`, que solo la da si ese jugador la ve).
 */
export function urlDeImagen(ref: string | null | undefined): string {
  if (!ref) return "";
  if (esJugador) return conexion?.urlImagen(ref) ?? "";
  if (YA_ES_URL.test(ref)) return ref;

  // Usamos el mismo separador que el sistema para que la ruta sea coherente (C:\...\imagenes\x.png).
  const sep = dirDatos.includes("\\") ? "\\" : "/";
  return convertFileSrc(`${dirDatos}${sep}${ref.split("/").join(sep)}`);
}
