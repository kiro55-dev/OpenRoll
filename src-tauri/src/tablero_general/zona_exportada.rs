// src-tauri/src/tablero_general/zona_exportada.rs
//
// Exportar una ZONA entera a UN archivo `.tar` para compartirla: el manifiesto `zona.json` y, por cada mapa de la zona, el mismo `.webp`
// que produce `mapa_exportado::exportar` (su fondo con la mazmorra, la rejilla y el nombre dentro). Un WebP no puede llevar otros WebP
// dentro, de ahí el contenedor; un tar se abre con cualquier programa de archivos y deja ver los mapas sueltos.
//
//  * Contenido: `zona.json` PRIMERO (`ZonaExportada`: formato, versión, nombre y la lista de mapas con su archivo) y `mapas/001.webp`,
//    `mapas/002.webp`… en el orden de la zona. No viajan las fichas, qué mapas están compartidos ni las batallas (como al exportar un
//    mapa suelto): importar crea una zona NUEVA con los mapas sin compartir.
//  * Lo que llega de fuera NO es fiable. El tar se recorre entrada a entrada y NUNCA se extrae por el nombre que traiga: solo se leen las
//    entradas cuyo nombre está en el manifiesto y tiene exactamente la forma `mapas/NNN.webp`, así que no hay rutas ni `..` que valgan.
//    El tamaño se mira en la cabecera ANTES de leer: manifiesto ≤ 1 MiB, cada mapa ≤ `imagenes::MAX_BYTES`, ≤ `MAX_MAPAS` mapas.
//    Cada mapa vuelve a pasar por sus comprobaciones de siempre (`mapa_exportado::leer`, `mazmorra::validar_importada`).
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::tablero_general::imagenes;
use crate::tablero_general::mapa_exportado::{self, limpiar_nombre};
use crate::tablero_general::modelos::Mapa;

/// Lo que dice el campo `formato` de una zona exportada por OpenRoll.
pub const FORMATO: &str = "openroll-zona";
/// Versión del contenido. Una MAYOR no se lee (traería cosas que esta versión perdería).
pub const VERSION: u32 = 1;
/// Mapas como máximo en una zona exportada (al escribir y al leer).
pub const MAX_MAPAS: usize = 100;
/// Tamaño máximo del manifiesto.
const MAX_MANIFIESTO: u64 = 1024 * 1024;
/// Nombre del manifiesto dentro del tar.
const ARCHIVO_MANIFIESTO: &str = "zona.json";
const NO_ES: &str = "El archivo no es una zona exportada por OpenRoll";

/// El manifiesto: la zona y sus mapas, en su orden.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ZonaExportada {
    pub formato: String,
    pub version: u32,
    #[serde(default)]
    pub nombre: String,
    pub mapas: Vec<MapaDeZona>,
}

/// Un mapa de la zona: su archivo dentro del tar y su nombre (solo para avisar de cuál falla).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MapaDeZona {
    pub archivo: String,
    #[serde(default)]
    pub nombre: String,
}

/// El nombre de archivo del mapa número `i` (desde 0): `mapas/001.webp`.
fn archivo_de(i: usize) -> String {
    format!("mapas/{:03}.webp", i + 1)
}

/// ¿Tiene un nombre de archivo de mapa válido? Exactamente `mapas/` + 3 o más cifras + `.webp`.
fn archivo_valido(s: &str) -> bool {
    let Some(resto) = s.strip_prefix("mapas/").and_then(|r| r.strip_suffix(".webp")) else { return false };
    resto.len() >= 3 && resto.len() <= 6 && resto.bytes().all(|b| b.is_ascii_digit())
}

