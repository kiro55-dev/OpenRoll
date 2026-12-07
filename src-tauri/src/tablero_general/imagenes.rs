// src-tauri/src/tablero_general/imagenes.rs
//
// Importa imágenes de mapa al directorio de datos de la app.
//  * Se copian a `<datos>/imagenes/<hash>.<ext>`: el nombre sale del CONTENIDO, así la misma
//    imagen importada dos veces se guarda una sola vez (y dos jugadores tendrán el mismo
//    nombre para la misma imagen cuando haya red).
//  * En la partida solo se guarda la ruta RELATIVA ("imagenes/<hash>.<ext>"): la partida no
//    depende de dónde estuviera el archivo original ni de qué sistema operativo se use.
use crate::tablero_general::archivos;
use image::ImageReader;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

/// Para qué se importa la imagen, que decide qué formatos vale.
///  * `Mapa`: el tablero se dimensiona y se divide en casillas con el tamaño en píxeles de la
///    imagen, así que solo sirven los formatos cuyo tamaño se puede leer (sin SVG ni AVIF).
///  * `Ficha`: la foto va dentro de un contenedor que ya fija el tamaño (la casilla), así que
///    también valen SVG y AVIF.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Uso {
    Mapa,
    Ficha,
}

const EXTENSIONES_MAPA: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const EXTENSIONES_FICHA: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "svg"];
pub(crate) const MAX_BYTES: u64 = 100 * 1024 * 1024; // 100 MB

impl Uso {
    fn extensiones(self) -> &'static [&'static str] {
        match self {
            Uso::Mapa => &EXTENSIONES_MAPA,
            Uso::Ficha => &EXTENSIONES_FICHA,
        }
    }

    fn nombre(self) -> &'static str {
        match self {
            Uso::Mapa => "un mapa",
            Uso::Ficha => "una ficha",
        }
    }
}

/// Calidad (0-100) con la que se guarda el fondo de un mapa: pasa a WebP con pérdida (~10 %), que pesa mucho menos que el
/// PNG/JPG original y se decodifica más rápido en el webview. PRUEBA: para volver a guardar el original tal cual, quitar la llamada.
const CALIDAD_WEBP_MAPA: f32 = 90.0;
/// El formato WebP no admite más de 16383 px por lado.
const MAX_LADO_WEBP: u32 = 16383;

/// ¿Es un WebP SIN pérdidas (chunk `VP8L`) y no animado? Solo mira las cabeceras de los chunks, no decodifica.
fn webp_sin_perdidas(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let mut pos = 12;
    let mut sin_perdidas = false;
    while pos + 8 <= bytes.len() {
        let tam = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        match &bytes[pos..pos + 4] {
            b"ANIM" | b"ANMF" => return false, // animado: solo se decodificaría el primer fotograma
            b"VP8L" => sin_perdidas = true,
            _ => {}
        }
        pos = pos.saturating_add(8 + tam + (tam & 1));
    }
    sin_perdidas
}

/// ¿Es un WebP ANIMADO (chunk `ANIM`/`ANMF`)? Solo mira las cabeceras de los chunks.
fn webp_animado(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let tam = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        if matches!(&bytes[pos..pos + 4], b"ANIM" | b"ANMF") {
            return true;
        }
        pos = pos.saturating_add(8 + tam + (tam & 1));
    }
    false
}

/// Extensión con la que se guarda un WebP animado: `imagenes/<hash>.anim.webp`. Es la marca con la que el front sabe, sin mirar el
/// contenido, que esa foto se mueve y que en el tablero hay que enseñar ella y no su miniatura (que es un solo fotograma): espejo de
/// `fotoAnimada` en `src/lib/fichasTablero.ts`. Para un jugador funciona igual, porque la ruta viaja con la ficha.
pub const EXTENSION_ANIMADA: &str = "anim.webp";

/// ¿Esta ruta de imagen es una animación guardada por `guardar_imagen`?
pub fn es_animada(ruta: &str) -> bool {
    ruta.to_ascii_lowercase().ends_with(".anim.webp")
}

// ---------------------------------------------------------------------------
// GIF animado → WebP animado
// ---------------------------------------------------------------------------

/// Resolución máxima de una animación al pasarla de GIF a WebP animado: el lado MENOR en px, como en «480p» / «1440p» (si la
/// animación es más grande se reduce, conservando la proporción; nunca se agranda). PARA EXPERIMENTAR: cambia el valor y recompila.
/// De una ficha (foto de una ficha, que se ve pequeña en el tablero):
pub const RESOLUCION_MAX_ANIMACION_FICHA: u32 = 480;
/// Del fondo de un mapa:
pub const RESOLUCION_MAX_ANIMACION_MAPA: u32 = 1440;
/// Resolución máxima (lado MENOR, px) del fondo de un mapa que no es una animación: al importarlo se reduce a esto (conservando la
/// proporción, sin agrandar) y el tablero usa siempre esa imagen ya reducida. PARA EXPERIMENTAR: cambia el valor y recompila.
pub const RESOLUCION_MAX_MAPA: u32 = 1440;
/// Calidad (0-100) del WebP animado (con pérdida).
pub const CALIDAD_WEBP_ANIMADO: f32 = 80.0;
/// Topes para que un GIF enorme no cuelgue ni gaste toda la memoria: más fotogramas, o más píxeles en total (los de entrada o los de
/// salida), y el GIF se guarda tal cual.
const MAX_FOTOGRAMAS_ANIMACION: usize = 600;
const MAX_PIXELES_ANIMACION: u64 = 600_000_000;

