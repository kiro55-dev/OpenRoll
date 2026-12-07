// src-tauri/src/tablero_general/mapa_exportado.rs
//
// Exportar un mapa a UN archivo `.webp` para compartirlo: la imagen de fondo más, en su bloque de metadatos XMP, todo lo que define el
// mapa en OpenRoll (la mazmorra entera, con lo explorado y lo no explorado, la rejilla y el nombre). Quien lo importe como fondo de un
// mapa recibe también la mazmorra (`partida::cargar_mapa_de_imagen`).
//
//  * Formato: WebP extendido (chunk `VP8X` con el flag de XMP) con un chunk `XMP ` al final. Dentro, un `x:xmpmeta` mínimo con el
//    atributo `openroll:mapa="…"`: el JSON de `MapaExportado` comprimido (deflate) y en base64, así no hay que escapar nada en el XML ni
//    hace falta un parser XML para leerlo (se busca el atributo). Cualquier visor de imágenes ve la imagen normal.
//  * Lo que llega de fuera NO es fiable: tamaños acotados (chunk, base64, descomprimido) y la mazmorra pasa por
//    `mazmorra::validar_importada` contra la rejilla del mapa de destino.
//  * El fondo que se GUARDA en `imagenes/` nunca lleva este bloque (`imagenes::importar` lo quita): esa imagen viaja entera a los
//    jugadores, que si no podrían leer las salas que aún no han descubierto.
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};

use crate::tablero_general::archivos;
use crate::tablero_general::imagenes;
use crate::tablero_general::mazmorra::Mazmorra;
use crate::tablero_general::modelos::Mapa;
use crate::tablero_general::tablero::{Rejilla, REJILLA_MAX, REJILLA_MIN};

/// Lo que dice el campo `formato` de un mapa exportado por OpenRoll.
pub const FORMATO: &str = "openroll-mapa";
/// Versión del contenido. Un archivo de una versión MAYOR no se lee (traería cosas que esta versión perdería).
pub const VERSION: u32 = 1;
/// Topes de lo que se lee de un archivo de fuera.
/// (El bloque lleva también las imágenes de los decorados, en base64: ver `MAX_BYTES_IMAGENES`.)
const MAX_CHUNK_XMP: usize = 64 * 1024 * 1024;
const MAX_JSON: u64 = 64 * 1024 * 1024;
/// Lo que pueden pesar como mucho, juntas, las imágenes de los decorados de un mapa exportado.
pub const MAX_BYTES_IMAGENES: usize = 32 * 1024 * 1024;
/// Imágenes de decorados como mucho en un mapa exportado.
const MAX_IMAGENES: usize = 500;

/// El nombre en el banco de decoraciones de cada imagen (`ruta → nombre`), para que al importar el mapa entren con él.
pub type NombresDecoraciones = HashMap<String, String>;

/// Una imagen de los decorados del mapa, entera (en base64; un WebP animado lo es con toda su animación).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ImagenExportada {
    /// La ruta que tenía en la partida de origen: los decorados la nombran así.
    pub ruta: String,
    #[serde(default)]
    pub nombre: String,
    pub datos: String,
}
/// Largo máximo del nombre del mapa que se importa.
const MAX_NOMBRE: usize = 100;

/// El atributo XMP que lleva el mapa (y su espacio de nombres).
const ATRIBUTO: &str = "openroll:mapa=\"";
const ESPACIO_NOMBRES: &str = "urn:openroll:mapa:1";

/// Lo que va dentro del WebP.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MapaExportado {
    pub formato: String,
    pub version: u32,
    #[serde(default)]
    pub nombre: String,
    /// Medidas en px de la imagen exportada y casillas de su rejilla: si al importarla la imagen se reduce, la rejilla se recalcula para
    /// que salgan las MISMAS casillas (`rejilla_para`).
    pub ancho: u16,
    pub alto: u16,
    pub columnas: u16,
    pub filas: u16,
    pub rejilla: u16,
    pub grosor: u16,
    pub color_opacidad: Vec<u8>,
    /// `None` si el mapa exportado no tenía mazmorra.
    #[serde(default)]
    pub mazmorra: Option<Mazmorra>,
    /// Las imágenes de sus decorados (una vez cada una).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imagenes: Vec<ImagenExportada>,
}