/// Escribe en `salida` el tar de la zona `nombre` con sus `mapas` (ya en su orden). Cada mapa va como lo exporta `mapa_exportado::exportar`.
pub fn escribir<W: Write>(dir_datos: &Path, nombre: &str, mapas: &[Mapa], nombres: &mapa_exportado::NombresDecoraciones, salida: W) -> Result<(), String> {
    if mapas.is_empty() {
        return Err("La zona no tiene ningún mapa que exportar".into());
    }
    if mapas.len() > MAX_MAPAS {
        return Err(format!("Una zona exportada admite como mucho {MAX_MAPAS} mapas"));
    }
    let manifiesto = ZonaExportada {
        formato: FORMATO.into(),
        version: VERSION,
        nombre: nombre.into(),
        mapas: mapas.iter().enumerate().map(|(i, m)| MapaDeZona { archivo: archivo_de(i), nombre: m.nombre.clone() }).collect(),
    };
    let json = serde_json::to_vec_pretty(&manifiesto).map_err(|e| format!("No se pudo preparar la zona: {e}"))?;
    let mut tar = tar::Builder::new(salida);
    anadir(&mut tar, ARCHIVO_MANIFIESTO, &json)?;
    for (i, mapa) in mapas.iter().enumerate() {
        // Un mapa cada vez: no se juntan todos los fondos en memoria
        let bytes = mapa_exportado::exportar(dir_datos, mapa, nombres).map_err(|e| format!("Mapa «{}»: {e}", mapa.nombre))?;
        anadir(&mut tar, &archivo_de(i), &bytes)?;
    }
    tar.finish().map_err(|e| format!("No se pudo escribir la zona: {e}"))
}

fn anadir<W: Write>(tar: &mut tar::Builder<W>, nombre: &str, datos: &[u8]) -> Result<(), String> {
    let mut cabecera = tar::Header::new_gnu();
    cabecera.set_size(datos.len() as u64);
    cabecera.set_mode(0o644);
    cabecera.set_mtime(0);
    tar.append_data(&mut cabecera, nombre, datos).map_err(|e| format!("No se pudo escribir la zona: {e}"))
}

/// Comprueba el manifiesto y lo deja limpio (nombres sin caracteres de control). Entrada NO fiable.
fn validar(mut z: ZonaExportada) -> Result<ZonaExportada, String> {
    if z.formato != FORMATO {
        return Err(NO_ES.into());
    }
    if z.version > VERSION {
        return Err("La zona es de una versión más nueva de OpenRoll: actualiza la aplicación".into());
    }
    if z.mapas.is_empty() {
        return Err("La zona no trae ningún mapa".into());
    }
    if z.mapas.len() > MAX_MAPAS {
        return Err(format!("La zona trae demasiados mapas (máximo {MAX_MAPAS})"));
    }
    let mut vistos = HashSet::new();
    for m in &mut z.mapas {
        if !archivo_valido(&m.archivo) || !vistos.insert(m.archivo.clone()) {
            return Err("La zona está dañada (nombre de archivo no válido o repetido)".into());
        }
        m.nombre = limpiar_nombre(&m.nombre).unwrap_or_default();
    }
    z.nombre = limpiar_nombre(&z.nombre).unwrap_or_default();
    Ok(z)
}

