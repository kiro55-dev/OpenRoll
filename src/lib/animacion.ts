// src/lib/animacion.ts
//
// ¿Una imagen está animada? Un GIF siempre lo está (Rust pasa los GIF animados a WebP animado al importarlos, pero uno que no se
// pudo convertir se queda como GIF). Un WebP lo está si su cabecera lo dice (chunk VP8X, bit de animación): se lee solo el principio
// del archivo, una vez por imagen. El tablero repinta cada fotograma solo las imágenes animadas.
import { urlDeImagen } from "$lib/imagenes";

/** ¿Dice la cabecera de este WebP que está animado? (RIFF····WEBP, chunk «VP8X» con el bit de animación, 0x02, en sus flags). */
export function webpAnimadoEnBytes(b: Uint8Array): boolean {
  const texto = (desde: number, t: string) => t.split("").every((c, i) => b[desde + i] === c.charCodeAt(0));
  return b.length >= 21 && texto(0, "RIFF") && texto(8, "WEBP") && texto(12, "VP8X") && (b[20] & 0x02) !== 0;
}

/** Las imágenes que el tablero dibuja con su archivo original (animado) en vez de con su miniatura. */
export const originalesAnimados = new WeakSet<HTMLImageElement>();

const esGif = (ruta: string) => /\.gif$/i.test(ruta.trim());
const esWebp = (ruta: string) => /\.webp$/i.test(ruta.trim());

const webps = new Map<string, boolean>();
const esperando = new Map<string, Set<() => void>>();

/** Los primeros bytes de la imagen (lo que hace falta para su cabecera), sin bajarla entera. */
async function cabecera(url: string): Promise<Uint8Array> {
  const respuesta = await fetch(url);
  const lector = respuesta.body?.getReader();
  if (!lector) return new Uint8Array(await respuesta.arrayBuffer()).slice(0, 32);
  let junto = new Uint8Array(0);
  try {
    while (junto.length < 32) {
      const { value, done } = await lector.read();
      if (done) break;
      const nuevo = new Uint8Array(junto.length + value.length);
      nuevo.set(junto);
      nuevo.set(value, junto.length);
      junto = nuevo;
    }
  } finally {
    void lector.cancel().catch(() => {});
  }
  return junto;
}

/**
 * ¿Está animada la imagen de esta ruta relativa? Un GIF, enseguida; un WebP, lo que diga su cabecera: mientras se lee dice `false` y
 * al saberse llama a `alCambiar` (si resulta animado, para empezar a repintar).
 */
export function esAnimada(ruta: string | null | undefined, alCambiar: () => void): boolean {
  if (!ruta) return false;
  if (esGif(ruta)) return true;
  if (!esWebp(ruta)) return false;
  const sabido = webps.get(ruta);
  if (sabido !== undefined) return sabido;
  let lista = esperando.get(ruta);
  if (lista) {
    lista.add(alCambiar);
    return false;
  }
  lista = new Set([alCambiar]);
  esperando.set(ruta, lista);
  void cabecera(urlDeImagen(ruta))
    .then((b) => webpAnimadoEnBytes(b))
    .catch(() => false)
    .then((animado) => {
      webps.set(ruta, animado);
      esperando.delete(ruta);
      if (animado) for (const f of lista) f();
    });
  return false;
}