impl MapaExportado {
    /// Lo que se exporta de un mapa cuya imagen (ya con su forma final) mide `ancho × alto`.
    pub fn de_mapa(mapa: &Mapa, ancho: u16, alto: u16) -> Self {
        let r = Rejilla::de(mapa);
        let mazmorra = mapa.mazmorra.clone().map(|m| Mazmorra {
            // Los campos derivados de los jugadores nunca se guardan, pero por si acaso
            visible: vec![],
            niebla: vec![],
            penumbra: vec![],
            parcial: vec![],
            ..m
        });
        MapaExportado {
            formato: FORMATO.into(),
            version: VERSION,
            nombre: mapa.nombre.clone(),
            ancho,
            alto,
            columnas: r.columnas,
            filas: r.filas,
            rejilla: mapa.rejilla,
            grosor: mapa.grosor,
            color_opacidad: mapa.color_opacidad.clone(),
            mazmorra,
            imagenes: vec![],
        }
    }

    /// El nombre limpio (sin caracteres de control ni bidi, recortado), o `None` si queda vacío.
    pub fn nombre_limpio(&self) -> Option<String> {
        limpiar_nombre(&self.nombre)
    }
}

/// Un nombre que viene de fuera, limpio (sin caracteres de control ni bidi, recortado a `MAX_NOMBRE`), o `None` si queda vacío. Lo usan
/// el mapa y la zona (`zona_exportada.rs`).
pub fn limpiar_nombre(nombre: &str) -> Option<String> {
    let limpio: String = nombre
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'))
        .take(MAX_NOMBRE)
        .collect();
    let limpio = limpio.trim().to_string();
    (!limpio.is_empty()).then_some(limpio)
}

// ========================================================
// RIFF / WebP
// ========================================================

/// Los chunks de un WebP: `(fourcc, inicio del contenido, tamaño)`. `None` si no es un WebP bien formado.
fn chunks(bytes: &[u8]) -> Option<Vec<([u8; 4], usize, usize)>> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let mut lista = Vec::new();
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id: [u8; 4] = bytes[pos..pos + 4].try_into().ok()?;
        let tam = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        let inicio = pos + 8;
        if inicio.checked_add(tam)? > bytes.len() {
            return None; // chunk cortado
        }
        lista.push((id, inicio, tam));
        pos = inicio + tam + (tam & 1);
    }
    Some(lista)
}

/// Rehace el archivo RIFF con estos chunks `(fourcc, contenido)`.
fn montar(partes: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let mut cuerpo = Vec::new();
    cuerpo.extend_from_slice(b"WEBP");
    for (id, datos) in partes {
        cuerpo.extend_from_slice(id);
        cuerpo.extend_from_slice(&(datos.len() as u32).to_le_bytes());
        cuerpo.extend_from_slice(datos);
        if datos.len() & 1 == 1 {
            cuerpo.push(0);
        }
    }
    let mut todo = Vec::with_capacity(cuerpo.len() + 8);
    todo.extend_from_slice(b"RIFF");
    todo.extend_from_slice(&(cuerpo.len() as u32).to_le_bytes());
    todo.extend_from_slice(&cuerpo);
    todo
}

/// Bit del flag XMP en el chunk `VP8X`.
const FLAG_XMP: u8 = 0x04;
const FLAG_ALFA: u8 = 0x10;