/// Un GIF con varios fotogramas como WebP animado, con el lado menor de la imagen a lo sumo `resolucion_max` px.
/// `Ok(None)`: el GIF no está animado (un solo fotograma). `Err`: no se puede convertir (dañado, demasiado grande…): se guarda tal cual.
/// Los fotogramas se leen, reducen y codifican de uno en uno: nunca están todos en memoria.
pub fn gif_a_webp_animado(bytes: &[u8], resolucion_max: u32) -> Result<Option<Vec<u8>>, String> {
    use image::codecs::gif::GifDecoder;
    use image::AnimationDecoder;
    let decodificador = GifDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| format!("GIF ilegible: {e}"))?;
    let mut frames = decodificador.into_frames();
    let primero = match frames.next() {
        Some(f) => f.map_err(|e| format!("GIF ilegible: {e}"))?,
        None => return Ok(None),
    };
    let Some(segundo) = frames.next() else { return Ok(None) };
    let segundo = segundo.map_err(|e| format!("GIF ilegible: {e}"))?;

    let (ancho, alto) = primero.buffer().dimensions();
    let menor = ancho.min(alto).max(1);
    let (nuevo_ancho, nuevo_alto) = if menor > resolucion_max {
        let escala = f64::from(resolucion_max) / f64::from(menor);
        (((f64::from(ancho) * escala).round() as u32).max(1), ((f64::from(alto) * escala).round() as u32).max(1))
    } else {
        (ancho, alto)
    };
    if nuevo_ancho > MAX_LADO_WEBP || nuevo_alto > MAX_LADO_WEBP {
        return Err("La animación es demasiado grande para WebP".into());
    }
    let opciones = webp_animation::EncoderOptions {
        encoding_config: Some(webp_animation::EncodingConfig::new_lossy(CALIDAD_WEBP_ANIMADO)),
        allow_mixed: true,
        ..Default::default()
    };
    let mut codificador =
        webp_animation::Encoder::new_with_options((nuevo_ancho, nuevo_alto), opciones).map_err(|e| format!("WebP animado: {e}"))?;

    let mut marca: i32 = 0;
    let mut pixeles: u64 = 0;
    let mut n = 0usize;
    for frame in [Ok(primero), Ok(segundo)].into_iter().chain(frames) {
        let frame = frame.map_err(|e| format!("GIF ilegible: {e}"))?;
        n += 1;
        pixeles = pixeles.saturating_add(u64::from(ancho) * u64::from(alto));
        if n > MAX_FOTOGRAMAS_ANIMACION || pixeles > MAX_PIXELES_ANIMACION {
            return Err("La animación tiene demasiados fotogramas o es demasiado grande".into());
        }
        // Duración: los GIF con 0 o 10 ms se ven a 100 ms en los navegadores
        let (num, den) = frame.delay().numer_denom_ms();
        let ms = (u64::from(num) / u64::from(den.max(1))) as i32;
        let duracion = if ms <= 10 { 100 } else { ms };
        let imagen = frame.into_buffer();
        let imagen = if (nuevo_ancho, nuevo_alto) != imagen.dimensions() {
            image::imageops::resize(&imagen, nuevo_ancho, nuevo_alto, image::imageops::FilterType::Triangle)
        } else {
            imagen
        };
        codificador.add_frame(imagen.as_raw(), marca).map_err(|e| format!("WebP animado: {e}"))?;
        marca = marca.saturating_add(duracion);
    }
    let datos = codificador.finalize(marca).map_err(|e| format!("WebP animado: {e}"))?;
    Ok(Some(datos.to_vec()))
}

/// El fondo de un mapa convertido a WebP (respetando la orientación EXIF y la transparencia). `None` si no se puede
/// (no decodifica, demasiado grande para WebP...): entonces se guarda el original.
fn mapa_a_webp(origen: &Path) -> Option<(Vec<u8>, image::DynamicImage)> {
    let imagen = reducir_a(crate::tablero_general::miniaturas::decodificar(origen)?, RESOLUCION_MAX_MAPA);
    let webp = imagen_a_webp(&imagen)?;
    Some((webp, imagen))
}

/// La imagen con su lado MENOR a lo sumo `maximo` px (conservando la proporción; nunca se agranda).
fn reducir_a(imagen: image::DynamicImage, maximo: u32) -> image::DynamicImage {
    use image::GenericImageView;
    let (ancho, alto) = imagen.dimensions();
    let menor = ancho.min(alto);
    if menor <= maximo || menor == 0 {
        return imagen;
    }
    let escala = f64::from(maximo) / f64::from(menor);
    let nuevo_ancho = ((f64::from(ancho) * escala).round() as u32).max(1);
    let nuevo_alto = ((f64::from(alto) * escala).round() as u32).max(1);
    imagen.resize_exact(nuevo_ancho, nuevo_alto, image::imageops::FilterType::Lanczos3)
}