/// Recorre el tar `origen`: lee y valida el manifiesto (tiene que ser la PRIMERA entrada) y llama a `por_mapa(posición en el manifiesto, mapa,
/// su .webp)` por cada mapa que trae, en el orden del tar; un mapa que el manifiesto dice y el tar no trae, o que pasa de tamaño, va con
/// `Err` (después, en el orden del manifiesto). Devuelve el manifiesto limpio. Se lee un mapa cada vez.
pub fn recorrer<F>(origen: &Path, mut por_mapa: F) -> Result<ZonaExportada, String>
where
    F: FnMut(usize, &MapaDeZona, Result<Vec<u8>, String>),
{
    let archivo = std::fs::File::open(origen).map_err(|e| format!("No se puede leer el archivo: {e}"))?;
    let mut tar = tar::Archive::new(std::io::BufReader::new(archivo));
    let mut entradas = tar.entries().map_err(|_| NO_ES.to_string())?;

    // La primera entrada es el manifiesto
    let mut primera = entradas.next().ok_or(NO_ES)?.map_err(|_| NO_ES.to_string())?;
    let nombre = primera.path().map_err(|_| NO_ES.to_string())?.to_string_lossy().replace('\\', "/");
    if nombre != ARCHIVO_MANIFIESTO {
        return Err(NO_ES.into());
    }
    if primera.header().size().map_err(|_| NO_ES.to_string())? > MAX_MANIFIESTO {
        return Err("El manifiesto de la zona es demasiado grande".into());
    }
    let mut json = Vec::new();
    primera.by_ref().take(MAX_MANIFIESTO + 1).read_to_end(&mut json).map_err(|_| NO_ES.to_string())?;
    let manifiesto = validar(serde_json::from_slice::<ZonaExportada>(&json).map_err(|_| NO_ES.to_string())?)?;

    let mut entregados = vec![false; manifiesto.mapas.len()];
    for entrada in entradas {
        let mut entrada = entrada.map_err(|_| "La zona está dañada (el tar no se puede leer entero)".to_string())?;
        let Ok(ruta) = entrada.path() else { continue };
        let ruta = ruta.to_string_lossy().replace('\\', "/");
        // Solo lo que el manifiesto nombra, y una sola vez
        let Some(i) = manifiesto.mapas.iter().position(|m| m.archivo == ruta) else { continue };
        if std::mem::replace(&mut entregados[i], true) {
            continue;
        }
        let tamano = entrada.header().size().unwrap_or(u64::MAX);
        let datos = if tamano > imagenes::MAX_BYTES {
            Err(format!("El mapa pesa más de {} MB", imagenes::MAX_BYTES / (1024 * 1024)))
        } else {
            let mut bytes = Vec::with_capacity(tamano as usize);
            entrada.by_ref().take(imagenes::MAX_BYTES + 1).read_to_end(&mut bytes).map(|_| bytes).map_err(|e| format!("No se pudo leer el mapa: {e}"))
        };
        por_mapa(i, &manifiesto.mapas[i], datos);
    }
    for (i, m) in manifiesto.mapas.iter().enumerate().filter(|(i, _)| !entregados[*i]) {
        por_mapa(i, m, Err("Falta el archivo del mapa en la zona".into()));
    }
    Ok(manifiesto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablero_general::almacen::pruebas::dir_temporal;

    fn mapa(id: u16, nombre: &str) -> Mapa {
        Mapa {
            id, id_zona: 1, nombre: nombre.into(), url_imagen_fondo: None, ancho: 200, alto: 100, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: id, compartido: false, batalla: None, mazmorra: None,
        }
    }

    fn tar_de(zona: &str, mapas: &[Mapa]) -> Vec<u8> {
        let dir = dir_temporal("zona_exportada");
        let mut v = Vec::new();
        escribir(&dir, zona, mapas, &Default::default(), &mut v).unwrap();
        v
    }

    fn a_archivo(nombre: &str, bytes: &[u8]) -> std::path::PathBuf {
        let ruta = dir_temporal(nombre).join("zona.tar");
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(&ruta, bytes).unwrap();
        ruta
    }

    /// Un tar a mano (para probar entradas que `escribir` nunca produciría).
    fn tar_a_mano(entradas: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut tar = tar::Builder::new(Vec::new());
        for (nombre, datos) in entradas {
            anadir(&mut tar, nombre, datos).unwrap();
        }
        tar.into_inner().unwrap()
    }

    fn manifiesto(archivos: &[&str]) -> Vec<u8> {
        serde_json::to_vec(&ZonaExportada {
            formato: FORMATO.into(),
            version: VERSION,
            nombre: "Zona".into(),
            mapas: archivos.iter().map(|a| MapaDeZona { archivo: (*a).into(), nombre: "M".into() }).collect(),
        })
        .unwrap()
    }

    fn recoger(ruta: &Path) -> Result<(ZonaExportada, Vec<(usize, Result<usize, String>)>), String> {
        let mut vistos = Vec::new();
        let z = recorrer(ruta, |i, _, r| vistos.push((i, r.map(|b| b.len()))))?;
        Ok((z, vistos))
    }

    #[test]
    fn el_tar_lleva_el_manifiesto_primero_y_un_webp_por_mapa_en_orden() {
        let bytes = tar_de("Mazmorra", &[mapa(1, "Entrada"), mapa(2, "Sótano")]);
        let ruta = a_archivo("zona_orden", &bytes);
        let (z, vistos) = recoger(&ruta).unwrap();
        assert_eq!((z.nombre.as_str(), z.version), ("Mazmorra", VERSION));
        assert_eq!(z.mapas.iter().map(|m| (m.archivo.as_str(), m.nombre.as_str())).collect::<Vec<_>>(), [("mapas/001.webp", "Entrada"), ("mapas/002.webp", "Sótano")]);
        assert_eq!(vistos.len(), 2);
        for (i, r) in &vistos {
            assert!(r.as_ref().is_ok_and(|n| *n > 12), "mapa {i}: {r:?}");
        }
        // Cada entrada es un .webp que trae su mapa (lo que lee `mapa_exportado::leer`)
        let mut tar = tar::Archive::new(bytes.as_slice());
        let nombres: Vec<String> = tar.entries().unwrap().map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(nombres, ["zona.json", "mapas/001.webp", "mapas/002.webp"]);
    }

    #[test]
    fn no_se_escribe_una_zona_vacia_ni_con_demasiados_mapas() {
        let dir = dir_temporal("zona_limites");
        assert!(escribir(&dir, "Z", &[], &Default::default(), Vec::new()).is_err());
        let muchos: Vec<Mapa> = (0..=MAX_MAPAS as u16).map(|i| mapa(i, "x")).collect();
        assert!(escribir(&dir, "Z", &muchos, &Default::default(), Vec::new()).is_err());
    }

    #[test]
    fn lo_que_no_es_una_zona_se_rechaza_con_su_motivo() {
        // No es un tar
        assert!(recoger(&a_archivo("zona_no_tar", b"hola, esto no es un tar")).is_err());
        // Un tar sin manifiesto primero
        let sin = tar_a_mano(&[("mapas/001.webp", vec![1, 2, 3])]);
        assert_eq!(recoger(&a_archivo("zona_sin", &sin)).unwrap_err(), NO_ES);
        // Formato ajeno, versión nueva, sin mapas, nombres raros o repetidos
        let con = |f: &dyn Fn(&mut ZonaExportada)| {
            let mut z: ZonaExportada = serde_json::from_slice(&manifiesto(&["mapas/001.webp"])).unwrap();
            f(&mut z);
            tar_a_mano(&[("zona.json", serde_json::to_vec(&z).unwrap())])
        };
        let mal: Vec<(&str, Vec<u8>)> = vec![
            ("formato", con(&|z| z.formato = "otro".into())),
            ("version", con(&|z| z.version = VERSION + 1)),
            ("vacia", con(&|z| z.mapas.clear())),
            ("ruta", con(&|z| z.mapas[0].archivo = "../fuera.webp".into())),
            ("absoluta", con(&|z| z.mapas[0].archivo = "/etc/passwd".into())),
            ("otra_extension", con(&|z| z.mapas[0].archivo = "mapas/001.png".into())),
            ("repetido", con(&|z| z.mapas.push(z.mapas[0].clone()))),
            ("muchos", con(&|z| z.mapas = (0..=MAX_MAPAS).map(|i| MapaDeZona { archivo: format!("mapas/{:03}.webp", i + 1), nombre: String::new() }).collect())),
        ];
        for (que, bytes) in mal {
            assert!(recoger(&a_archivo(&format!("zona_mal_{que}"), &bytes)).is_err(), "{que}");
        }
    }

    #[test]
    fn un_mapa_que_falta_o_sobra_se_trata_aparte_y_lo_que_no_esta_en_el_manifiesto_se_ignora() {
        let tar = tar_a_mano(&[
            ("zona.json", manifiesto(&["mapas/001.webp", "mapas/002.webp"])),
            ("mapas/001.webp", vec![9; 20]),
            ("otra/cosa.webp", vec![1; 5]),   // no está en el manifiesto: ni se mira
            ("mapas/099.webp", vec![1; 5]),   // tampoco
            ("mapas/001.webp", vec![7; 3]),   // repetido: vale solo el primero
        ]);
        let (_, vistos) = recoger(&a_archivo("zona_falta", &tar)).unwrap();
        assert_eq!(vistos, vec![(0, Ok(20)), (1, Err("Falta el archivo del mapa en la zona".into()))]);
    }

    #[test]
    fn el_manifiesto_demasiado_grande_se_rechaza_antes_de_leerlo() {
        let enorme = vec![b' '; MAX_MANIFIESTO as usize + 1];
        let tar = tar_a_mano(&[("zona.json", enorme)]);
        assert!(recoger(&a_archivo("zona_enorme", &tar)).unwrap_err().contains("demasiado grande"));
    }

    #[test]
    fn los_nombres_se_limpian() {
        let sucio = tar_a_mano(&[(
            "zona.json",
            serde_json::to_vec(&ZonaExportada {
                formato: FORMATO.into(),
                version: VERSION,
                nombre: "  Cripta\u{202E}\n  ".into(),
                mapas: vec![MapaDeZona { archivo: "mapas/001.webp".into(), nombre: "\u{0}Sala".into() }],
            })
            .unwrap(),
        )]);
        let (z, _) = recoger(&a_archivo("zona_sucia", &sucio)).unwrap();
        assert_eq!((z.nombre.as_str(), z.mapas[0].nombre.as_str()), ("Cripta", "Sala"));
    }
}
