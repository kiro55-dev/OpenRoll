// src-tauri/src/tablero_general/decoraciones.rs
//
// El BANCO DE DECORACIONES de la partida: las imágenes que el host puede poner como decorado (`mazmorra::Decorado`) en los mapas,
// con la herramienta Decorado del modo creador. Solo lo ve el host (no viaja a los jugadores: ellos reciben los decorados puestos,
// que llevan su propia ruta de imagen).
//
// Las imágenes se guardan como WebP (`imagenes::decorado_desde_bytes`; un GIF animado pasa a WebP animado). Se pueden importar
// muchas a la vez: se convierten EN PARALELO (varios hilos) fuera del candado del estado, y cada una entra en el banco en cuanto
// está lista (evento `decoracion-importada`), así el front las va enseñando según terminan.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::tablero_general::almacen::Almacen;
use crate::tablero_general::estado::{DeltaPartida, EstadoPartida};
use crate::tablero_general::imagenes::{self, ImagenDecorado};
use crate::tablero_general::jugadores::caracter_enganoso;
use crate::tablero_general::partida::{registrar, AppState};

/// Decoraciones como mucho en el banco de una partida.
pub const MAX_DECORACIONES: usize = 500;
/// Largo máximo del nombre de una decoración.
pub const MAX_NOMBRE: usize = 60;
/// Imágenes como mucho en una importación (de una vez).
pub const MAX_POR_LOTE: usize = 1000;
/// Hilos que convierten a la vez: cada imagen grande decodificada ocupa cientos de MB, así que no más de 4 aunque haya más núcleos.
const MAX_HILOS: usize = 4;

/// Una imagen del banco de decoraciones. `ancho` × `alto` es su tamaño en px (para ponerla con su proporción).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Decoracion {
    pub id: u16,
    pub nombre: String,
    pub ruta: String,
    pub ancho: u32,
    pub alto: u32,
}

/// Lo que pasa con cada archivo de una importación (el evento `decoracion-importada` y el resumen final).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ResultadoImportacion {
    /// El número que el front dio a la importación (para casar los avisos con sus casillas «Procesando…»).
    pub lote: u32,
    /// La ruta del archivo tal como llegó.
    pub archivo: String,
    /// La decoración (nueva, o la que ya había con esa misma imagen).
    pub decoracion: Option<Decoracion>,
    /// La imagen ya estaba en el banco.
    pub repetida: bool,
    pub error: Option<String>,
}

/// Un nombre de decoración limpio: sin caracteres de control ni engañosos, espacios juntos, ≤ `MAX_NOMBRE`. `None` si queda vacío.
pub fn limpiar_nombre(nombre: &str) -> Option<String> {
    let limpio: String = nombre.chars().filter(|c| !c.is_control() && !caracter_enganoso(*c)).collect();
    let limpio = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpio: String = limpio.chars().take(MAX_NOMBRE).collect();
    let limpio = limpio.trim().to_string();
    (!limpio.is_empty()).then_some(limpio)
}

/// El nombre que toma una decoración importada de un archivo: el del archivo sin la extensión.
pub fn nombre_de_archivo(ruta: &Path) -> String {
    ruta.file_stem().and_then(|s| s.to_str()).and_then(limpiar_nombre).unwrap_or_else(|| "Decoración".into())
}

/// Mete una imagen ya guardada en el banco (con el candado ya tomado). Si esa imagen ya estaba, devuelve la que había y `true`.
pub fn anadir_al_banco(est: &mut EstadoPartida, almacen: &Almacen, img: &ImagenDecorado, nombre: &str) -> Result<(Decoracion, bool), String> {
    if let Some(d) = est.decoraciones.iter().find(|d| d.ruta == img.ruta) {
        return Ok((d.clone(), true));
    }
    if est.decoraciones.len() >= MAX_DECORACIONES {
        return Err(format!("El banco de decoraciones ya tiene {MAX_DECORACIONES} imágenes"));
    }
    let id = est.decoraciones.iter().map(|d| d.id).max().unwrap_or(0).checked_add(1).ok_or("Demasiadas decoraciones")?;
    let d = Decoracion { id, nombre: limpiar_nombre(nombre).unwrap_or_else(|| "Decoración".into()), ruta: img.ruta.clone(), ancho: img.ancho, alto: img.alto };
    registrar(est, almacen, DeltaPartida::DecoracionAnadida(d.clone()));
    Ok((d, false))
}