/// Una imagen ya decodificada, codificada como WebP con pérdida a `CALIDAD_WEBP_MAPA`. `None` si no cabe en WebP.
pub(crate) fn imagen_a_webp(imagen: &image::DynamicImage) -> Option<Vec<u8>> {
    let rgba = imagen.to_rgba8();
    let (ancho, alto) = rgba.dimensions();
    if ancho == 0 || alto == 0 || ancho > MAX_LADO_WEBP || alto > MAX_LADO_WEBP {
        return None;
    }
    Some(webp::Encoder::from_rgba(rgba.as_raw(), ancho, alto).encode(CALIDAD_WEBP_MAPA).to_vec())
}

/// ¿Una imagen adjunta de esta extensión se convierte a WebP? (Los GIF no, para no perder la animación; SVG y AVIF tampoco:
/// no se pueden decodificar aquí.)
pub fn es_convertible_a_adjunto(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp")
}

/// Para el adjunto de una ficha: la imagen (con la extensión `ext`) como WebP q90. `None` si debe guardarse tal cual: formato que no se
/// convierte, un WebP que ya es con pérdidas (recomprimirlo perdería calidad dos veces) o una imagen que no se puede convertir.
pub fn adjunto_a_webp(bytes: &[u8], ext: &str) -> Option<Vec<u8>> {
    if !es_convertible_a_adjunto(ext) || (ext.eq_ignore_ascii_case("webp") && !webp_sin_perdidas(bytes)) {
        return None;
    }
    imagen_a_webp(&crate::tablero_general::miniaturas::decodificar_bytes(bytes)?)
}

/// Copia `origen` a `<dir_datos>/imagenes/` y devuelve la ruta relativa para guardar en el mapa.
/// Bloqueante (lee y escribe el archivo entero): llamarlo desde un hilo aparte.
pub fn importar(dir_datos: &Path, origen: &Path, uso: Uso) -> Result<String, String> {
    let ext = origen
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| uso.extensiones().contains(&e.as_str()))
        .ok_or_else(|| format!("Formato de imagen no admitido para {}: {}", uso.nombre(), origen.display()))?;

    let meta = fs::metadata(origen).map_err(|e| format!("No se puede leer la imagen: {e}"))?;
    if !meta.is_file() {
        return Err("La ruta no es un archivo".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "La imagen pesa {} MB; el máximo es {} MB",
            meta.len() / (1024 * 1024),
            MAX_BYTES / (1024 * 1024)
        ));
    }

    // Un GIF animado pasa a WebP animado, reducido a la resolución máxima de su uso (mapa o ficha); si no está animado se trata
    // como cualquier imagen, y si no se puede convertir se guarda tal cual
    if ext == "gif" {
        let bytes = fs::read(origen).map_err(|e| format!("No se puede leer la imagen: {e}"))?;
        let maximo = if uso == Uso::Mapa { RESOLUCION_MAX_ANIMACION_MAPA } else { RESOLUCION_MAX_ANIMACION_FICHA };
        match gif_a_webp_animado(&bytes, maximo) {
            Ok(Some(webp)) => {
                let ruta = guardar_imagen(dir_datos, &webp, "webp")?;
                if uso == Uso::Mapa {
                    // La miniatura del mapa es su primer fotograma
                    use crate::tablero_general::miniaturas::{decodificar, guardar_desde_imagen, ruta_miniatura, Tipo};
                    if let (Some(rel), Some(primero)) = (ruta_miniatura(&ruta, Tipo::Mapa).filter(|r| !dir_datos.join(r).is_file()), decodificar(origen)) {
                        if let Err(e) = guardar_desde_imagen(dir_datos, &rel, Tipo::Mapa, &primero) {
                            eprintln!("[imagenes] miniatura del mapa: {e}");
                        }
                    }
                }
                return Ok(ruta);
            }
            Ok(None) => {}
            Err(e) => {
                eprintln!("[imagenes] el GIF no se convierte a WebP animado ({e}): se guarda tal cual");
                return guardar_imagen(dir_datos, &bytes, "gif");
            }
        }
    }

    // El fondo de un mapa se guarda como WebP con pérdida. Un WebP que ya es con pérdida se deja como está (recomprimirlo
    // perdería calidad dos veces); uno sin pérdidas sí se comprime.
    // (si es más grande que `RESOLUCION_MAX_MAPA`, se reduce igual: se vuelve a comprimir una vez)
    let ya_comprimido = ext == "webp"
        && fs::read(origen).is_ok_and(|b| {
            let cabe = dimensiones_de_bytes(&b).is_some_and(|(w, h)| w.min(h) <= RESOLUCION_MAX_MAPA);
            webp_animado(&b) || (!webp_sin_perdidas(&b) && cabe)
        });
    if uso == Uso::Mapa && !ya_comprimido {
        if let Some((webp, imagen)) = mapa_a_webp(origen) {
            let ruta = guardar_imagen(dir_datos, &webp, "webp")?;
            // La miniatura sale de la imagen que ya está en memoria: cuando el mapa cambie de fondo, ya existe
            use crate::tablero_general::miniaturas::{guardar_desde_imagen, ruta_miniatura, Tipo};
            if let Some(rel) = ruta_miniatura(&ruta, Tipo::Mapa).filter(|r| !dir_datos.join(r).is_file()) {
                if let Err(e) = guardar_desde_imagen(dir_datos, &rel, Tipo::Mapa, &imagen) {
                    eprintln!("[imagenes] miniatura del mapa: {e}");
                }
            }
            return Ok(ruta);
        }
        eprintln!("[imagenes] no se pudo convertir a WebP {}: se guarda tal cual", origen.display());
    }

    let bytes = fs::read(origen).map_err(|e| format!("No se puede leer la imagen: {e}"))?;
    // Un WebP que se guarda tal cual pierde su bloque XMP: un mapa exportado lo lleva con TODA la mazmorra, y el fondo guardado viaja
    // entero a los jugadores (ver `mapa_exportado.rs`; el mapa se lee del archivo de origen, no de este)
    let bytes = if ext == "webp" { crate::tablero_general::mapa_exportado::quitar_xmp(&bytes) } else { bytes };
    guardar_imagen(dir_datos, &bytes, &ext)
}

