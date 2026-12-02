// src/lib/recorteFoto.ts
//
// Encuadre de la miniatura de una ficha. El usuario mueve y acerca la foto en su editor (CajaFoto) y,
// al guardar, el front recorta la foto con ese encuadre y manda a Rust el WebP ya hecho
// (`guardar_miniatura_ficha`), que lo guarda tal cual. Aquí está la cuenta del recorte, compartida por
// lo que se ve en el editor y por la miniatura que se guarda, para que sean lo mismo.

export const ZOOM_MIN = 100;
export const ZOOM_MAX = 400;
/** Lado en px de la miniatura (el doble de lo que se ve en pantalla, para pantallas de alta densidad). */
export const LADO_MINIATURA = 128;

/**
 * zoom: % sobre «cubrir justo la caja» (100-400). x, y: 0-100, qué parte de lo que sobra se ve (50 = centro). `aplastar`: la foto ENTERA se
 * estira al tamaño de la caja (deformada); x, y y zoom se conservan para cuando se desmarque.
 */
export interface Encuadre {
  x: number;
  y: number;
  zoom: number;
  aplastar?: boolean;
}

export const encuadreCentrado = (): Encuadre => ({ x: 50, y: 50, zoom: ZOOM_MIN, aplastar: false });

export interface Tamano {
  ancho: number;
  alto: number;
}

/** La proporción más alargada de la caja (10:1 o 1:10): un cuerpo de 255×1 no la deja inutilizable. */
export const PROPORCION_MAX = 10;
/** Lado largo (px) de la caja de encuadre de la ventana. */
export const LADO_CAJA = 180;

/** La proporción ancho / alto de un cuerpo de `ancho` × `alto` casillas, acotada a 1:10 – 10:1 (50×20 entra: sale 2,5). */
export function proporcionDeCuerpo(ancho: number, alto: number): number {
  const p = ancho > 0 && alto > 0 ? ancho / alto : 1;
  return Math.min(PROPORCION_MAX, Math.max(1 / PROPORCION_MAX, p));
}

/** La caja con esa proporción cuyo lado largo mide `lado` px (la corta, proporcional). */
export function cajaDeProporcion(proporcion: number, lado = LADO_CAJA): Tamano {
  return proporcion >= 1 ? { ancho: lado, alto: lado / proporcion } : { ancho: lado * proporcion, alto: lado };
}

/**
 * Tamaño en px de la foto entera dentro de una caja con ese zoom (100 = cubre justo la caja). `caja`: un número (cuadrada, de ese lado) o su
 * ancho y alto.
 */
export function tamanoEnCaja(natural: Tamano, caja: number | Tamano, zoom: number): Tamano {
  const { ancho, alto } = typeof caja === "number" ? { ancho: caja, alto: caja } : caja;
  const escala = (Math.max(ancho / natural.ancho, alto / natural.alto) * zoom) / 100;
  return { ancho: natural.ancho * escala, alto: natural.alto * escala };
}

/**
 * El rectángulo de la foto original (en sus px) que se ve en una caja de esa `proporcion` con el encuadre. Con zoom 100 se ve el mayor
 * rectángulo con esa proporción que cabe en la foto; con `aplastar`, la foto entera.
 */
export function rectanguloVisible(natural: Tamano, encuadre: Encuadre, proporcion = 1): { sx: number; sy: number; ancho: number; alto: number } {
  if (encuadre.aplastar) return { sx: 0, sy: 0, ancho: natural.ancho, alto: natural.alto };
  const zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, encuadre.zoom));
  const base = Math.min(natural.ancho, natural.alto * proporcion); // ancho del rectángulo con zoom 100
  const ancho = (base * 100) / zoom;
  const alto = ancho / proporcion;
  const pct = (v: number) => Math.min(100, Math.max(0, v)) / 100;
  return { sx: (natural.ancho - ancho) * pct(encuadre.x), sy: (natural.alto - alto) * pct(encuadre.y), ancho, alto };
}

/** El cuadrado de la foto original (en sus px) que se ve con ese encuadre. */
export function cuadradoVisible(natural: Tamano, encuadre: Encuadre): { sx: number; sy: number; lado: number } {
  const zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, encuadre.zoom));
  // Con zoom 100 se ve el lado corto entero; con más zoom, esa parte
  const lado = (Math.min(natural.ancho, natural.alto) * 100) / zoom;
  const pct = (v: number) => Math.min(100, Math.max(0, v)) / 100;
  return {
    sx: (natural.ancho - lado) * pct(encuadre.x),
    sy: (natural.alto - lado) * pct(encuadre.y),
    lado
  };
}

/**
 * Recorta la foto (ya cargada) con el encuadre y devuelve el WebP, listo para mandar a Rust. `proporcion`: la de la caja (la del cuerpo de la
 * ficha); el lado largo de la miniatura mide `lado` px. Con `aplastar`, la foto entera se estira a ese rectángulo.
 */
export async function miniaturaWebp(img: HTMLImageElement, encuadre: Encuadre, proporcion = 1, lado = LADO_MINIATURA): Promise<number[]> {
  const natural = { ancho: img.naturalWidth, alto: img.naturalHeight };
  if (!natural.ancho || !natural.alto) throw new Error("La imagen no tiene tamaño");
  const { sx, sy, ancho, alto } = rectanguloVisible(natural, encuadre, proporcion);
  const destino = cajaDeProporcion(proporcion, lado);

  const lienzo = document.createElement("canvas");
  lienzo.width = Math.max(1, Math.round(destino.ancho));
  lienzo.height = Math.max(1, Math.round(destino.alto));
  const ctx = lienzo.getContext("2d");
  if (!ctx) throw new Error("No se pudo crear el lienzo");
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, sx, sy, ancho, alto, 0, 0, lienzo.width, lienzo.height);

  const blob = await new Promise<Blob | null>((ok) => lienzo.toBlob(ok, "image/webp", 0.9));
  if (!blob) throw new Error("No se pudo codificar la miniatura");
  return Array.from(new Uint8Array(await blob.arrayBuffer()));
}

/** Carga una imagen desde su URL como un <img> que se puede dibujar sin «manchar» el lienzo. */
export async function cargarImagen(url: string): Promise<HTMLImageElement> {
  // `reload`: una copia que dejó un <img> (sin cabeceras CORS) no sirve para este fetch
  const respuesta = await fetch(url, { cache: "reload" });
  if (!respuesta.ok) throw new Error(`No se pudo leer la imagen (${respuesta.status})`);
  const objeto = URL.createObjectURL(await respuesta.blob());
  try {
    const img = new Image();
    img.src = objeto;
    await img.decode();
    return img;
  } finally {
    URL.revokeObjectURL(objeto);
  }
}