/// Importa esos archivos al banco EN PARALELO: hasta `MAX_HILOS` hilos cogen el siguiente archivo de la lista, lo convierten (sin
/// el candado) y lo meten en el banco (con el candado, solo un momento). `avisar` recibe cada resultado en cuanto está (desde el hilo
/// que lo hizo, en el orden en que terminan). Devuelve todos los resultados en el orden de los archivos.
pub fn importar_en(state: &AppState, lote: u32, archivos: &[PathBuf], avisar: &(dyn Fn(&ResultadoImportacion) + Sync)) -> Vec<ResultadoImportacion> {
    let archivos = &archivos[..archivos.len().min(MAX_POR_LOTE)];
    let dir = state.almacen.dir();
    let siguiente = AtomicUsize::new(0);
    let hilos = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, MAX_HILOS).min(archivos.len().max(1));
    let mut resultados: Vec<(usize, ResultadoImportacion)> = std::thread::scope(|s| {
        let trabajadores: Vec<_> = (0..hilos)
            .map(|_| {
                s.spawn(|| {
                    let mut hechos = Vec::new();
                    loop {
                        let i = siguiente.fetch_add(1, Ordering::Relaxed);
                        let Some(archivo) = archivos.get(i) else { break };
                        let r = importar_uno(state, &dir, lote, archivo);
                        avisar(&r);
                        hechos.push((i, r));
                    }
                    hechos
                })
            })
            .collect();
        trabajadores.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    });
    resultados.sort_by_key(|(i, _)| *i);
    resultados.into_iter().map(|(_, r)| r).collect()
}

fn importar_uno(state: &AppState, dir: &Path, lote: u32, archivo: &Path) -> ResultadoImportacion {
    let mut r = ResultadoImportacion { lote, archivo: archivo.to_string_lossy().into_owned(), decoracion: None, repetida: false, error: None };
    // Con el banco lleno no se convierte nada (se mira otra vez al registrar)
    if state.lock().decoraciones.len() >= MAX_DECORACIONES {
        r.error = Some(format!("El banco de decoraciones ya tiene {MAX_DECORACIONES} imágenes"));
        return r;
    }
    let resultado = imagenes::importar_decorado(dir, archivo).and_then(|img| {
        let mut est = state.lock();
        anadir_al_banco(&mut est, &state.almacen, &img, &nombre_de_archivo(archivo))
    });
    match resultado {
        Ok((d, repetida)) => (r.decoracion, r.repetida) = (Some(d), repetida),
        Err(e) => r.error = Some(e),
    }
    r
}

// ------------------------------------------------------------------
// Comandos (solo el host: nada de esto está en `PETICIONES`)
// ------------------------------------------------------------------

#[tauri::command]
pub fn obtener_decoraciones(state: State<'_, AppState>) -> Vec<Decoracion> {
    state.lock().decoraciones.clone()
}

/// Importa varias imágenes al banco a la vez. Cada una avisa al terminar con el evento `decoracion-importada` (un
/// `ResultadoImportacion` con el `lote` que dio el front); al final devuelve todos los resultados.
#[tauri::command]
pub async fn importar_decoraciones(rutas: Vec<String>, lote: u32, app: AppHandle) -> Result<Vec<ResultadoImportacion>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let archivos: Vec<PathBuf> = rutas.into_iter().map(PathBuf::from).collect();
        let avisar = |r: &ResultadoImportacion| {
            let _ = app.emit("decoracion-importada", r);
        };
        importar_en(&app.state::<AppState>(), lote, &archivos, &avisar)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn renombrar_decoracion(id: u16, nombre: String, state: State<'_, AppState>) -> Result<Decoracion, String> {
    renombrar_en(&state, id, &nombre)
}

pub fn renombrar_en(state: &AppState, id: u16, nombre: &str) -> Result<Decoracion, String> {
    let nombre = limpiar_nombre(nombre).ok_or("El nombre no puede estar vacío")?;
    let mut est = state.lock();
    let d = est.decoraciones.iter().find(|d| d.id == id).cloned().ok_or("Esa decoración ya no existe")?;
    if d.nombre != nombre {
        registrar(&mut est, &state.almacen, DeltaPartida::DecoracionRenombrada { id, nombre: nombre.clone() });
    }
    Ok(Decoracion { nombre, ..d })
}