/// Resolución máxima (lado MENOR, px) de una DECORACIÓN (imagen libre del modo creador) estática y animada. PARA EXPERIMENTAR.
pub const RESOLUCION_MAX_DECORADO: u32 = 1024;
pub const RESOLUCION_MAX_ANIMACION_DECORADO: u32 = 480;

/// Una imagen del banco de decoraciones ya guardada: su ruta y su tamaño en px.
#[derive(Debug, Clone, PartialEq)]
pub struct ImagenDecorado {
    pub ruta: String,
    pub ancho: u32,
    pub alto: u32,
}

/// Importa una imagen del disco para el banco de decoraciones (ver `decorado_desde_bytes`). Bloqueante.
pub fn importar_decorado(dir_datos: &Path, origen: &Path) -> Result<ImagenDecorado, String> {
    let ext = origen
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| EXTENSIONES_MAPA.contains(&e.as_str()))
        .ok_or("Formato de imagen no admitido (png, jpg, webp, gif o bmp)")?;
    let meta = fs::metadata(origen).map_err(|e| format!("No se puede leer la imagen: {e}"))?;
    if !meta.is_file() {
        return Err("La ruta no es un archivo".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("La imagen pesa {} MB; el máximo es {} MB", meta.len() / (1024 * 1024), MAX_BYTES / (1024 * 1024)));
    }
    let bytes = fs::read(origen).map_err(|e| format!("No se puede leer la imagen: {e}"))?;
    decorado_desde_bytes(dir_datos, &bytes, &ext)
}

/// Guarda una imagen de decoración como WebP: un GIF animado pasa a WebP animado (lado menor ≤ `RESOLUCION_MAX_ANIMACION_DECORADO`);
/// un WebP animado, o uno con pérdida que ya cabe, se guarda tal cual (sin XMP); lo demás se decodifica, se reduce a
/// `RESOLUCION_MAX_DECORADO` y se codifica como WebP con pérdida (con transparencia). Un GIF animado que no se puede convertir se
/// guarda como GIF (el navegador lo anima igual).
pub fn decorado_desde_bytes(dir_datos: &Path, bytes: &[u8], ext: &str) -> Result<ImagenDecorado, String> {
    let ext = ext.to_ascii_lowercase();
    let guardar = |datos: &[u8], ext: &str| -> Result<ImagenDecorado, String> {
        let (ancho, alto) = dimensiones_de_bytes(datos).ok_or("La imagen está dañada")?;
        Ok(ImagenDecorado { ruta: guardar_imagen(dir_datos, datos, ext)?, ancho, alto })
    };
    if ext == "gif" {
        match gif_a_webp_animado(bytes, RESOLUCION_MAX_ANIMACION_DECORADO) {
            Ok(Some(webp)) => return guardar(&webp, "webp"),
            Ok(None) => {}
            Err(e) => {
                eprintln!("[imagenes] el GIF no se convierte a WebP animado ({e}): se guarda tal cual");
                return guardar(bytes, "gif");
            }
        }
    }
    if ext == "webp" {
        let cabe = dimensiones_de_bytes(bytes).is_some_and(|(w, h)| w.min(h) <= RESOLUCION_MAX_DECORADO);
        if webp_animado(bytes) || (!webp_sin_perdidas(bytes) && cabe) {
            return guardar(&crate::tablero_general::mapa_exportado::quitar_xmp(bytes), "webp");
        }
    }
    let imagen = crate::tablero_general::miniaturas::decodificar_bytes(bytes).ok_or("No se puede leer la imagen")?;
    let webp = imagen_a_webp(&reducir_a(imagen, RESOLUCION_MAX_DECORADO)).ok_or("La imagen es demasiado grande para WebP")?;
    guardar(&webp, "webp")
}