/// El WebP sin sus chunks `XMP ` (y sin el flag). Si no es un WebP, lo devuelve tal cual.
pub fn quitar_xmp(bytes: &[u8]) -> Vec<u8> {
    let Some(lista) = chunks(bytes) else { return bytes.to_vec() };
    if !lista.iter().any(|(id, ..)| id == b"XMP ") {
        return bytes.to_vec();
    }
    let mut vp8x: Option<Vec<u8>> = None;
    let mut partes: Vec<([u8; 4], &[u8])> = Vec::new();
    for (id, inicio, tam) in &lista {
        let datos = &bytes[*inicio..*inicio + *tam];
        match id {
            b"XMP " => {}
            b"VP8X" if datos.len() >= 10 => {
                let mut v = datos.to_vec();
                v[0] &= !FLAG_XMP;
                vp8x = Some(v);
                partes.push((*id, &[])); // sitio del VP8X: se rellena abajo
            }
            _ => partes.push((*id, datos)),
        }
    }
    let vp8x = vp8x.unwrap_or_default();
    let partes: Vec<([u8; 4], &[u8])> =
        partes.into_iter().map(|(id, d)| if &id == b"VP8X" { (id, vp8x.as_slice()) } else { (id, d) }).collect();
    montar(&partes)
}

/// El WebP con `xmp` como su bloque XMP (sustituye al que tuviera). Un WebP simple pasa a extendido (`VP8X`). `Err` si no es un WebP.
pub fn poner_xmp(bytes: &[u8], xmp: &[u8]) -> Result<Vec<u8>, String> {
    let limpio = quitar_xmp(bytes);
    let lista = chunks(&limpio).ok_or("La imagen no es un WebP válido")?;
    let mut partes: Vec<([u8; 4], Vec<u8>)> = lista.iter().map(|(id, i, t)| (*id, limpio[*i..*i + *t].to_vec())).collect();
    match partes.first_mut() {
        Some((id, datos)) if id == b"VP8X" && datos.len() >= 10 => datos[0] |= FLAG_XMP,
        Some((id, datos)) if id == b"VP8 " || id == b"VP8L" => {
            let (ancho, alto) = imagenes::dimensiones_de_bytes(&limpio).ok_or("La imagen WebP está dañada")?;
            if ancho == 0 || alto == 0 || ancho > 1 << 24 || alto > 1 << 24 {
                return Err("La imagen WebP está dañada".into());
            }
            // VP8L: el bit 28 de su cabecera dice si usa alfa
            let alfa = id == b"VP8L" && datos.len() >= 5 && u32::from_le_bytes([datos[1], datos[2], datos[3], datos[4]]) & (1 << 28) != 0;
            let mut v = vec![FLAG_XMP | if alfa { FLAG_ALFA } else { 0 }, 0, 0, 0];
            v.extend_from_slice(&(ancho - 1).to_le_bytes()[..3]);
            v.extend_from_slice(&(alto - 1).to_le_bytes()[..3]);
            partes.insert(0, (*b"VP8X", v));
        }
        _ => return Err("La imagen no es un WebP válido".into()),
    }
    partes.push((*b"XMP ", xmp.to_vec()));
    let refs: Vec<([u8; 4], &[u8])> = partes.iter().map(|(id, d)| (*id, d.as_slice())).collect();
    Ok(montar(&refs))
}

/// El contenido del bloque XMP de un WebP, si tiene (y no es enorme).
fn xmp_de(bytes: &[u8]) -> Option<&[u8]> {
    let (_, inicio, tam) = chunks(bytes)?.into_iter().find(|(id, ..)| id == b"XMP ")?;
    (tam <= MAX_CHUNK_XMP).then(|| &bytes[inicio..inicio + tam])
}

// ========================================================
// CONTENIDO
// ========================================================

/// El bloque XMP con el mapa dentro.
pub fn codificar(mapa: &MapaExportado) -> Vec<u8> {
    let json = serde_json::to_vec(mapa).expect("un mapa se puede serializar");
    let mut z = DeflateEncoder::new(Vec::new(), Compression::best());
    z.write_all(&json).expect("en memoria");
    let comprimido = z.finish().expect("en memoria");
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description rdf:about=\"\" xmlns:openroll=\"{ESPACIO_NOMBRES}\" {ATRIBUTO}{}\"/>\
         </rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>",
        STANDARD.encode(comprimido)
    )
    .into_bytes()
}