/// Quita una decoración del banco. Los decorados ya puestos con su imagen siguen (llevan su propia ruta).
#[tauri::command]
pub fn borrar_decoracion(id: u16, state: State<'_, AppState>) -> Result<(), String> {
    borrar_en(&state, id)
}

pub fn borrar_en(state: &AppState, id: u16) -> Result<(), String> {
    let mut est = state.lock();
    if est.decoraciones.iter().any(|d| d.id == id) {
        registrar(&mut est, &state.almacen, DeltaPartida::DecoracionBorrada(id));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablero_general::almacen::pruebas::dir_temporal;
    use std::sync::Mutex;

    fn estado(nombre: &str) -> (AppState, PathBuf) {
        let raiz = dir_temporal(nombre);
        std::fs::create_dir_all(&raiz).unwrap();
        let almacen = Almacen::abrir(raiz.join("partida")).unwrap();
        (AppState::nuevo(EstadoPartida::default(), almacen, raiz.clone()), raiz)
    }

    fn png(dir: &Path, nombre: &str, color: [u8; 4]) -> PathBuf {
        let ruta = dir.join(nombre);
        image::RgbaImage::from_pixel(20, 10, image::Rgba(color)).save(&ruta).unwrap();
        ruta
    }

    #[test]
    fn importa_en_paralelo_sin_repetir_y_sigue_tras_un_fallo() {
        let (state, raiz) = estado("decoraciones_paralelo");
        let origen = raiz.join("origen");
        std::fs::create_dir_all(&origen).unwrap();
        let mut archivos: Vec<PathBuf> = (0..12u8).map(|i| png(&origen, &format!("deco {i}.png"), [i * 10, 0, 0, 255])).collect();
        // Una repetida (mismo contenido que la primera) y una dañada
        archivos.push(png(&origen, "copia.png", [0, 0, 0, 255]));
        let mala = origen.join("rota.png");
        std::fs::write(&mala, b"no soy una imagen").unwrap();
        archivos.push(mala);

        let avisos = Mutex::new(Vec::new());
        let r = importar_en(&state, 7, &archivos, &|x| avisos.lock().unwrap().push(x.clone()));
        assert_eq!(r.len(), 14);
        assert_eq!(avisos.lock().unwrap().len(), 14, "un aviso por archivo");
        assert!(r.iter().all(|x| x.lote == 7));
        assert!(r[13].error.is_some(), "la dañada falla");
        assert!(r[..13].iter().all(|x| x.decoracion.is_some()), "las demás entran");
        assert_eq!(r.iter().filter(|x| x.repetida).count(), 1, "la copia reutiliza la que ya había");

        let est = state.lock();
        assert_eq!(est.decoraciones.len(), 12);
        let mut ids: Vec<u16> = est.decoraciones.iter().map(|d| d.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 12, "ids únicos");
        assert!(est.decoraciones.iter().all(|d| d.ruta.ends_with(".webp") && (d.ancho, d.alto) == (20, 10)));
        assert!(est.decoraciones.iter().any(|d| d.nombre == "deco 3"));
    }

    #[test]
    fn renombrar_y_borrar() {
        let (state, raiz) = estado("decoraciones_renombrar");
        let a = png(&raiz, "a.png", [1, 2, 3, 255]);
        let r = importar_en(&state, 1, &[a], &|_| {});
        let id = r[0].decoracion.as_ref().unwrap().id;
        assert!(renombrar_en(&state, id, "  \u{202e} ").is_err());
        assert_eq!(renombrar_en(&state, id, "  Mesa   grande ").unwrap().nombre, "Mesa grande");
        borrar_en(&state, id).unwrap();
        let est = state.lock();
        assert!(est.decoraciones.is_empty());
        assert_eq!(est.imagenes_sustituidas.len(), 1, "la imagen espera a la papelera");
    }

    #[test]
    fn los_nombres_se_limpian() {
        assert_eq!(nombre_de_archivo(Path::new("C:/x/Árbol\u{200b} viejo.png")), "Árbol viejo");
        assert_eq!(nombre_de_archivo(Path::new("C:/x/.png")), ".png");
        assert_eq!(limpiar_nombre(&"x".repeat(80)).unwrap().len(), MAX_NOMBRE);
    }
}