/// Una imagen de decoración que llega DE FUERA (la de un mapa exportado): entrada NO fiable. Se comprueba como una subida
/// (`validar_bytes`: tipo real, peso y medidas) y se guarda con `decorado_desde_bytes`.
pub fn importar_decorado_bytes(dir_datos: &Path, bytes: &[u8]) -> Result<ImagenDecorado, String> {
    let formato = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok().and_then(|r| r.format()).ok_or("El archivo no es una imagen")?;
    let ext = match formato {
        image::ImageFormat::Png => "png",
        image::ImageFormat::Jpeg => "jpg",
        image::ImageFormat::WebP => "webp",
        image::ImageFormat::Gif => "gif",
        image::ImageFormat::Bmp => "bmp",
        _ => return Err("Formato de imagen no admitido".into()),
    };
    let ext = validar_bytes(bytes, ext)?;
    decorado_desde_bytes(dir_datos, bytes, &ext)
}

/// Escribe la imagen en `<dir_datos>/imagenes/<hash>.<ext>` (si no estaba ya) y devuelve su ruta relativa.
fn guardar_imagen(dir_datos: &Path, bytes: &[u8], ext: &str) -> Result<String, String> {
    // Un WebP animado lleva su marca en el nombre (ver `EXTENSION_ANIMADA`)
    let ext = if ext == "webp" && webp_animado(bytes) { EXTENSION_ANIMADA } else { ext };
    let hash = format!("{:x}", Sha256::digest(bytes));
    let nombre = format!("{}.{}", &hash[..32], ext);

    let carpeta = dir_datos.join("imagenes");
    fs::create_dir_all(&carpeta).map_err(|e| format!("No se puede crear la carpeta de imágenes: {e}"))?;

    let destino = carpeta.join(&nombre);
    if !destino.exists() {
        // Temporal + rename: nunca queda una imagen a medias con el nombre definitivo. El temporal es único: varios hilos pueden
        // guardar la misma imagen a la vez (importación de decoraciones en paralelo)
        static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = carpeta.join(format!("{nombre}.{}-{n}.tmp", std::process::id()));
        fs::write(&tmp, bytes).map_err(|e| format!("No se pudo copiar la imagen: {e}"))?;
        if let Err(e) = fs::rename(&tmp, &destino) {
            let _ = fs::remove_file(&tmp);
            // Otro hilo la acaba de guardar (mismo contenido): vale
            if !destino.is_file() {
                return Err(format!("No se pudo copiar la imagen: {e}"));
            }
        }
    }

    Ok(format!("imagenes/{nombre}"))
}

/// Tamaño máximo de una foto que sube un jugador.
pub const MAX_BYTES_SUBIDA: usize = 8 * 1024 * 1024;
/// Medidas máximas de una foto subida: pocos MB comprimidos pueden ser una imagen gigantesca («bomba») que cuelga a
/// quien la abra (el host al hacer la miniatura o al verla entera, y los navegadores de los demás).
pub const MAX_LADO_SUBIDA: u32 = 8192;
pub const MAX_PIXELES_SUBIDA: u64 = 40_000_000;

/// Medidas que dice la cabecera de una imagen en memoria (sin decodificarla).
pub fn dimensiones_de_bytes(bytes: &[u8]) -> Option<(u32, u32)> {
    ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
}

/// La foto de una ficha que SUBE un jugador desde su navegador (no hay ruta del disco del host). Solo imágenes
/// rasterizadas (nada de SVG, que puede llevar scripts) y cuyo contenido sea de verdad una imagen de ese tipo.
pub fn importar_bytes(dir_datos: &Path, bytes: &[u8], extension: &str) -> Result<String, String> {
    let ext = validar_bytes(bytes, extension)?;
    // Un GIF animado (foto de una ficha) se guarda como WebP animado reducido, igual que uno que elige el host
    if ext == "gif" {
        match gif_a_webp_animado(bytes, RESOLUCION_MAX_ANIMACION_FICHA) {
            Ok(Some(webp)) => return guardar_imagen(dir_datos, &webp, "webp"),
            Ok(None) => {}
            Err(e) => eprintln!("[imagenes] el GIF no se convierte a WebP animado ({e}): se guarda tal cual"),
        }
    }
    guardar_imagen(dir_datos, bytes, &ext)
}

/// Comprueba una imagen que llega en memoria (de un jugador o de una plantilla: entrada NO fiable) y devuelve su extensión en
/// minúsculas: raster de los de siempre, su contenido es de verdad de ese tipo, pesa ≤ `MAX_BYTES_SUBIDA` y sus medidas no son una «bomba».
pub fn validar_bytes(bytes: &[u8], extension: &str) -> Result<String, String> {
    let ext = extension.to_ascii_lowercase();
    if !EXTENSIONES_MAPA.contains(&ext.as_str()) {
        return Err("Formato de imagen no admitido (png, jpg, webp, gif o bmp)".into());
    }
    if bytes.is_empty() || bytes.len() > MAX_BYTES_SUBIDA {
        return Err(format!("La imagen no puede pasar de {} MB", MAX_BYTES_SUBIDA / (1024 * 1024)));
    }
    let formato = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|r| r.format())
        .ok_or("El archivo no es una imagen")?;
    let esperado: &[&str] = match formato {
        image::ImageFormat::Png => &["png"],
        image::ImageFormat::Jpeg => &["jpg", "jpeg"],
        image::ImageFormat::WebP => &["webp"],
        image::ImageFormat::Gif => &["gif"],
        image::ImageFormat::Bmp => &["bmp"],
        _ => return Err("Formato de imagen no admitido".into()),
    };
    if !esperado.contains(&ext.as_str()) {
        return Err("El archivo no es del tipo que dice su extensión".into());
    }
    let (ancho, alto) = dimensiones_de_bytes(bytes).ok_or("La imagen está dañada")?;
    if ancho == 0 || alto == 0 || ancho > MAX_LADO_SUBIDA || alto > MAX_LADO_SUBIDA || u64::from(ancho) * u64::from(alto) > MAX_PIXELES_SUBIDA {
        return Err(format!("La imagen es demasiado grande (máximo {MAX_LADO_SUBIDA}×{MAX_LADO_SUBIDA} píxeles)"));
    }
    Ok(ext)
}