/// El mapa que lleva un WebP. `None`: no lleva ninguno de OpenRoll; `Some(Err)`: lo lleva pero está dañado o es de una versión más nueva.
pub fn leer(bytes: &[u8]) -> Option<Result<MapaExportado, String>> {
    let xmp = xmp_de(bytes)?;
    let inicio = xmp.windows(ATRIBUTO.len()).position(|w| w == ATRIBUTO.as_bytes())? + ATRIBUTO.len();
    Some(leer_valor(&xmp[inicio..]))
}

fn leer_valor(resto: &[u8]) -> Result<MapaExportado, String> {
    const DANADO: &str = "El mapa que trae la imagen está dañado";
    let fin = resto.iter().position(|&b| b == b'"').ok_or(DANADO)?;
    let comprimido = STANDARD.decode(&resto[..fin]).map_err(|_| DANADO)?;
    let mut json = Vec::new();
    DeflateDecoder::new(comprimido.as_slice()).take(MAX_JSON + 1).read_to_end(&mut json).map_err(|_| DANADO)?;
    if json.len() as u64 > MAX_JSON {
        return Err("El mapa que trae la imagen es demasiado grande".into());
    }
    let mapa: MapaExportado = serde_json::from_slice(&json).map_err(|_| DANADO)?;
    if mapa.formato != FORMATO {
        return Err(DANADO.into());
    }
    if mapa.version > VERSION {
        return Err("El mapa que trae la imagen es de una versión más nueva de OpenRoll: actualiza la app".into());
    }
    if mapa.columnas == 0 || mapa.filas == 0 || mapa.ancho == 0 || mapa.alto == 0 {
        return Err(DANADO.into());
    }
    Ok(mapa)
}

/// El mapa que lleva el archivo `origen` (solo un `.webp` puede llevarlo). `Ok(None)` si no lleva ninguno.
pub fn leer_archivo(origen: &Path) -> Result<Option<MapaExportado>, String> {
    let es_webp = origen.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("webp"));
    if !es_webp {
        return Ok(None);
    }
    let meta = std::fs::metadata(origen).map_err(|e| format!("No se puede leer la imagen: {e}"))?;
    if !meta.is_file() || meta.len() > imagenes::MAX_BYTES {
        return Ok(None);
    }
    let bytes = std::fs::read(origen).map_err(|e| format!("No se puede leer la imagen: {e}"))?;
    leer(&bytes).transpose()
}

/// El tamaño de casilla para que un mapa cuya imagen mide `ancho × alto` tenga las MISMAS casillas que el exportado. Si la imagen mide
/// lo mismo, el de siempre; si se redujo al importarla, el que dé exactamente esas columnas y filas (el más parecido a la proporción).
pub fn rejilla_para(e: &MapaExportado, ancho: u16, alto: u16) -> Result<u16, String> {
    let objetivo = Rejilla { columnas: e.columnas, filas: e.filas };
    if (REJILLA_MIN..=REJILLA_MAX).contains(&e.rejilla) && Rejilla::nueva(ancho, alto, e.rejilla) == objetivo {
        return Ok(e.rejilla);
    }
    let ideal = f64::from(ancho) / f64::from(e.columnas.max(1));
    (REJILLA_MIN..=REJILLA_MAX)
        .filter(|&t| Rejilla::nueva(ancho, alto, t) == objetivo)
        .min_by(|a, b| (f64::from(*a) - ideal).abs().total_cmp(&(f64::from(*b) - ideal).abs()))
        .ok_or_else(|| "La mazmorra de la imagen no encaja en ella (se ha cambiado su tamaño)".to_string())
}

// ========================================================
// EXPORTAR
// ========================================================

/// Lado (px) de la imagen negra de un mapa sin fondo que no dice su tamaño.
const LADO_NEGRO_DEFECTO: u16 = 1000;

/// El `.webp` exportado de un mapa: su fondo (o una imagen negra del tamaño del mapa si no tiene) con el mapa en el bloque XMP.
/// Un fondo que ya es WebP (también animado) va tal cual; otro formato se pasa a WebP al MISMO tamaño (las casillas no cambian).
pub fn exportar(dir_datos: &Path, mapa: &Mapa, nombres: &NombresDecoraciones) -> Result<Vec<u8>, String> {
    let fondo = match mapa.url_imagen_fondo.as_deref().filter(|u| !u.trim().is_empty()) {
        Some(url) => {
            let archivo = archivos::ruta_segura(dir_datos, url, &["imagenes"])?;
            let bytes = std::fs::read(&archivo).map_err(|e| format!("No se puede leer la imagen del mapa: {e}"))?;
            if chunks(&bytes).is_some() {
                bytes
            } else {
                let imagen = image::load_from_memory(&bytes).map_err(|e| format!("No se puede leer la imagen del mapa: {e}"))?;
                imagenes::imagen_a_webp(&imagen).ok_or("La imagen del mapa es demasiado grande para WebP")?
            }
        }
        None => {
            let ancho = if mapa.ancho == 0 { LADO_NEGRO_DEFECTO } else { mapa.ancho };
            let alto = if mapa.alto == 0 { LADO_NEGRO_DEFECTO } else { mapa.alto };
            let negro = image::RgbaImage::from_pixel(u32::from(ancho), u32::from(alto), image::Rgba([0, 0, 0, 255]));
            imagenes::imagen_a_webp(&image::DynamicImage::ImageRgba8(negro)).ok_or("No se pudo crear la imagen del mapa")?
        }
    };
    let (ancho, alto) = imagenes::dimensiones_de_bytes(&fondo).ok_or("La imagen del mapa está dañada")?;
    let lado = |v: u32| v.clamp(1, u32::from(u16::MAX)) as u16;
    let mut datos = MapaExportado::de_mapa(mapa, lado(ancho), lado(alto));
    datos.imagenes = imagenes_de_decorados(dir_datos, mapa, nombres)?;
    poner_xmp(&fondo, &codificar(&datos))
}

/// Las imágenes de los decorados del mapa, enteras y en base64 (cada una una vez). Una que ya no está en disco se omite (su decorado
/// no entrará al importar).
fn imagenes_de_decorados(dir_datos: &Path, mapa: &Mapa, nombres: &NombresDecoraciones) -> Result<Vec<ImagenExportada>, String> {
    let rutas: BTreeSet<&str> = crate::tablero_general::mazmorra::rutas_de_decorados(mapa).collect();
    let mut total = 0usize;
    let mut v = Vec::new();
    for ruta in rutas {
        let Ok(archivo) = archivos::ruta_segura(dir_datos, ruta, &["imagenes"]) else { continue };
        let Ok(bytes) = std::fs::read(&archivo) else { continue };
        total = total.saturating_add(bytes.len());
        if total > MAX_BYTES_IMAGENES {
            return Err(format!("Las imágenes de los decorados del mapa pasan de {} MB", MAX_BYTES_IMAGENES / (1024 * 1024)));
        }
        v.push(ImagenExportada { ruta: ruta.to_string(), nombre: nombres.get(ruta).cloned().unwrap_or_default(), datos: STANDARD.encode(&bytes) });
    }
    Ok(v)
}