/// Tamaño en píxeles de una imagen ya importada (`ruta` relativa, "imagenes/..."). Solo lee la
/// cabecera, así que es instantáneo. `None` si no se puede leer
/// (archivo dañado o que no existe). Los lados se recortan a `u16`, que es lo que guarda `Mapa`.
pub fn dimensiones(dir_datos: &Path, ruta: &str) -> Option<(u16, u16)> {
    let archivo = archivos::ruta_segura(dir_datos, ruta, &["imagenes"]).ok()?;
    let (w, h) = ImageReader::open(archivo).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    let lado = |v: u32| v.clamp(1, u32::from(u16::MAX)) as u16;
    Some((lado(w), lado(h)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablero_general::almacen::pruebas::dir_temporal;

    #[test]
    fn la_misma_imagen_se_guarda_una_vez_y_con_ruta_relativa() {
        let datos = dir_temporal("img_datos");
        let origen = dir_temporal("img_origen");
        fs::create_dir_all(&origen).unwrap();
        fs::write(origen.join("mapa.PNG"), b"contenido-de-prueba").unwrap();
        fs::write(origen.join("copia.png"), b"contenido-de-prueba").unwrap();

        let a = importar(&datos, &origen.join("mapa.PNG"), Uso::Mapa).unwrap();
        let b = importar(&datos, &origen.join("copia.png"), Uso::Mapa).unwrap();

        assert_eq!(a, b, "mismo contenido => mismo nombre");
        assert!(a.starts_with("imagenes/") && a.ends_with(".png"), "{a}");
        assert!(datos.join(&a).is_file());
        assert_eq!(fs::read_dir(datos.join("imagenes")).unwrap().count(), 1);
    }

    #[test]
    fn rechaza_extensiones_y_rutas_no_validas() {
        let datos = dir_temporal("img_rechazo");
        let origen = dir_temporal("img_rechazo_o");
        fs::create_dir_all(&origen).unwrap();
        fs::write(origen.join("script.exe"), b"x").unwrap();

        assert!(importar(&datos, &origen.join("script.exe"), Uso::Mapa).is_err());
        assert!(importar(&datos, &origen.join("no_existe.png"), Uso::Mapa).is_err());
        assert!(importar(&datos, &origen, Uso::Mapa).is_err()); // un directorio
    }

    /// Un BMP que dice medir `ancho`×`alto` (solo la cabecera: no hace falta que traiga los píxeles).
    fn bmp_que_dice(ancho: i32, alto: i32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"BM");
        b.extend_from_slice(&(54u32 + 16).to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&54u32.to_le_bytes());
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&ancho.to_le_bytes());
        b.extend_from_slice(&alto.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&[0; 24]);
        b.extend_from_slice(&[0; 16]);
        b
    }

    #[test]
    fn una_foto_subida_gigantesca_se_rechaza_aunque_pese_poco() {
        let datos = dir_temporal("img_bomba");
        assert_eq!(dimensiones_de_bytes(&bmp_que_dice(20000, 20000)), Some((20000, 20000)));
        let e = importar_bytes(&datos, &bmp_que_dice(20000, 20000), "bmp").unwrap_err();
        assert!(e.contains("demasiado grande"), "{e}");
        assert!(importar_bytes(&datos, &bmp_que_dice(8000, 8000), "bmp").is_err(), "64 Mpx: pasa del total");

        let mut png = Vec::new();
        image::RgbaImage::new(64, 32).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert!(importar_bytes(&datos, &png, "png").is_ok(), "una normal sí");
    }

    #[test]
    fn el_fondo_de_un_mapa_se_guarda_como_webp_y_la_foto_de_una_ficha_no() {
        let datos = dir_temporal("img_webp");
        let origen = dir_temporal("img_webp_o");
        fs::create_dir_all(&origen).unwrap();
        let mut img = image::RgbaImage::from_pixel(64, 40, image::Rgba([200, 30, 30, 255]));
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        img.save(origen.join("mapa.png")).unwrap();

        let ruta = importar(&datos, &origen.join("mapa.png"), Uso::Mapa).unwrap();
        assert!(ruta.ends_with(".webp"), "{ruta}");
        let mini = crate::tablero_general::miniaturas::ruta_miniatura(&ruta, crate::tablero_general::miniaturas::Tipo::Mapa).unwrap();
        assert!(datos.join(mini).is_file(), "la miniatura del mapa se hace al importar, sin decodificar otra vez");
        let bytes = fs::read(datos.join(&ruta)).unwrap();
        assert!(bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP");
        assert_eq!(dimensiones(&datos, &ruta), Some((64, 40)));
        let vuelta = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let c = vuelta.get_pixel(30, 20);
        assert!((c[0] as i32 - 200).abs() < 12 && (c[1] as i32 - 30).abs() < 12, "colores casi iguales: {c:?}");
        assert_eq!(vuelta.get_pixel(0, 0)[3], 0, "la transparencia se conserva");
        // La misma imagen dos veces es un solo archivo
        assert_eq!(importar(&datos, &origen.join("mapa.png"), Uso::Mapa).unwrap(), ruta);
        assert_eq!(fs::read_dir(datos.join("imagenes")).unwrap().count(), 1);
        // La foto de una ficha se guarda tal cual
        assert!(importar(&datos, &origen.join("mapa.png"), Uso::Ficha).unwrap().ends_with(".png"));
    }

    /// Un GIF de `n` fotogramas de `ancho`×`alto`, cada uno de un color.
    fn gif_de(n: u8, ancho: u32, alto: u32) -> Vec<u8> {
        use image::codecs::gif::GifEncoder;
        let mut salida = Vec::new();
        {
            let mut e = GifEncoder::new(&mut salida);
            for i in 0..n {
                let img = image::RgbaImage::from_pixel(ancho, alto, image::Rgba([i * 40, 200, 10, 255]));
                e.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(100, 1))).unwrap();
            }
        }
        salida
    }

    #[test]
    fn un_gif_animado_pasa_a_webp_animado_reducido_y_uno_quieto_no() {
        let animado = gif_de(3, 200, 100);
        let webp = gif_a_webp_animado(&animado, 40).unwrap().expect("tiene varios fotogramas");
        assert!(webp.starts_with(b"RIFF") && &webp[8..12] == b"WEBP");
        assert!(webp.windows(4).any(|w| w == b"ANMF"), "es animado");
        // El lado menor pasa de 100 a 40 y el mayor conserva la proporción
        assert_eq!(dimensiones_de_bytes(&webp), Some((80, 40)));
        // Si ya es más pequeño que el máximo no se agranda
        let pequeno = gif_a_webp_animado(&animado, 480).unwrap().unwrap();
        assert_eq!(dimensiones_de_bytes(&pequeno), Some((200, 100)));
        // Con un solo fotograma no hay animación que conservar
        assert_eq!(gif_a_webp_animado(&gif_de(1, 50, 50), 480).unwrap(), None);
    }

    #[test]
    fn un_mapa_estatico_se_reduce_a_la_resolucion_maxima_y_uno_pequeno_no() {
        let datos = dir_temporal("img_reduce");
        let origen = dir_temporal("img_reduce_o");
        fs::create_dir_all(&origen).unwrap();
        // Lado menor 2000 > 1440: se reduce conservando la proporción (3000×2000 → 2160×1440)
        image::RgbaImage::from_pixel(3000, 2000, image::Rgba([10, 120, 200, 255])).save(origen.join("grande.png")).unwrap();
        image::RgbaImage::from_pixel(800, 600, image::Rgba([10, 120, 200, 255])).save(origen.join("pequena.png")).unwrap();
        let grande = importar(&datos, &origen.join("grande.png"), Uso::Mapa).unwrap();
        assert_eq!(dimensiones(&datos, &grande), Some((2160, RESOLUCION_MAX_MAPA as u16)));
        let pequena = importar(&datos, &origen.join("pequena.png"), Uso::Mapa).unwrap();
        assert_eq!(dimensiones(&datos, &pequena), Some((800, 600)), "nunca se agranda");
        // Un WebP con pérdidas pero demasiado grande también se reduce (uno que cabe se deja tal cual: otro test)
        let enorme = image::RgbaImage::from_pixel(2000, 1600, image::Rgba([10, 120, 200, 255]));
        let webp = webp::Encoder::from_rgba(enorme.as_raw(), 2000, 1600).encode(80.0).to_vec();
        fs::write(origen.join("enorme.webp"), &webp).unwrap();
        let ruta = importar(&datos, &origen.join("enorme.webp"), Uso::Mapa).unwrap();
        assert_eq!(dimensiones(&datos, &ruta), Some((1800, RESOLUCION_MAX_MAPA as u16)));
        assert!(!es_animada(&ruta));
    }

    #[test]
    fn un_webp_animado_que_ya_viene_asi_se_guarda_con_la_marca() {
        let datos = dir_temporal("img_anim_marca");
        let origen = dir_temporal("img_anim_marca_o");
        fs::create_dir_all(&origen).unwrap();
        let animado = gif_a_webp_animado(&gif_de(3, 64, 32), 480).unwrap().unwrap();
        assert!(webp_animado(&animado));
        fs::write(origen.join("a.webp"), &animado).unwrap();
        let ruta = importar(&datos, &origen.join("a.webp"), Uso::Ficha).unwrap();
        assert!(es_animada(&ruta), "{ruta}");
        assert_eq!(fs::read(datos.join(&ruta)).unwrap(), animado, "tal cual");
        let quieto = webp::Encoder::from_rgba(&[0u8; 4 * 16 * 16], 16, 16).encode(80.0).to_vec();
        assert!(!webp_animado(&quieto) && !webp_animado(b"nada"));
    }

    #[test]
    fn el_gif_animado_de_un_mapa_o_una_ficha_se_guarda_como_webp_animado() {
        let datos = dir_temporal("img_gif");
        let origen = dir_temporal("img_gif_o");
        fs::create_dir_all(&origen).unwrap();
        fs::write(origen.join("anim.gif"), gif_de(3, 64, 32)).unwrap();
        let mapa = importar(&datos, &origen.join("anim.gif"), Uso::Mapa).unwrap();
        assert!(mapa.ends_with(".anim.webp") && es_animada(&mapa), "lleva la marca de animada: {mapa}");
        assert!(fs::read(datos.join(&mapa)).unwrap().windows(4).any(|w| w == b"ANMF"));
        assert_eq!(dimensiones(&datos, &mapa), Some((64, 32)));
        let mini = crate::tablero_general::miniaturas::ruta_miniatura(&mapa, crate::tablero_general::miniaturas::Tipo::Mapa).unwrap();
        assert!(datos.join(mini).is_file(), "su miniatura es el primer fotograma");
        let ficha = importar(&datos, &origen.join("anim.gif"), Uso::Ficha).unwrap();
        assert_eq!(ficha, mapa, "mismo contenido, mismo archivo");
        // Un GIF de un fotograma sigue siendo una imagen cualquiera
        image::RgbaImage::from_pixel(16, 16, image::Rgba([10, 200, 10, 255])).save(origen.join("quieto.gif")).unwrap();
        assert!(importar(&datos, &origen.join("quieto.gif"), Uso::Ficha).unwrap().ends_with(".gif"));
        assert!(importar(&datos, &origen.join("quieto.gif"), Uso::Mapa).unwrap().ends_with(".webp"));
        // La foto que sube un jugador pasa por lo mismo
        assert!(importar_bytes(&datos, &gif_de(2, 30, 30), "gif").unwrap().ends_with(".webp"));
    }

    #[test]
    fn un_webp_con_perdidas_se_deja_y_uno_sin_perdidas_se_comprime() {
        let datos = dir_temporal("img_webp2");
        let origen = dir_temporal("img_webp2_o");
        fs::create_dir_all(&origen).unwrap();
        let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([10, 120, 200, 255]));
        let sin = webp::Encoder::from_rgba(img.as_raw(), 64, 64).encode_lossless().to_vec();
        let con = webp::Encoder::from_rgba(img.as_raw(), 64, 64).encode(80.0).to_vec();
        assert!(webp_sin_perdidas(&sin) && !webp_sin_perdidas(&con) && !webp_sin_perdidas(b"nada"));
        fs::write(origen.join("sin.webp"), &sin).unwrap();
        fs::write(origen.join("con.webp"), &con).unwrap();

        let ruta_con = importar(&datos, &origen.join("con.webp"), Uso::Mapa).unwrap();
        assert_eq!(fs::read(datos.join(ruta_con)).unwrap(), con, "con pérdidas: igual que vino");
        let ruta_sin = importar(&datos, &origen.join("sin.webp"), Uso::Mapa).unwrap();
        let guardado = fs::read(datos.join(ruta_sin)).unwrap();
        assert_ne!(guardado, sin);
        assert!(!webp_sin_perdidas(&guardado), "sin pérdidas: se recomprime con pérdida");
    }

    #[test]
    fn lee_el_tamano_de_una_imagen_importada() {
        let datos = dir_temporal("img_dims");
        let origen = dir_temporal("img_dims_o");
        fs::create_dir_all(&origen).unwrap();
        image::RgbaImage::new(37, 12).save(origen.join("mapa.png")).unwrap();
        fs::write(origen.join("roto.png"), b"esto no es un png").unwrap();
        fs::write(origen.join("dibujo.svg"), b"<svg/>").unwrap();

        let png = importar(&datos, &origen.join("mapa.png"), Uso::Mapa).unwrap();
        assert_eq!(dimensiones(&datos, &png), Some((37, 12)));

        let roto = importar(&datos, &origen.join("roto.png"), Uso::Mapa).unwrap();
        assert_eq!(dimensiones(&datos, &roto), None);
        assert!(importar(&datos, &origen.join("dibujo.svg"), Uso::Mapa).is_err(), "un mapa no admite SVG");
        // La foto de una ficha sí: va en un contenedor que fija el tamaño, aunque no se pueda medir
        let svg = importar(&datos, &origen.join("dibujo.svg"), Uso::Ficha).unwrap();
        assert_eq!(dimensiones(&datos, &svg), None);
        assert_eq!(dimensiones(&datos, "imagenes/no_existe.png"), None);
        assert_eq!(dimensiones(&datos, "../fuera.png"), None);
    }
}