/// Guarda en `imagenes/` las imágenes que trae un mapa exportado (entrada NO fiable: cada una se comprueba como una subida) y
/// devuelve, por ruta de origen, la imagen guardada y su nombre. Las que no valen se omiten (sus decorados no entran).
/// Disco, sin el candado del estado.
pub fn guardar_imagenes(dir_datos: &Path, datos: &MapaExportado) -> HashMap<String, (imagenes::ImagenDecorado, String)> {
    let mut hechas = HashMap::new();
    let mut total = 0usize;
    for img in datos.imagenes.iter().take(MAX_IMAGENES) {
        if hechas.contains_key(&img.ruta) {
            continue;
        }
        let Ok(bytes) = STANDARD.decode(img.datos.as_bytes()) else { continue };
        total = total.saturating_add(bytes.len());
        if total > MAX_BYTES_IMAGENES {
            break;
        }
        match imagenes::importar_decorado_bytes(dir_datos, &bytes) {
            Ok(guardada) => {
                hechas.insert(img.ruta.clone(), (guardada, limpiar_nombre(&img.nombre).unwrap_or_default()));
            }
            Err(e) => eprintln!("[mapa_exportado] imagen de decorado descartada: {e}"),
        }
    }
    hechas
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablero_general::almacen::pruebas::dir_temporal;
    use crate::tablero_general::mazmorra::{empaquetar, validar_importada, Borde, Luz, Muro, Tramo};

    fn mazmorra_completa() -> Mazmorra {
        let pared = |x, y, vertical| Muro {
            borde: Borde { x, y, vertical },
            color: [10, 20, 30, 255],
            grosor: 4,
            automatico: true,
            puerta: None,
            sobre_muro: false,
            atras: false,
            candado: false,
        };
        let mut puerta = pared(2, 1, true);
        (puerta.automatico, puerta.puerta, puerta.candado, puerta.atras) = (false, Some(false), true, true);
        Mazmorra {
            suelo: vec![Tramo { y: 1, x0: 1, x1: 4, v: empaquetar([200, 100, 50, 180]) }],
            oscuro: vec![Tramo { y: 1, x0: 3, x1: 4, v: 1 }],
            inicial: vec![Tramo { y: 1, x0: 1, x1: 1, v: 1 }],
            explorado: vec![Tramo { y: 1, x0: 1, x1: 2, v: 1 }],
            muros: vec![pared(1, 1, false), puerta],
            luces: vec![Luz { x: 4, y: 1, radio: 3 }],
            ocultar_fuera: true,
            ..Mazmorra::default()
        }
    }

    fn mapa(url: Option<String>, ancho: u16, alto: u16) -> Mapa {
        Mapa {
            id: 1,
            id_zona: 1,
            nombre: "Cripta".into(),
            url_imagen_fondo: url,
            ancho,
            alto,
            rejilla: 20,
            color_opacidad: vec![1, 2, 3, 4],
            grosor: 2,
            orden: 0,
            compartido: false,
            batalla: None,
            mazmorra: Some(mazmorra_completa()),
        }
    }

    fn rgba(ancho: u32, alto: u32) -> image::RgbaImage {
        image::RgbaImage::from_fn(ancho, alto, |x, y| image::Rgba([(x * 3) as u8, (y * 5) as u8, 90, if x < 4 { 100 } else { 255 }]))
    }

    fn con_perdida(ancho: u32, alto: u32) -> Vec<u8> {
        webp::Encoder::from_rgba(rgba(ancho, alto).as_raw(), ancho, alto).encode(80.0).to_vec()
    }

    fn sin_perdida(ancho: u32, alto: u32) -> Vec<u8> {
        webp::Encoder::from_rgba(rgba(ancho, alto).as_raw(), ancho, alto).encode_lossless().to_vec()
    }

    fn animado(ancho: u32, alto: u32) -> Vec<u8> {
        let mut c = webp_animation::Encoder::new((ancho, alto)).unwrap();
        c.add_frame(rgba(ancho, alto).as_raw(), 0).unwrap();
        c.add_frame(&vec![255u8; (ancho * alto * 4) as usize], 100).unwrap();
        c.finalize(200).unwrap().to_vec()
    }

    #[test]
    fn el_mapa_va_y_vuelve_dentro_de_webp_con_perdida_sin_perdida_y_animados() {
        let datos = MapaExportado::de_mapa(&mapa(None, 100, 60), 100, 60);
        for original in [con_perdida(100, 60), sin_perdida(100, 60), animado(100, 60)] {
            let con = poner_xmp(&original, &codificar(&datos)).unwrap();
            // La imagen se sigue leyendo igual
            assert_eq!(imagenes::dimensiones_de_bytes(&con), Some((100, 60)));
            assert!(image::load_from_memory(&con).is_ok());
            // Y el mapa sale tal cual
            assert_eq!(leer(&con), Some(Ok(datos.clone())));
            // Ponerlo dos veces no deja dos bloques
            let otra = poner_xmp(&con, &codificar(&datos)).unwrap();
            assert_eq!(chunks(&otra).unwrap().iter().filter(|(id, ..)| id == b"XMP ").count(), 1);
            // Quitarlo deja la imagen sin mapa y legible
            let sin = quitar_xmp(&con);
            assert_eq!(leer(&sin), None);
            assert!(image::load_from_memory(&sin).is_ok());
        }
        assert_eq!(leer(&con_perdida(10, 10)), None);
    }

    #[test]
    fn la_marca_de_animado_no_cambia_al_poner_el_mapa() {
        let datos = MapaExportado::de_mapa(&mapa(None, 40, 40), 40, 40);
        let anim = poner_xmp(&animado(40, 40), &codificar(&datos)).unwrap();
        let dir = dir_temporal("mapa_exp_anim");
        let ruta = std::env::temp_dir().join("openroll_mapa_exp_anim.webp");
        std::fs::write(&ruta, &anim).unwrap();
        let guardada = imagenes::importar(&dir, &ruta, imagenes::Uso::Mapa).unwrap();
        assert!(imagenes::es_animada(&guardada));
        // Lo guardado NO lleva el mapa (viaja a los jugadores)
        assert_eq!(leer(&std::fs::read(dir.join(&guardada)).unwrap()), None);
    }

    #[test]
    fn un_webp_exportado_se_guarda_sin_el_mapa_pero_se_puede_leer_del_original() {
        let dir = dir_temporal("mapa_exp_importar");
        let datos = MapaExportado::de_mapa(&mapa(None, 120, 80), 120, 80);
        let ruta = std::env::temp_dir().join("openroll_mapa_exp_importar.webp");
        std::fs::write(&ruta, poner_xmp(&con_perdida(120, 80), &codificar(&datos)).unwrap()).unwrap();
        let guardada = imagenes::importar(&dir, &ruta, imagenes::Uso::Mapa).unwrap();
        let bytes = std::fs::read(dir.join(&guardada)).unwrap();
        assert_eq!(leer(&bytes), None);
        assert_eq!(imagenes::dimensiones_de_bytes(&bytes), Some((120, 80)));
        assert_eq!(leer_archivo(&ruta), Ok(Some(datos)));
    }

    #[test]
    fn exportar_un_mapa_sin_imagen_da_un_webp_negro_de_su_tamano_y_con_imagen_usa_la_suya() {
        let dir = dir_temporal("mapa_exp_exportar");
        let sin = exportar(&dir, &mapa(None, 200, 100), &Default::default()).unwrap();
        assert_eq!(imagenes::dimensiones_de_bytes(&sin), Some((200, 100)));
        let pixel = image::load_from_memory(&sin).unwrap().to_rgba8().get_pixel(50, 50).0;
        assert!(pixel[0] < 10 && pixel[1] < 10 && pixel[2] < 10);
        let leido = leer(&sin).unwrap().unwrap();
        assert_eq!(leido.nombre, "Cripta");
        assert_eq!((leido.columnas, leido.filas), (10, 5));
        assert_eq!(leido.mazmorra, Some(mazmorra_completa()));

        // Con un fondo PNG (mapas viejos) se pasa a WebP al mismo tamaño
        std::fs::create_dir_all(dir.join("imagenes")).unwrap();
        image::DynamicImage::ImageRgba8(rgba(64, 32)).save(dir.join("imagenes/viejo.png")).unwrap();
        let con = exportar(&dir, &mapa(Some("imagenes/viejo.png".into()), 64, 32), &Default::default()).unwrap();
        assert_eq!(imagenes::dimensiones_de_bytes(&con), Some((64, 32)));
        assert!(leer(&con).unwrap().is_ok());
        // Una ruta que se sale de la carpeta no se lee
        assert!(exportar(&dir, &mapa(Some("../fuera.webp".into()), 64, 32), &Default::default()).is_err());
    }

    #[test]
    fn lo_danado_o_de_otra_version_es_un_error_y_no_un_mapa() {
        let img = con_perdida(20, 20);
        let roto = poner_xmp(&img, format!("<x {ATRIBUTO}esto no es base64\"/>").as_bytes()).unwrap();
        assert!(matches!(leer(&roto), Some(Err(_))));
        let mut futuro = MapaExportado::de_mapa(&mapa(None, 20, 20), 20, 20);
        futuro.version = VERSION + 1;
        let nuevo = poner_xmp(&img, &codificar(&futuro)).unwrap();
        assert!(matches!(leer(&nuevo), Some(Err(e)) if e.contains("más nueva")));
        // Un XMP sin nuestro atributo no es un mapa
        let ajeno = poner_xmp(&img, b"<x:xmpmeta/>").unwrap();
        assert_eq!(leer(&ajeno), None);
        // Un archivo que no es WebP no se toca
        assert_eq!(quitar_xmp(b"hola"), b"hola".to_vec());
        assert!(poner_xmp(b"hola", b"x").is_err());
    }

    #[test]
    fn la_rejilla_se_recalcula_si_la_imagen_se_redujo() {
        let e = MapaExportado::de_mapa(&mapa(None, 2000, 1000), 2000, 1000); // rejilla 20 → 100 × 50
        assert_eq!(rejilla_para(&e, 2000, 1000), Ok(20));
        let t = rejilla_para(&e, 1000, 500).unwrap(); // a la mitad
        assert_eq!(t, 10);
        assert_eq!(Rejilla::nueva(1000, 500, t), Rejilla { columnas: 100, filas: 50 });
        // Si no hay ningún tamaño con esas casillas, error
        assert!(rejilla_para(&e, 1000, 1000).is_err());
    }

    #[test]
    fn una_mazmorra_de_fuera_se_valida_y_se_limpia() {
        let r = Rejilla { columnas: 10, filas: 5 };
        let mut m = mazmorra_completa();
        m.inicial.push(Tramo { y: 3, x0: 0, x1: 2, v: 7 }); // fuera del suelo: se quita
        m.visible = vec![Tramo { y: 0, x0: 0, x1: 0, v: 1 }]; // derivado: se quita
        m.muros[0].color[3] = 10; // los muros son opacos
        m.muros[0].candado = true; // candado sin puerta: se quita
        let limpia = validar_importada(r, &m).unwrap();
        assert_eq!(limpia.inicial, mazmorra_completa().inicial);
        assert!(limpia.visible.is_empty());
        assert_eq!(limpia.muros[0].color[3], 255);
        assert!(!limpia.muros[0].candado);
        assert!(limpia.muros[1].candado && limpia.muros[1].puerta == Some(false));

        let fuera = |f: &dyn Fn(&mut Mazmorra)| {
            let mut m = mazmorra_completa();
            f(&mut m);
            validar_importada(r, &m).is_err()
        };
        assert!(fuera(&|m| m.suelo.push(Tramo { y: 0, x0: 5, x1: 10, v: 1 })));
        assert!(fuera(&|m| m.suelo.push(Tramo { y: 0, x0: 3, x1: 2, v: 1 })));
        assert!(fuera(&|m| m.muros[0].borde = Borde { x: 11, y: 0, vertical: true }));
        assert!(fuera(&|m| m.muros[0].grosor = 0));
        assert!(fuera(&|m| m.muros.push(m.muros[0].clone())));
        assert!(fuera(&|m| m.luces[0].radio = 0));
        assert!(fuera(&|m| m.luces.push(Luz { x: 10, y: 0, radio: 1 })));
    }
}
