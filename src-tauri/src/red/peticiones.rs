// src-tauri/src/red/peticiones.rs
//
// Lo que un jugador puede pedirle al host. Cada acción del jugador en su navegador llega como una
// `Peticion`; el host comprueba que puede hacerla (`permitida`, pura y con tests, sobre `jugadores.rs`) y la
// ejecuta con LA MISMA función del comando de Tauri que usa el host (sin duplicar reglas): se registra su
// delta como cualquier otro y `Red::tras_cambio` lo envía a todos.
//
//  * Solo existe lo que está en la lista blanca (`Peticion`): cualquier otra cosa no se decodifica.
//  * El jugador solo toca lo suyo: sus fichas (`Entidad.propietarios`) y sus instancias, y solo lleva fichas
//    a mapas compartidos. El host no pasa por aquí: sus acciones van directas a Rust y no tienen esos límites.
//  * Los archivos de una ficha son solo `.txt` dentro de `archivos/entidad_<id>/` (`adjunto_permitido_a_jugador`).
use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};


use crate::red::Red;
use crate::tablero_general::archivos;
use crate::tablero_general::cambios_entidad::{self, CambioEntidad};
use crate::tablero_general::dados::tirar_dado_de;
use crate::tablero_general::estado::EstadoPartida;
use crate::tablero_general::instancias::{self, Destino};
use crate::tablero_general::jugadores::{
    adjunto_permitido_a_jugador, cambio_permitido, controla_entidad, controla_instancia, imagen_permitida_a_jugador,
    texto_permitido_a_jugador, MAX_TEXTO_JUGADOR,
};
use crate::tablero_general::modelos::{normalizar_parametros, ArchivoAdjunto, Entidad, IdJugador, ID_HOST};
use crate::tablero_general::partida::{self, AppState};
use crate::tablero_general::recursos;
use crate::tablero_general::tablero::AvisoTablero;

/// Máximo de fichas o instancias en una sola petición (arrastrar un grupo).
const MAX_GRUPO: usize = 100;
/// Tamaño máximo de la miniatura que sube un jugador (un WebP de 128 px pesa unos KB).
const MAX_MINIATURA: usize = 256 * 1024;
const MAX_NOMBRE_ARCHIVO: usize = 80;
/// Fichas que puede tener un jugador (las que crea él; el host puede darle más).
const MAX_FICHAS_PROPIAS: usize = 20;
/// Instancias de sus fichas que puede tener un jugador a la vez (si no, podría llenar el tablero y agotar los ids).
pub const MAX_INSTANCIAS_PROPIAS: usize = 30;
/// Archivos y espacio que puede ocupar la carpeta de adjuntos de una ficha con lo que crea un jugador (si no,
/// podría llenar el disco del host creando .txt sin fin).
pub const MAX_ADJUNTOS_JUGADOR: usize = archivos::MAX_ARCHIVOS_TEXTO;
pub const MAX_BYTES_ADJUNTOS_JUGADOR: u64 = 2 * 1024 * 1024;
/// Lo mismo para las IMÁGENES que adjunta un jugador a una ficha (se cuentan aparte de los .txt): cuántas y cuánto ocupan en total
/// (ya convertidas a WebP; una subida es de ≤ 8 MiB).
pub const MAX_IMAGENES_JUGADOR: usize = 10;
pub const MAX_BYTES_IMAGENES_JUGADOR: u64 = 16 * 1024 * 1024;

/// Si en la carpeta de la ficha `id` cabe un archivo de texto más (`nuevo`) o, con `reemplaza`, ese archivo con
/// `bytes` bytes en vez de lo que tenía. Solo cuenta los .txt (las imágenes tienen su propio tope).
fn cabe_en_carpeta(state: &AppState, id: u16, reemplaza: Option<&str>, bytes: usize) -> Result<(), String> {
    let (n, ocupado) = archivos::uso_carpeta_entidad(&state.almacen.dir(), id, reemplaza, texto_permitido_a_jugador);
    if reemplaza.is_none() && n >= MAX_ADJUNTOS_JUGADOR {
        return Err(format!("Una ficha no puede tener más de {MAX_ADJUNTOS_JUGADOR} archivos"));
    }
    if ocupado + bytes as u64 > MAX_BYTES_ADJUNTOS_JUGADOR {
        return Err("Los archivos de esta ficha ocupan demasiado".into());
    }
    Ok(())
}

/// Si en la carpeta de la ficha `id` cabe una imagen más de `bytes` bytes.
fn cabe_imagen_en_carpeta(state: &AppState, id: u16, bytes: usize) -> Result<(), String> {
    let (n, ocupado) = archivos::uso_carpeta_entidad(&state.almacen.dir(), id, None, imagen_permitida_a_jugador);
    if n >= MAX_IMAGENES_JUGADOR {
        return Err(format!("Una ficha no puede tener más de {MAX_IMAGENES_JUGADOR} imágenes"));
    }
    if ocupado + bytes as u64 > MAX_BYTES_IMAGENES_JUGADOR {
        return Err("Las imágenes de esta ficha ocupan demasiado".into());
    }
    Ok(())
}

/// `archivos/entidad_<id>/<nombre>` → (id, nombre). Lo que de verdad se toca en disco (no el id de la ficha que
/// acompaña al adjunto). `permitida` ya comprobó que la ruta tiene esa forma.
fn carpeta_y_nombre(ruta: &str) -> Result<(u16, &str), String> {
    let (id, nombre) = ruta.strip_prefix("archivos/entidad_").and_then(|r| r.split_once('/')).ok_or("Ruta de archivo no válida")?;
    Ok((id.parse().map_err(|_| "Ruta de archivo no válida")?, nombre))
}

/// La lista blanca. Las variantes se llaman igual que los comandos de Tauri y los campos igual que sus
/// argumentos en JS, así el `invoke(cmd, args)` del navegador se envía tal cual: `{ cmd, ...args }`.
#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Peticion {
    /// `id_instancia`: la ficha con el foco, de la que salen las variables (`2d6 + f`). Solo vale una suya.
    TirarDado {
        comando: String,
        #[serde(default)]
        id_instancia: Option<u16>,
        /// `false` = tirada privada (solo la ven el host y él). Sin él, pública.
        #[serde(default)]
        publica: Option<bool>,
    },
    /// Sus comandos de dados anteriores (las flechas ↑ ↓ al reconectar).
    ObtenerHistorialPersonal,
    /// El conjunto de parámetros en uso entero, con sus macros generales y su código, para la plantilla que exporta: la de un jugador
    /// lleva lo mismo que la del host. Solo lee; con tope por minuto (`Red::permitir_pedir_conjunto`).
    ObtenerConjuntoActivo,
    MoverInstancia { id_instancia: u16, destino: Option<Destino> },
    MoverInstancias { ids: Vec<u16>, id_mapa: u16, dx: i32, dy: i32 },
    RotarInstancia { id_instancia: u16 },
    /// Pasa el turno de un grupo de la batalla de un mapa: solo quien controla la ficha que lo tiene.
    PasarTurno { id_mapa: u16, id_grupo: u16 },
    EspejarInstancia { id_instancia: u16 },
    /// La luz que emite una ficha suya (metros; la acota Rust a `MAX_VISION`). No es una acción visual: es un valor de la ficha.
    PonerLuz { id_instancia: u16, luz: u16 },
    /// Abre o cierra una puerta de una mazmorra: solo una que vea directamente con sus fichas.
    AlternarPuerta { id_mapa: u16, borde: crate::tablero_general::mazmorra::Borde },
    BorrarInstancia { id_instancia: u16 },
    ModificarValorActual { id_instancia: u16, id_definicion: u16, delta: i16 },
    /// Cuánto suman o restan sus botones − / + (solo de una ficha suya).
    PonerLuzFicha { id_entidad: u16, luz: u16 },
    PonerPasoValor { id_entidad: u16, id_definicion: u16, paso: u16 },
    InstanciarEntidad { id_entidad: u16, destino: Option<Destino> },
    InstanciarEntidades { ids: Vec<u16>, destino: Option<Destino> },
    ModificarEntidad { entidad: Entidad },
    GuardarMiniaturaFicha { id: u16, datos: Vec<u8> },
    IniciarBorradorEntidad { zona_id: u16, foto_url: Option<String> },
    CrearEntidad { entidad: Entidad },
    CancelarBorradorEntidad { id: u16, rutas: Vec<String> },
    LeerArchivoTexto { ruta_relativa: String },
    GuardarArchivoTexto { adjunto: ArchivoAdjunto, contenido: String },
    CrearDocumentoTexto { entidad: Entidad },
    /// Adjunta a una ficha suya una imagen que ya subió él (`SubirImagen`, `ruta` = "imagenes/…"): el host la convierte a WebP, la guarda
    /// en la carpeta de la ficha (con `nombre` como sugerencia) y suelta la subida.
    AdjuntarImagen { entidad: Entidad, ruta: String, nombre: String },
    RenombrarArchivoAdjunto { adjunto: ArchivoAdjunto, nuevo_nombre: String },
    DescartarArchivosBorrador { rutas: Vec<String> },
    AvisarTablero { aviso: AvisoTablero },
    /// Solo comprueba el código de una macro (el editor lo llama al escribir): no cambia nada.
    ValidarMacro { codigo: String },
    /// Crea o edita una macro suya (`datos.id` 0 = nueva).
    GuardarMacro { datos: crate::tablero_general::macros::DatosMacro },
    BorrarMacro { id: u16 },
    /// Asocia una macro suya a una ficha suya.
    AsociarMacro { id_macro: u16, id_entidad: u16 },
    /// Quita una macro de una ficha o instancia suya.
    DesasociarMacro { id_asociacion: u32 },
    /// Antes de ejecutar: los AREA que hay que apuntar (solo lee).
    PrepararMacro { id_asociacion: u32, id_instancia: u16 },
    /// El botón de una macro ONCLICK de una instancia suya, con el centro de cada AREA que apuntó.
    EjecutarMacro {
        id_asociacion: u32,
        id_instancia: u16,
        #[serde(default)]
        centros: Vec<crate::tablero_general::modelos::Casilla>,
    },
    /// Las macros que trae la plantilla de una ficha suya: se crean (o se reutilizan por nombre) y se asocian a ella.
    ImportarMacrosFicha { id_entidad: u16, macros: Vec<crate::tablero_general::modelos::MacroFicha> },
}

/// Lo que mandó el navegador (`{ cmd, ...args }`) como una petición de la lista blanca.
pub fn decodificar(v: Value) -> Result<Peticion, String> {
    serde_json::from_value(v).map_err(|_| "Esa acción no está permitida".to_string())
}

// ------------------------------------------------------------------
// Permisos
// ------------------------------------------------------------------

fn instancia_suya(est: &EstadoPartida, j: IdJugador, id: u16) -> Result<(), String> {
    if controla_instancia(est, j, id) { Ok(()) } else { Err("Esa ficha no es tuya".into()) }
}

fn ficha_suya(est: &EstadoPartida, j: IdJugador, id: u16) -> Result<(), String> {
    if controla_entidad(est, j, id) { Ok(()) } else { Err("Esa ficha no es tuya".into()) }
}

fn mapa_compartido(est: &EstadoPartida, id_mapa: u16) -> Result<(), String> {
    if est.mapas.iter().any(|m| m.id == id_mapa && m.compartido) {
        Ok(())
    } else {
        Err("Ese mapa no está compartido".into())
    }
}

/// El destino de una ficha: fuera del tablero, o una casilla de un mapa compartido.
fn destino_ok(est: &EstadoPartida, d: &Option<Destino>) -> Result<(), String> {
    d.as_ref().map_or(Ok(()), |d| mapa_compartido(est, d.id_mapa))
}

/// Con «negro fuera» en el mapa, un jugador solo pone sus fichas en lo descubierto de la mazmorra (`vision::en_lo_descubierto`):
/// se mira dónde quedarían de verdad (las mismas funciones que luego registran el cambio, con el encaje en el borde del mapa).
fn en_lo_descubierto(est: &EstadoPartida, deltas: Result<Vec<crate::tablero_general::estado::DeltaPartida>, String>) -> Result<(), String> {
    use crate::tablero_general::estado::DeltaPartida as D;
    for d in deltas? {
        if let D::InstanciaCreada(i) | D::InstanciaModificada(i) = &d {
            if !crate::tablero_general::vision::en_lo_descubierto(est, i) {
                return Err("Solo puedes poner tus fichas en lo que se ha descubierto de la mazmorra".into());
            }
        }
    }
    Ok(())
}

fn grupo_ok(n: usize) -> Result<(), String> {
    if n <= MAX_GRUPO { Ok(()) } else { Err("Demasiadas fichas a la vez".into()) }
}

/// Sin ids repetidos (la misma ficha 100 veces en una petición).
fn sin_repetidos(ids: &[u16]) -> Result<(), String> {
    let distintos: HashSet<&u16> = ids.iter().collect();
    if distintos.len() == ids.len() { Ok(()) } else { Err("Esa ficha va repetida".into()) }
}

/// Que con `nuevas` instancias más no pase de `MAX_INSTANCIAS_PROPIAS`. Una única que ya tiene instancia no suma.
fn caben_instancias(est: &EstadoPartida, j: IdJugador, ids_entidades: &[u16]) -> Result<(), String> {
    let actuales = est.instancias_activas.iter().filter(|i| i.base.propietarios.contains(&j)).count();
    let nuevas = ids_entidades
        .iter()
        .filter(|id| {
            let unica = est.banco_entidades.iter().any(|e| e.id == **id && e.es_unico);
            !(unica && est.instancias_activas.iter().any(|i| i.base.id == **id))
        })
        .count();
    if actuales + nuevas <= MAX_INSTANCIAS_PROPIAS {
        Ok(())
    } else {
        Err(format!("No puedes tener más de {MAX_INSTANCIAS_PROPIAS} fichas en juego"))
    }
}

/// De qué ficha es un archivo (`archivos/entidad_<id>/<nombre>`): un `.txt` o una imagen en la carpeta de una ficha
/// del jugador. Devuelve el id de la ficha.
fn archivo_de_ficha_suya(est: &EstadoPartida, j: IdJugador, ruta: &str, borradores: &HashSet<u16>) -> Result<u16, String> {
    let id = ficha_de_archivo(est, j, ruta, borradores)?;
    if !adjunto_permitido_a_jugador(ruta) {
        return Err("Solo puedes usar archivos de texto (.txt) e imágenes".into());
    }
    Ok(id)
}

/// Igual, pero solo un `.txt`: lo que se lee y se escribe como TEXTO (una imagen no se abre así).
fn texto_de_ficha_suya(est: &EstadoPartida, j: IdJugador, ruta: &str, borradores: &HashSet<u16>) -> Result<u16, String> {
    let id = ficha_de_archivo(est, j, ruta, borradores)?;
    if !texto_permitido_a_jugador(ruta) {
        return Err("Solo puedes usar archivos de texto (.txt)".into());
    }
    Ok(id)
}

/// De quién es la carpeta del archivo, sin mirar su tipo.
fn ficha_de_archivo(est: &EstadoPartida, j: IdJugador, ruta: &str, borradores: &HashSet<u16>) -> Result<u16, String> {
    let resto = ruta.strip_prefix("archivos/entidad_").ok_or("Ese archivo no es de una ficha tuya")?;
    let (id, nombre) = resto.split_once('/').ok_or("Ese archivo no es de una ficha tuya")?;
    let id: u16 = id.parse().map_err(|_| "Ese archivo no es de una ficha tuya")?;
    if nombre.is_empty() || nombre.contains(['/', '\\']) {
        return Err("Ruta de archivo no válida".into());
    }
    if !borradores.contains(&id) {
        ficha_suya(est, j, id)?;
    }
    Ok(id)
}

/// Zonas que ve un jugador: las que tienen algún mapa compartido.
fn zona_visible(est: &EstadoPartida, id_zona: u16) -> bool {
    est.mapas.iter().any(|m| m.id_zona == id_zona && m.compartido)
}

/// La zona de una ficha nueva: la pedida si el jugador la ve; si no, la primera que ve.
fn zona_para_ficha_nueva(est: &EstadoPartida, pedida: u16) -> Result<u16, String> {
    if zona_visible(est, pedida) {
        return Ok(pedida);
    }
    est.zonas.iter().map(|z| z.id).find(|z| zona_visible(est, *z)).ok_or_else(|| "El host aún no ha compartido ningún mapa".to_string())
}

fn fichas_de(est: &EstadoPartida, j: IdJugador) -> usize {
    est.banco_entidades.iter().filter(|e| e.propietarios.contains(&j)).count()
}

/// ¿Puede `jugador` hacer esto? `subidas` son las imágenes que ha subido en esta sala.
#[cfg(test)]
pub fn permitida(est: &EstadoPartida, jugador: IdJugador, p: &Peticion, subidas: &HashSet<String>) -> Result<(), String> {
    permitida_con(est, jugador, p, subidas, &HashSet::new())
}

/// Lo que el host ha quitado a los jugadores (`RestriccionJugadores`): señalar (ping y flecha) y, en el nivel más alto, también mover, girar,
/// espejar, quitar y poner fichas en el tablero (con su arrastre en vivo). Quitar la flecha que ya se dibujó y soltar un arrastre se dejan.
fn restriccion_permite(r: crate::tablero_general::jugadores::RestriccionJugadores, p: &Peticion) -> Result<(), String> {
    let visual = matches!(
        p,
        Peticion::MoverInstancia { .. }
            | Peticion::MoverInstancias { .. }
            | Peticion::RotarInstancia { .. }
            | Peticion::EspejarInstancia { .. }
            | Peticion::AlternarPuerta { .. }
            | Peticion::BorrarInstancia { .. }
            | Peticion::InstanciarEntidad { .. }
            | Peticion::InstanciarEntidades { .. }
    );
    if visual && r.impide_visual() {
        return Err("El host ha desactivado las acciones sobre el tablero".into());
    }
    if let Peticion::AvisarTablero { aviso } = p {
        let senala = matches!(aviso, AvisoTablero::Ping { .. } | AvisoTablero::Recorrido { .. });
        if (senala && r.impide_senalar()) || (matches!(aviso, AvisoTablero::Arrastre { .. }) && r.impide_visual()) {
            return Err("El host ha desactivado esa acción".into());
        }
    }
    Ok(())
}

/// Como `permitida`, y `borradores` son las fichas nuevas que tiene abiertas (su id está reservado, aún no están en el banco).
pub fn permitida_con(est: &EstadoPartida, jugador: IdJugador, p: &Peticion, subidas: &HashSet<String>, borradores: &HashSet<u16>) -> Result<(), String> {
    if jugador == ID_HOST {
        return Ok(());
    }
    restriccion_permite(est.restriccion_jugadores, p)?;
    match p {
        Peticion::TirarDado { .. } | Peticion::ObtenerHistorialPersonal | Peticion::ObtenerConjuntoActivo => Ok(()), // cualquiera tira; `tirar_dado_de` rechaza el `clean`
        // Las macros: lo mismo que comprueban sus `_en` (que lo vuelven a mirar con el estado ya bloqueado)
        Peticion::ValidarMacro { codigo } => {
            if codigo.chars().count() > crate::tablero_general::macros::sintaxis::MAX_CARACTERES { Err("La macro es demasiado larga".into()) } else { Ok(()) }
        }
        Peticion::GuardarMacro { datos } => {
            if datos.id != 0 && !est.macros.iter().any(|m| m.id == datos.id && m.autor == jugador) {
                return Err("Esa macro no es tuya".into());
            }
            // Una nueva es de uno de sus personajes: las generales (sin personaje) solo las crea el host
            if datos.id == 0 {
                match datos.id_entidad {
                    Some(e) => ficha_suya(est, jugador, e)?,
                    None => return Err("Solo el host crea macros generales: crea la tuya desde una de tus fichas".into()),
                }
            }
            if datos.codigo.chars().count() > crate::tablero_general::macros::sintaxis::MAX_CARACTERES {
                return Err("La macro es demasiado larga".into());
            }
            Ok(())
        }
        Peticion::BorrarMacro { id } => {
            if est.macros.iter().any(|m| m.id == *id && m.autor == jugador) { Ok(()) } else { Err("Esa macro no es tuya".into()) }
        }
        Peticion::AsociarMacro { id_macro, id_entidad } => {
            ficha_suya(est, jugador, *id_entidad)?;
            // Las suyas, o las generales; y una de un personaje solo a ese personaje
            let m = est.macros.iter().find(|m| m.id == *id_macro).ok_or("Esa macro no existe")?;
            if m.propietaria.is_some_and(|p| p != *id_entidad) {
                return Err("Esa macro es de otro personaje".into());
            }
            if m.autor == jugador || m.es_general() { Ok(()) } else { Err("Solo puedes asociar tus macros o las generales".into()) }
        }
        Peticion::DesasociarMacro { id_asociacion } => {
            let a = est.asociaciones_macro.iter().find(|a| a.id == *id_asociacion).ok_or("Esa macro ya no está asociada")?;
            match a.destino {
                crate::tablero_general::modelos::DestinoMacro::Ficha(id) => ficha_suya(est, jugador, id),
                crate::tablero_general::modelos::DestinoMacro::Instancia(id) => instancia_suya(est, jugador, id),
            }
        }
        Peticion::PrepararMacro { id_instancia, .. } => instancia_suya(est, jugador, *id_instancia),
        Peticion::EjecutarMacro { id_instancia, centros, .. } => {
            if centros.len() > crate::tablero_general::macros::MAX_CENTROS {
                return Err("Demasiadas áreas".into());
            }
            instancia_suya(est, jugador, *id_instancia)
        }
        Peticion::ImportarMacrosFicha { id_entidad, macros } => {
            ficha_suya(est, jugador, *id_entidad)?;
            let tope = crate::tablero_general::macros::MAX_MACROS_PLANTILLA;
            let largo = crate::tablero_general::macros::sintaxis::MAX_CARACTERES;
            if macros.len() > tope || macros.iter().any(|m| m.codigo.chars().count() > largo || m.nombre.chars().count() > 200) {
                return Err("Demasiadas macros, o demasiado largas".into());
            }
            Ok(())
        }
        Peticion::PasarTurno { id_mapa, id_grupo } => {
            mapa_compartido(est, *id_mapa)?;
            crate::tablero_general::batalla::pasar_turno_de(est, jugador, *id_mapa, *id_grupo).map(|_| ())
        }
        Peticion::MoverInstancia { id_instancia, destino } => {
            instancia_suya(est, jugador, *id_instancia)?;
            destino_ok(est, destino)?;
            en_lo_descubierto(est, instancias::mover(est, *id_instancia, *destino).map(|d| vec![d]))
        }
        Peticion::AlternarPuerta { id_mapa, borde } => {
            mapa_compartido(est, *id_mapa)?;
            let mapa = est.mapas.iter().find(|m| m.id == *id_mapa).ok_or("Ese mapa no existe")?;
            if crate::tablero_general::mazmorra::tiene_candado(mapa, *borde) {
                return Err("La puerta tiene candado".into());
            }
            if crate::tablero_general::vision::ve_puerta(mapa, &est.instancias_activas, jugador, *borde) {
                Ok(())
            } else {
                Err("Solo puedes abrir una puerta que veas con tus fichas".into())
            }
        }
        Peticion::MoverInstancias { ids, id_mapa, dx, dy } => {
            grupo_ok(ids.len())?;
            sin_repetidos(ids)?;
            mapa_compartido(est, *id_mapa)?;
            ids.iter().try_for_each(|id| instancia_suya(est, jugador, *id))?;
            en_lo_descubierto(est, instancias::mover_grupo(est, ids, *id_mapa, *dx, *dy))
        }
        Peticion::RotarInstancia { id_instancia }
        | Peticion::EspejarInstancia { id_instancia }
        | Peticion::BorrarInstancia { id_instancia }
        | Peticion::PonerLuz { id_instancia, .. }
        | Peticion::ModificarValorActual { id_instancia, .. } => instancia_suya(est, jugador, *id_instancia),
        Peticion::PonerPasoValor { id_entidad, .. } | Peticion::PonerLuzFicha { id_entidad, .. } => ficha_suya(est, jugador, *id_entidad),
        Peticion::InstanciarEntidad { id_entidad, destino } => {
            ficha_suya(est, jugador, *id_entidad)?;
            destino_ok(est, destino)?;
            caben_instancias(est, jugador, &[*id_entidad])?;
            en_lo_descubierto(est, instancias::instanciar(est, *id_entidad, *destino, false).map(|d| vec![d]))
        }
        Peticion::InstanciarEntidades { ids, destino } => {
            grupo_ok(ids.len())?;
            sin_repetidos(ids)?;
            destino_ok(est, destino)?;
            ids.iter().try_for_each(|id| ficha_suya(est, jugador, *id))?;
            caben_instancias(est, jugador, ids)?;
            let destinos = partida::destinos_de_grupo(est, ids, *destino)?;
            en_lo_descubierto(est, ids.iter().zip(destinos).map(|(id, d)| instancias::instanciar(est, *id, d, false)).collect())
        }
        Peticion::ModificarEntidad { entidad } => entidad_modificable(est, jugador, entidad, subidas),
        Peticion::IniciarBorradorEntidad { zona_id, foto_url } => {
            if borradores.len() >= crate::red::MAX_BORRADORES_POR_JUGADOR {
                return Err("Tienes demasiadas fichas nuevas abiertas".into());
            }
            if fichas_de(est, jugador) + borradores.len() >= MAX_FICHAS_PROPIAS {
                return Err("Has llegado al máximo de fichas".into());
            }
            if let Some(f) = foto_url.as_deref().filter(|f| !f.trim().is_empty()) {
                if !subidas.contains(f) {
                    return Err("Esa foto no la has subido tú".into());
                }
            }
            zona_para_ficha_nueva(est, *zona_id).map(|_| ())
        }
        Peticion::CrearEntidad { entidad } => {
            if !borradores.contains(&entidad.id) {
                return Err("Esa ficha no es una ficha nueva tuya".into());
            }
            if !zona_visible(est, entidad.zona_id) {
                return Err("Esa zona no está disponible".into());
            }
            if let Some(f) = entidad.foto_url.as_deref().filter(|f| !f.trim().is_empty()) {
                if !subidas.contains(f) {
                    return Err("Esa foto no la has subido tú".into());
                }
            }
            for a in entidad.archivos_adjuntos.iter().flatten() {
                if archivo_de_ficha_suya(est, jugador, a, borradores) != Ok(entidad.id) {
                    return Err("Solo puedes adjuntar archivos de texto (.txt) e imágenes de tu ficha".into());
                }
            }
            Ok(())
        }
        Peticion::CancelarBorradorEntidad { id, rutas } => {
            if !borradores.contains(id) {
                return Err("Esa ficha no es una ficha nueva tuya".into());
            }
            grupo_ok(rutas.len())?;
            for r in rutas {
                if !subidas.contains(r) && archivo_de_ficha_suya(est, jugador, r, borradores).is_err() {
                    return Err("Ese archivo no es tuyo".into());
                }
            }
            Ok(())
        }
        Peticion::GuardarMiniaturaFicha { id, datos } => {
            ficha_suya(est, jugador, *id)?;
            if datos.len() > MAX_MINIATURA { Err("La miniatura es demasiado grande".into()) } else { Ok(()) }
        }
        Peticion::LeerArchivoTexto { ruta_relativa } => texto_de_ficha_suya(est, jugador, ruta_relativa, borradores).map(|_| ()),
        Peticion::GuardarArchivoTexto { adjunto, contenido } => {
            if contenido.chars().count() > MAX_TEXTO_JUGADOR {
                return Err("El texto es demasiado largo".into());
            }
            texto_de_ficha_suya(est, jugador, &adjunto.ruta, borradores).map(|_| ())
        }
        Peticion::CrearDocumentoTexto { entidad } => {
            if borradores.contains(&entidad.id) { Ok(()) } else { ficha_suya(est, jugador, entidad.id) }
        }
        Peticion::AdjuntarImagen { entidad, ruta, nombre } => {
            if nombre.chars().count() > MAX_NOMBRE_ARCHIVO {
                return Err("Nombre de archivo no válido".into());
            }
            // Solo una imagen que ha subido él (nunca una ruta cualquiera del disco) y a una ficha suya
            if !ruta.starts_with("imagenes/") || !subidas.contains(ruta) {
                return Err("Esa imagen no la has subido tú".into());
            }
            if borradores.contains(&entidad.id) { Ok(()) } else { ficha_suya(est, jugador, entidad.id) }
        }
        Peticion::RenombrarArchivoAdjunto { adjunto, nuevo_nombre } => {
            if nuevo_nombre.chars().count() > MAX_NOMBRE_ARCHIVO || nuevo_nombre.contains(['/', '\\', ':']) {
                return Err("Nombre de archivo no válido".into());
            }
            archivo_de_ficha_suya(est, jugador, &adjunto.ruta, borradores).map(|_| ())
        }
        Peticion::DescartarArchivosBorrador { rutas } => {
            grupo_ok(rutas.len())?;
            // Solo lo suyo: archivos de sus fichas o imágenes que él subió (nunca borra lo que la partida usa)
            for r in rutas {
                if !subidas.contains(r) && archivo_de_ficha_suya(est, jugador, r, borradores).is_err() {
                    return Err("Ese archivo no es tuyo".into());
                }
            }
            Ok(())
        }
        Peticion::AvisarTablero { aviso } => {
            // El foco de un jugador no se comparte, pero no es un error
            if let Some(id) = aviso.id_mapa() {
                mapa_compartido(est, id)?;
            }
            // El arrastre solo puede nombrar fichas suyas (los demás verían moverse la de otro)
            match aviso {
                AvisoTablero::Arrastre { piezas, .. } => {
                    grupo_ok(piezas.len())?;
                    piezas.iter().try_for_each(|p| instancia_suya(est, jugador, p.id_instancia))
                }
                AvisoTablero::ArrastreFin { ids_instancias, .. } => {
                    grupo_ok(ids_instancias.len())?;
                    ids_instancias.iter().try_for_each(|id| instancia_suya(est, jugador, *id))
                }
                _ => Ok(()),
            }
        }
    }
}

/// Guardar su ficha: solo puede cambiar lo que `cambio_permitido` deja (no de quién es, ni su zona, ni si es
/// única); la foto, solo por una que haya subido; y los adjuntos nuevos, solo .txt de su carpeta.
fn entidad_modificable(est: &EstadoPartida, jugador: IdJugador, e: &Entidad, subidas: &HashSet<String>) -> Result<(), String> {
    ficha_suya(est, jugador, e.id)?;
    let guardada = est.banco_entidades.iter().find(|x| x.id == e.id).ok_or("La ficha ya no existe")?;
    let mut nueva = e.clone();
    normalizar_parametros(&est.definiciones_parametros, &mut nueva.parametros);
    crate::tablero_general::variables::normalizar_variables(&est.definiciones_variables, &mut nueva.variables);
    crate::tablero_general::variables::recalcular_parametros(&est.definiciones_parametros, &est.definiciones_variables, &mut nueva);
    nueva.pasos_valor = guardada.pasos_valor.clone(); // los cambia `poner_paso_valor`, no el guardado de la ficha
    let de_instancia = est.instancias_activas.iter().find(|i| i.base.id == e.id).map(|i| i.valores_actuales.clone()).unwrap_or_default();
    crate::tablero_general::instancias::normalizar_actuales(&est.definiciones_parametros, &mut nueva, &de_instancia);
    for c in cambios_entidad::entre(guardada, &nueva) {
        if !cambio_permitido(jugador, &c) {
            return Err("Eso de tu ficha solo lo puede cambiar el host".into());
        }
        match &c {
            CambioEntidad::Foto(Some(f)) if !subidas.contains(f) => {
                return Err("Esa foto no la has subido tú".into());
            }
            CambioEntidad::Adjuntos(lista) => {
                for a in lista.iter().flatten() {
                    let ya_estaba = guardada.archivos_adjuntos.iter().flatten().any(|g| g == a);
                    if !ya_estaba && archivo_de_ficha_suya(est, jugador, a, &HashSet::new()) != Ok(e.id) {
                        return Err("Solo puedes adjuntar archivos de texto (.txt) e imágenes de tu ficha".into());
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

// ------------------------------------------------------------------
// Ejecución
// ------------------------------------------------------------------

fn json<T: serde::Serialize>(r: T) -> Result<Value, String> {
    serde_json::to_value(r).map_err(|e| e.to_string())
}

/// `ejecutar_en` con el estado de la aplicación (lo que usa lib.rs).
pub fn ejecutar<R: Runtime>(app: &AppHandle<R>, red: &Red, jugador: IdJugador, p: Peticion) -> Result<Value, String> {
    ejecutar_en(&app.state::<AppState>(), red, jugador, p)
}

/// Hace lo que pide el jugador, tras comprobar que puede. Llama a la misma función `_en` que el comando de
/// Tauri, así que las reglas son una sola. Devuelve lo que contestaría el comando. Bloqueante (los comandos lo
/// son).
pub fn ejecutar_en(state: &AppState, red: &Red, jugador: IdJugador, p: Peticion) -> Result<Value, String> {
    {
        let est = state.lock(); // estado → red
        permitida_con(&est, jugador, &p, &red.subidas_de(jugador), &red.borradores_de(jugador))?;
    }
    // Solo lee su historial: nada cambia (ni hace falta avisar a nadie)
    if matches!(p, Peticion::ObtenerHistorialPersonal) {
        return json(state.almacen.leer_historial_de(jugador));
    }
    if matches!(p, Peticion::ObtenerConjuntoActivo) {
        if !red.permitir_pedir_conjunto(jugador) {
            return Err("Demasiadas peticiones del conjunto: espera un momento".into());
        }
        // Con las macros generales (con su código): la plantilla de una ficha las lleva todas, también la de un jugador
        return json(crate::tablero_general::conjuntos::conjunto_activo_en(state, true));
    }
    if let Peticion::ValidarMacro { codigo } = &p {
        return json(crate::tablero_general::macros::comprobar(codigo)?);
    }
    // Solo lee: no cambia nada ni hay que avisar a nadie
    if let Peticion::PrepararMacro { id_asociacion, id_instancia } = &p {
        return json(crate::tablero_general::macros::preparar_macro_en(state, jugador, *id_asociacion, *id_instancia)?);
    }
    // Qué tiene que volver a leer la pantalla del host: el chat, o las fichas (banco e instancias)
    let partes = if matches!(
        p,
        Peticion::GuardarMacro { .. }
            | Peticion::BorrarMacro { .. }
            | Peticion::AsociarMacro { .. }
            | Peticion::DesasociarMacro { .. }
            | Peticion::EjecutarMacro { .. }
            | Peticion::ImportarMacrosFicha { .. }
    ) {
        // Una macro puede tocar las fichas y el chat
        serde_json::json!({ "macros": true, "tiradas": true, "entidades": true })
    } else if matches!(p, Peticion::TirarDado { .. }) {
        serde_json::json!({ "tiradas": true })
    } else if matches!(p, Peticion::PasarTurno { .. } | Peticion::AlternarPuerta { .. }) {
        serde_json::json!({ "mapas": true })
    } else {
        serde_json::json!({ "entidades": true })
    };
    let resultado = match p {
        // Las variables, solo de una ficha suya (lo comprueba `tirar_dado_de`)
        Peticion::TirarDado { comando, id_instancia, publica } => json(tirar_dado_de(state, jugador, &comando, publica.unwrap_or(true), id_instancia)?),
        Peticion::ObtenerHistorialPersonal | Peticion::ObtenerConjuntoActivo | Peticion::ValidarMacro { .. } | Peticion::PrepararMacro { .. } => Err("Se contesta antes".to_string()),
        Peticion::GuardarMacro { datos } => json(crate::tablero_general::macros::guardar_macro_en(state, jugador, datos)?),
        Peticion::BorrarMacro { id } => json(crate::tablero_general::macros::borrar_macro_en(state, jugador, id)?),
        Peticion::AsociarMacro { id_macro, id_entidad } => json(crate::tablero_general::macros::asociar_macro_en(state, jugador, id_macro, id_entidad)?),
        Peticion::DesasociarMacro { id_asociacion } => json(crate::tablero_general::macros::desasociar_macro_en(state, jugador, id_asociacion)?),
        Peticion::ImportarMacrosFicha { id_entidad, macros } => {
            json(crate::tablero_general::macros::importar_macros_ficha_en(state, jugador, id_entidad, macros)?)
        }
        Peticion::EjecutarMacro { id_asociacion, id_instancia, centros } => {
            json(crate::tablero_general::macros::ejecutar_macro_en(state, jugador, id_asociacion, id_instancia, centros)?)
        }
        Peticion::MoverInstancia { id_instancia, destino } => json(partida::mover_instancia_en(id_instancia, destino, state)?),
        Peticion::MoverInstancias { ids, id_mapa, dx, dy } => json(partida::mover_instancias_en(ids, id_mapa, dx, dy, state)?),
        Peticion::RotarInstancia { id_instancia } => json(partida::rotar_instancia_en(id_instancia, state)?),
        Peticion::PasarTurno { id_mapa, id_grupo } => json(crate::tablero_general::batalla::pasar_turno_en(state, jugador, id_mapa, id_grupo)?),
        Peticion::EspejarInstancia { id_instancia } => json(partida::espejar_instancia_en(id_instancia, state)?),
        Peticion::PonerLuz { id_instancia, luz } => json(partida::poner_luz_en(id_instancia, luz, state)?),
        // El mapa que devuelve lleva la mazmorra entera: al jugador no se le contesta con él (le llega filtrado con sus cambios)
        Peticion::AlternarPuerta { id_mapa, borde } => json(partida::alternar_puerta_de_jugador_en(id_mapa, borde, state).map(|_| ())?),
        Peticion::BorrarInstancia { id_instancia } => json(partida::borrar_instancia_en(id_instancia, state)?),
        Peticion::ModificarValorActual { id_instancia, id_definicion, delta } => {
            json(partida::modificar_valor_actual_en(id_instancia, id_definicion, delta, state)?)
        }
        Peticion::PonerLuzFicha { id_entidad, luz } => json(partida::poner_luz_ficha_en(id_entidad, luz, state)?),
        Peticion::PonerPasoValor { id_entidad, id_definicion, paso } => {
            json(partida::poner_paso_valor_en(id_entidad, id_definicion, paso, state)?)
        }
        Peticion::InstanciarEntidad { id_entidad, destino } => json(partida::instanciar_entidad_en(id_entidad, destino, false, state)?),
        Peticion::InstanciarEntidades { ids, destino } => json(partida::instanciar_entidades_en(ids, destino, false, state)?),
        Peticion::ModificarEntidad { entidad } => json(partida::modificar_entidad_en(entidad, state)?),
        Peticion::GuardarMiniaturaFicha { id, datos } => json(partida::guardar_miniatura_ficha_en(id, datos, state)?),
        Peticion::LeerArchivoTexto { ruta_relativa } => json(partida::leer_archivo_texto_en(ruta_relativa, state)?),
        Peticion::GuardarArchivoTexto { adjunto, contenido } => {
            let adjunto = con_ficha_guardada(state, adjunto)?;
            let (id, nombre) = carpeta_y_nombre(&adjunto.ruta)?;
            cabe_en_carpeta(state, id, Some(nombre), contenido.len())?;
            json(partida::guardar_archivo_texto_en(adjunto, contenido, state)?)
        }
        Peticion::CrearDocumentoTexto { entidad } => {
            let entidad = ficha_guardada(state, entidad);
            cabe_en_carpeta(state, entidad.id, None, 0)?;
            json(partida::crear_documento_texto_en(entidad, state)?)
        }
        Peticion::AdjuntarImagen { entidad, ruta, nombre } => {
            let entidad = ficha_guardada(state, entidad);
            let origen = archivos::ruta_segura(&state.almacen.dir(), &ruta, &["imagenes"])?;
            let bytes = std::fs::read(origen).map_err(|_| "Esa imagen ya no está".to_string())?;
            cabe_imagen_en_carpeta(state, entidad.id, bytes.len())?;
            let (adjunto, _) = partida::adjuntar_imagen_en(entidad, &nombre, &bytes, state)?;
            // La subida ya cumplió: se suelta (y se borra del disco si ninguna ficha la usa)
            red.soltar_subida(jugador, &ruta);
            json(adjunto)
        }
        Peticion::RenombrarArchivoAdjunto { adjunto, nuevo_nombre } => {
            let adjunto = con_ficha_guardada(state, adjunto)?;
            // Si la partida ya usa el archivo, renombrar hace una COPIA: cuenta como uno más
            let copia = recursos::esta_referenciada(&state.lock(), &adjunto.ruta);
            if copia {
                let (id, _) = carpeta_y_nombre(&adjunto.ruta)?;
                let camino = archivos::ruta_segura(&state.almacen.dir(), &adjunto.ruta, &["archivos"])?;
                let tamano = std::fs::metadata(camino).map(|m| m.len() as usize).unwrap_or(0);
                if imagen_permitida_a_jugador(&adjunto.ruta) {
                    cabe_imagen_en_carpeta(state, id, tamano)?;
                } else {
                    cabe_en_carpeta(state, id, None, tamano)?;
                }
            }
            json(partida::renombrar_archivo_adjunto_en(adjunto, nuevo_nombre, state)?)
        }
        Peticion::DescartarArchivosBorrador { rutas } => json(partida::descartar_archivos_borrador_en(rutas, state)),
        Peticion::IniciarBorradorEntidad { zona_id, foto_url } => {
            let zona = zona_para_ficha_nueva(&state.lock(), zona_id)?;
            let mut borrador = partida::iniciar_borrador_entidad_en(zona, foto_url, state)?;
            if let Err(m) = red.anotar_borrador(jugador, borrador.id) {
                partida::cancelar_borrador_entidad_en(borrador.id, vec![], state);
                return Err(m);
            }
            borrador.propietarios = vec![jugador];
            json(borrador)
        }
        Peticion::CrearEntidad { mut entidad } => {
            // Lo que decide el host, no el jugador: la ficha es suya (si es única, sí lo decide él)
            entidad.propietarios = vec![jugador];
            let creada = partida::crear_entidad_en(entidad, state)?;
            red.soltar_borrador(jugador, creada.id);
            json(creada)
        }
        Peticion::CancelarBorradorEntidad { id, rutas } => {
            partida::cancelar_borrador_entidad_en(id, rutas, state);
            red.soltar_borrador(jugador, id);
            json(())
        }
        Peticion::AvisarTablero { aviso } => {
            // El foco de un jugador es suyo: no se envía a nadie (ni al host ni a los demás)
            if aviso.id_mapa().is_none() {
                return Ok(Value::Null);
            }
            {
                let est = state.lock();
                let id = aviso.id_mapa().expect("tiene mapa");
                aviso.validar(est.mapas.iter().find(|m| m.id == id).ok_or("Ese mapa no existe")?)?;
            }
            red.reenviar_aviso(jugador, &aviso);
            return Ok(Value::Null);
        }
    }?;
    // Que los jugadores tengan ya lo último ANTES de la respuesta. Normalmente `registrar` ya se lo envió y esto
    // no repite nada (solo manda lo que cambió desde lo último enviado).
    red.tras_cambio(&state.lock());
    // El host también se entera: su pantalla vuelve a leer lo que cambió
    red.emitir("partida-cambiada", partes);
    Ok(resultado)
}

/// La ficha tal como está guardada (lo que manda el navegador sobre ella no se usa: solo su id). Una ficha nueva
/// aún no está en el banco (`permitida` ya comprobó que es un borrador suyo): se usa la que manda.
fn ficha_guardada(state: &AppState, enviada: Entidad) -> Entidad {
    state.lock().banco_entidades.iter().find(|e| e.id == enviada.id).cloned().unwrap_or(enviada)
}

fn con_ficha_guardada(state: &AppState, adjunto: ArchivoAdjunto) -> Result<ArchivoAdjunto, String> {
    let entidad = ficha_guardada(state, adjunto.entidad_archivo.clone());
    Ok(ArchivoAdjunto { entidad_archivo: entidad, ..adjunto })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablero_general::modelos::*;
    use serde_json::json;

    fn ficha(id: u16, propietarios: Vec<IdJugador>) -> Entidad {
        Entidad {
            id,
            nombre: format!("F{id}"),
            tipo: TipoEntidad::Jugador,
            parametros: parametros_por_defecto()
                .iter()
                .map(|d| Parametro { id_definicion: d.id, valor: d.valor_por_defecto.clone(), publico: true })
                .collect(),
            variables: vec![], pasos_valor: vec![], cuerpo: Cuerpo::Pequenio,
            zona_id: 1,
            foto_url: Some("imagenes/vieja.png".into()),
            miniatura_url: None,
            foto_encuadre: Default::default(),
            archivos_adjuntos: vec![Some(format!("archivos/entidad_{id}/notas.txt"))],
            es_unico: false, vision: 0, plantilla_id: None, actuales: vec![], luz: 0,
            propietarios,
        }
    }

    #[test]
    fn lo_que_el_host_quita_a_los_jugadores_se_rechaza_y_al_host_no() {
        use crate::tablero_general::jugadores::RestriccionJugadores::*;
        let mut e = estado();
        let ping: Peticion = serde_json::from_value(json!({ "cmd": "avisar_tablero", "aviso": { "Ping": { "id_mapa": 1, "casilla": { "x": 1, "y": 1 } } } })).unwrap();
        let borrado: Peticion = serde_json::from_value(json!({ "cmd": "avisar_tablero", "aviso": { "RecorridoBorrado": { "id_mapa": 1 } } })).unwrap();
        let girar: Peticion = serde_json::from_value(json!({ "cmd": "rotar_instancia", "idInstancia": 1 })).unwrap();
        let dado: Peticion = serde_json::from_value(json!({ "cmd": "tirar_dado", "comando": "1d20" })).unwrap();
        for (r, ping_ok, girar_ok) in [(Ninguna, true, true), (Senalar, false, true), (Visual, false, false)] {
            e.restriccion_jugadores = r;
            assert_eq!(permitida(&e, 1, &ping, &HashSet::new()).is_ok(), ping_ok, "{r:?} ping");
            assert_eq!(permitida(&e, 1, &girar, &HashSet::new()).is_ok(), girar_ok, "{r:?} girar");
            assert!(permitida(&e, 1, &borrado, &HashSet::new()).is_ok(), "{r:?}: quitar la flecha que ya hay se deja");
            assert!(permitida(&e, 1, &dado, &HashSet::new()).is_ok(), "{r:?}: los dados no son visuales");
            assert!(permitida(&e, ID_HOST, &ping, &HashSet::new()).is_ok() && permitida(&e, ID_HOST, &girar, &HashSet::new()).is_ok(), "al host no");
        }
    }

    #[test]
    fn un_jugador_pide_el_conjunto_entero_sin_macros_y_con_tope_por_minuto() {
        use crate::tablero_general::almacen::{pruebas::dir_temporal, Almacen};
        use crate::tablero_general::estado::EstadoPartida;
        use crate::tablero_general::partida::AppState;
        let dir = dir_temporal("pide_conjunto");
        let almacen = Almacen::abrir(&dir).unwrap();
        let state = AppState::nuevo(EstadoPartida::para_partida_nueva(), almacen, dir.clone());
        let red = Red::nueva(state.estado.clone(), state.almacen.clone(), dir);
        let p: Peticion = serde_json::from_value(json!({ "cmd": "obtener_conjunto_activo", "conMacros": true })).unwrap();
        let primero = ejecutar_en(&state, &red, 1, p.clone()).unwrap();
        // Lo mismo que lleva la plantilla del host: D&D con su escala, sus .txt y sus macros generales con el código
        assert_eq!(primero["nombre"], "D&D 5e");
        assert!(primero["escala_resultado"].is_object());
        let macros = primero["macros"].as_array().unwrap();
        assert!(!macros.is_empty() && macros.iter().all(|m| !m["codigo"].as_str().unwrap().is_empty()));
        for _ in 1..6 {
            ejecutar_en(&state, &red, 1, p.clone()).unwrap();
        }
        assert!(ejecutar_en(&state, &red, 1, p.clone()).is_err(), "a la séptima en un minuto, no");
        assert!(ejecutar_en(&state, &red, 2, p).is_ok(), "el tope es por jugador");
    }

    fn instancia(id: u16, base: Entidad, id_mapa: u16) -> Instancia {
        Instancia {
            id_instancia: id, id_mapa: Some(id_mapa), base, valores_actuales: vec![],
            coordenadas: Coordenada::Casilla(Casilla { x: 1, y: 1 }),
            activo: true, rotacion: 0, espejo: false, orden: id, capa: 0, oculto: false, atenuada: false, luz: 0,
        }
    }

    fn mapa(id: u16, compartido: bool) -> Mapa {
        Mapa {
            id, id_zona: 1, nombre: id.to_string(), url_imagen_fondo: None, ancho: 1000, alto: 1000, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido, batalla: None, mazmorra: None,
        }
    }

    /// Jugador 1 con la ficha 10 (instancia 1); la 11 es del host (instancia 2) y la 12 del jugador 2.
    /// Mapa 1 compartido y mapa 2 no.
    fn estado() -> EstadoPartida {
        let mut e = EstadoPartida::default();
        e.jugadores = vec![Jugador { id: 1, nombre: "Ana".into() }, Jugador { id: 2, nombre: "Luis".into() }];
        e.mapas = vec![mapa(1, true), mapa(2, false)];
        e.banco_entidades = vec![ficha(10, vec![1]), ficha(11, vec![]), ficha(12, vec![2])];
        e.instancias_activas = vec![
            instancia(1, ficha(10, vec![1]), 1),
            instancia(2, ficha(11, vec![]), 1),
            instancia(3, ficha(12, vec![2]), 1),
        ];
        e
    }

    fn pet(v: Value) -> Peticion {
        decodificar(v).unwrap()
    }

    fn ok(est: &EstadoPartida, j: IdJugador, v: Value) -> Result<(), String> {
        permitida(est, j, &pet(v), &HashSet::new())
    }

    fn en(id_mapa: u16) -> Value {
        json!({ "id_mapa": id_mapa, "casilla": { "x": 3, "y": 4 } })
    }

    #[test]
    fn solo_existe_lo_que_esta_en_la_lista_blanca_y_con_los_nombres_del_front() {
        let p = pet(json!({ "cmd": "mover_instancia", "idInstancia": 5, "destino": en(1) }));
        assert!(matches!(p, Peticion::MoverInstancia { id_instancia: 5, destino: Some(_) }));
        assert!(matches!(pet(json!({ "cmd": "mover_instancia", "idInstancia": 5, "destino": null })), Peticion::MoverInstancia { destino: None, .. }));
        for cmd in ["limpiar_chat", "borrar_entidades", "crear_zona", "compartir_mapa", "importar_archivo", "abrir_archivo_en_sistema", "reordenar_instancias", "obtener_zonas", "inventado"] {
            assert!(decodificar(json!({ "cmd": cmd })).is_err(), "{cmd}");
        }
        assert!(decodificar(json!({ "sin": "cmd" })).is_err());
    }

    #[test]
    fn un_jugador_no_puede_repetir_fichas_ni_pasar_del_tope_de_instancias() {
        let mut e = estado();
        e.banco_entidades.push(ficha(13, vec![1]));
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidades", "ids": [10, 13], "destino": en(1) })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidades", "ids": [10, 10], "destino": en(1) })).is_err(), "repetida");
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancias", "ids": [1, 1], "idMapa": 1, "dx": 1, "dy": 0 })).is_err(), "repetida");

        // Ya tiene 1 (la instancia 1): con MAX - 1 más llega justo; una más, no
        for id in 0..(MAX_INSTANCIAS_PROPIAS as u16 - 1) {
            e.instancias_activas.push(instancia(100 + id, ficha(10, vec![1]), 1));
        }
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidad", "idEntidad": 10, "destino": en(1) })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidades", "ids": [13], "destino": null })).is_err());
        assert!(ok(&e, ID_HOST, json!({ "cmd": "instanciar_entidad", "idEntidad": 10, "destino": en(1) })).is_ok(), "el host no tiene tope");
        // Las de otro jugador no cuentan
        assert!(ok(&e, 2, json!({ "cmd": "instanciar_entidad", "idEntidad": 12, "destino": en(1) })).is_ok());
    }

    #[test]
    fn un_jugador_solo_toca_sus_instancias_y_solo_en_mapas_compartidos() {
        let e = estado();
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancia", "idInstancia": 1, "destino": en(1) })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancia", "idInstancia": 1, "destino": null })).is_ok(), "sacarla del tablero");
        for ajena in [2, 3] {
            assert!(ok(&e, 1, json!({ "cmd": "mover_instancia", "idInstancia": ajena, "destino": en(1) })).is_err(), "{ajena}");
            assert!(ok(&e, 1, json!({ "cmd": "rotar_instancia", "idInstancia": ajena })).is_err());
            assert!(ok(&e, 1, json!({ "cmd": "borrar_instancia", "idInstancia": ajena })).is_err());
            assert!(ok(&e, 1, json!({ "cmd": "modificar_valor_actual", "idInstancia": ajena, "idDefinicion": 1, "delta": -3 })).is_err());
        }
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancia", "idInstancia": 1, "destino": en(2) })).is_err(), "mapa sin compartir");
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancia", "idInstancia": 1, "destino": en(9) })).is_err(), "mapa que no existe");
        for cmd in ["rotar_instancia", "espejar_instancia", "borrar_instancia"] {
            assert!(ok(&e, 1, json!({ "cmd": cmd, "idInstancia": 1 })).is_ok(), "{cmd}");
        }
        assert!(ok(&e, 1, json!({ "cmd": "modificar_valor_actual", "idInstancia": 1, "idDefinicion": 1, "delta": -3 })).is_ok());

        // Varias a la vez: todas suyas y en un mapa compartido
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancias", "ids": [1], "idMapa": 1, "dx": 2, "dy": 0 })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancias", "ids": [1, 2], "idMapa": 1, "dx": 2, "dy": 0 })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancias", "ids": [1], "idMapa": 2, "dx": 2, "dy": 0 })).is_err());
    }

    #[test]
    fn un_jugador_pone_la_luz_de_sus_instancias_y_no_la_de_otras() {
        let e = estado(); // jugador 1: instancia 1; 2 y 3 no son suyas
        assert!(ok(&e, 1, json!({ "cmd": "poner_luz", "idInstancia": 1, "luz": 6 })).is_ok());
        for ajena in [2, 3] {
            assert!(ok(&e, 1, json!({ "cmd": "poner_luz", "idInstancia": ajena, "luz": 6 })).is_err(), "{ajena}");
        }
        assert!(ok(&e, ID_HOST, json!({ "cmd": "poner_luz", "idInstancia": 2, "luz": 3 })).is_ok(), "el host, cualquiera");
        // Un número negativo o que no cabe en u16 ni se decodifica
        assert!(decodificar(json!({ "cmd": "poner_luz", "idInstancia": 1, "luz": -1 })).is_err());
        assert!(decodificar(json!({ "cmd": "poner_luz", "idInstancia": 1, "luz": 70000 })).is_err());
    }

    #[test]
    fn un_jugador_cambia_el_paso_de_sus_fichas_y_no_el_de_las_ajenas() {
        let e = estado(); // jugador 1: ficha 10; la 11 es del host
        let paso = |id: u16| json!({ "cmd": "poner_paso_valor", "idEntidad": id, "idDefinicion": 1, "paso": 5 });
        assert!(ok(&e, 1, paso(10)).is_ok());
        assert!(ok(&e, 1, paso(11)).is_err(), "la del host no");
        assert!(ok(&e, 2, paso(10)).is_err(), "ni la de otro jugador");
        assert!(ok(&e, ID_HOST, paso(11)).is_ok());
        // Un paso negativo ni se decodifica
        assert!(decodificar(json!({ "cmd": "poner_paso_valor", "idEntidad": 10, "idDefinicion": 1, "paso": -1 })).is_err());
        // Guardar la ficha no puede cambiarlo: lo guardado manda
        let mut mia = e.banco_entidades[0].clone();
        mia.pasos_valor = vec![PasoValor { id_definicion: 1, paso: 9 }];
        assert!(ok(&e, 1, json!({ "cmd": "modificar_entidad", "entidad": serde_json::to_value(&mia).unwrap() })).is_ok());
    }

    #[test]
    fn un_jugador_no_toca_una_instancia_oculta_aunque_sea_de_su_ficha() {
        let mut e = estado();
        e.instancias_activas[0].oculto = true; // la 1, de la ficha 10 del jugador 1
        for cmd in ["rotar_instancia", "espejar_instancia", "borrar_instancia"] {
            assert!(ok(&e, 1, json!({ "cmd": cmd, "idInstancia": 1 })).is_err(), "{cmd}");
        }
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancia", "idInstancia": 1, "destino": en(1) })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "mover_instancias", "ids": [1], "idMapa": 1, "dx": 1, "dy": 0 })).is_err());
        assert!(ok(&e, ID_HOST, json!({ "cmd": "mover_instancia", "idInstancia": 1, "destino": en(1) })).is_ok());
        // `ocultar_instancia` no está en la lista blanca: un jugador no puede mostrarla ni ocultar otras
        assert!(decodificar(json!({ "cmd": "ocultar_instancia", "idInstancia": 1, "oculto": false })).is_err());
    }

    #[test]
    fn el_host_no_tiene_esos_limites() {
        let e = estado();
        for id in [1, 2, 3] {
            assert!(ok(&e, ID_HOST, json!({ "cmd": "mover_instancia", "idInstancia": id, "destino": en(2) })).is_ok());
        }
    }

    #[test]
    fn poner_fichas_en_el_tablero_solo_las_suyas_y_en_mapas_compartidos() {
        let e = estado();
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidad", "idEntidad": 10, "destino": en(1) })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidad", "idEntidad": 10, "destino": null })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidad", "idEntidad": 11, "destino": null })).is_err(), "del host");
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidad", "idEntidad": 10, "destino": en(2) })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidades", "ids": [10], "destino": en(1) })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidades", "ids": [10, 12], "destino": null })).is_err());
    }

    #[test]
    fn cualquiera_tira_dados_y_el_chat_se_limpia_solo_desde_el_host() {
        let e = estado();
        assert!(ok(&e, 2, json!({ "cmd": "tirar_dado", "comando": "2d20adv + 3" })).is_ok());
        // `limpiar_chat` no está en la lista blanca; y `clean` como tirada lo rechaza `tirar_dado_de`
        assert!(decodificar(json!({ "cmd": "limpiar_chat", "comando": "clean" })).is_err());
    }

    #[test]
    fn un_jugador_solo_abre_las_puertas_que_ve() {
        use crate::tablero_general::mazmorra::{Borde, Mazmorra, Muro};
        let muro = |x: u16, y: u16, puerta: Option<bool>| Muro {
            borde: Borde { x, y, vertical: true }, color: [0, 0, 0, 255], grosor: 3, automatico: false, puerta, sobre_muro: false, atras: false, candado: false,
        };
        let mut e = estado();
        // Las fichas están en (1, 1). Pared en x = 3 con una puerta en la fila 1, y otra pared en x = 6 con puerta en la fila 1
        let muros = (0..20)
            .map(|y| muro(3, y, (y == 1).then_some(false)))
            .chain((0..20).map(|y| muro(6, y, (y == 1).then_some(false))))
            .collect();
        e.mapas[0].mazmorra = Some(Mazmorra { muros, ..Default::default() });
        let puerta = |x: u16| json!({ "cmd": "alternar_puerta", "idMapa": 1, "borde": { "x": x, "y": 1, "vertical": true } });
        assert!(ok(&e, 1, puerta(3)).is_ok(), "la tiene delante");
        assert!(ok(&e, 1, puerta(6)).is_err(), "detrás de la otra puerta cerrada");
        assert!(ok(&e, ID_HOST, puerta(6)).is_ok(), "el host, cualquiera");
        // Con candado, un jugador no la abre aunque la tenga delante; el host sí (se lo quita)
        for w in e.mapas[0].mazmorra.as_mut().unwrap().muros.iter_mut().filter(|w| w.borde.x == 3 && w.puerta.is_some()) {
            w.candado = true;
        }
        let r = ok(&e, 1, puerta(3));
        assert!(r.unwrap_err().contains("candado"));
        assert!(ok(&e, ID_HOST, puerta(3)).is_ok());
        // Con «nada visual», tampoco
        e.restriccion_jugadores = crate::tablero_general::jugadores::RestriccionJugadores::Visual;
        assert!(ok(&e, 1, puerta(3)).is_err());
    }

    #[test]
    fn con_negro_fuera_un_jugador_solo_pone_sus_fichas_en_lo_descubierto() {
        use crate::tablero_general::mazmorra::{Mazmorra, Tramo};
        let mut e = estado();
        // Suelo OSCURO en (0..5, 0..5) (la ficha de Luis, en (1, 1) sin visión nocturna, solo ve su casilla); descubierta solo
        // la zona inicial (0..1, 0..1); la ficha de Ana está fuera del mapa ahora
        e.instancias_activas[0].coordenadas = crate::tablero_general::modelos::Coordenada::NoPuesto;
        e.mapas[0].mazmorra = Some(Mazmorra {
            suelo: (0..6).map(|y| Tramo { y, x0: 0, x1: 5, v: 1 }).collect(),
            oscuro: (0..6).map(|y| Tramo { y, x0: 0, x1: 5, v: 1 }).collect(),
            inicial: (0..2).map(|y| Tramo { y, x0: 0, x1: 1, v: 1 }).collect(),
            ocultar_fuera: true,
            ..Default::default()
        });
        let a = |x: u16, y: u16| json!({ "cmd": "mover_instancia", "idInstancia": 1, "destino": { "id_mapa": 1, "casilla": { "x": x, "y": y } } });
        assert!(ok(&e, 1, a(1, 1)).is_ok(), "zona inicial");
        assert!(ok(&e, 1, a(4, 4)).is_err(), "suelo sin descubrir");
        assert!(ok(&e, 1, a(9, 9)).is_err(), "fuera de la mazmorra");
        assert!(ok(&e, 1, json!({ "cmd": "instanciar_entidad", "idEntidad": 10, "destino": { "id_mapa": 1, "casilla": { "x": 9, "y": 9 } } })).is_err());
        assert!(ok(&e, ID_HOST, a(9, 9)).is_ok(), "el host pone donde quiera");
        // Sin «negro fuera», donde quiera
        e.mapas[0].mazmorra.as_mut().unwrap().ocultar_fuera = false;
        assert!(ok(&e, 1, a(9, 9)).is_ok());
    }

    #[test]
    fn pasar_el_turno_es_de_quien_controla_la_ficha_que_lo_tiene() {
        use crate::tablero_general::modelos::{Batalla, GrupoBatalla};
        let mut e = estado();
        // Instancias 1 (de Ana), 2 (del host) y 3 (de Luis) en el mapa 1, compartido; la 1 tiene el turno
        e.mapas[0].batalla = Some(Batalla {
            grupos: vec![GrupoBatalla { id: 1, nombre: "B".into(), miembros: vec![1, 2, 3], turno: Some(1), ronda: 1 }],
            siguiente_id: 2,
        });
        let pasar = json!({ "cmd": "pasar_turno", "idMapa": 1, "idGrupo": 1 });
        assert!(matches!(pet(pasar.clone()), Peticion::PasarTurno { id_mapa: 1, id_grupo: 1 }));
        assert!(ok(&e, 1, pasar.clone()).is_ok(), "su dueña");
        assert!(ok(&e, 2, pasar.clone()).is_err(), "otro jugador");
        assert!(ok(&e, ID_HOST, pasar.clone()).is_ok());
        // El turno es de la del host: ningún jugador lo pasa
        e.mapas[0].batalla.as_mut().unwrap().grupos[0].turno = Some(2);
        assert!(ok(&e, 1, pasar.clone()).is_err());
        // Un mapa que no está compartido no es suyo
        assert!(ok(&e, 1, json!({ "cmd": "pasar_turno", "idMapa": 2, "idGrupo": 1 })).is_err());
    }

    #[test]
    fn la_tirada_lleva_la_ficha_con_el_foco_para_sus_variables() {
        assert!(matches!(
            pet(json!({ "cmd": "tirar_dado", "comando": "2d6 + f", "idInstancia": 1 })),
            Peticion::TirarDado { id_instancia: Some(1), .. }
        ));
        // Un navegador antiguo no la manda: sin foco
        assert!(matches!(pet(json!({ "cmd": "tirar_dado", "comando": "1d6" })), Peticion::TirarDado { id_instancia: None, publica: None, .. }));
        assert!(matches!(pet(json!({ "cmd": "tirar_dado", "comando": "1d6", "publica": false })), Peticion::TirarDado { publica: Some(false), .. }));
        // El propietario cambia los valores de las variables de su ficha (el host las define)
        let mut e = estado();
        e.definiciones_variables = vec![crate::tablero_general::variables::pruebas::var(1, "Fuerza", "f", 10, 2)];
        e.ajustar_a_definiciones();
        let mut nueva = e.banco_entidades[0].clone();
        nueva.variables[0].valor = 14;
        let peticion = json!({ "cmd": "modificar_entidad", "entidad": serde_json::to_value(&nueva).unwrap() });
        assert!(ok(&e, 1, peticion.clone()).is_ok());
        assert!(ok(&e, 2, peticion).is_err(), "la de otro, no");
    }

    fn ficha_editada(f: impl FnOnce(&mut Entidad)) -> Value {
        let mut nueva = estado().banco_entidades[0].clone();
        f(&mut nueva);
        json!({ "cmd": "modificar_entidad", "entidad": serde_json::to_value(&nueva).unwrap() })
    }

    #[test]
    fn editar_su_ficha_deja_cambiar_casi_todo_incluida_si_es_unica_pero_no_de_quien_es_ni_su_zona() {
        let e = estado();
        assert!(ok(&e, 1, ficha_editada(|f| f.nombre = "Nuevo".into())).is_ok());
        assert!(ok(&e, 1, ficha_editada(|f| f.parametros[1].valor = ValorParametro::Numero(14))).is_ok());
        assert!(ok(&e, 1, ficha_editada(|f| f.cuerpo = Cuerpo::Grande(vec![2, 2]))).is_ok());
        assert!(ok(&e, 1, ficha_editada(|f| f.foto_url = None)).is_ok(), "quitar la foto");

        assert!(ok(&e, 1, ficha_editada(|f| f.zona_id = 4)).is_err());
        assert!(ok(&e, 1, ficha_editada(|f| f.es_unico = true)).is_ok(), "si es única lo decide su dueño");
        assert!(ok(&e, 1, ficha_editada(|f| f.propietarios = vec![1, 2])).is_err(), "no se la puede dar a otro");
        assert!(ok(&e, 1, ficha_editada(|f| f.propietarios = vec![])).is_err());

        // Una ficha ajena, ni abrirla
        let mut ajena = e.banco_entidades[1].clone();
        ajena.nombre = "X".into();
        assert!(ok(&e, 1, json!({ "cmd": "modificar_entidad", "entidad": serde_json::to_value(&ajena).unwrap() })).is_err());
    }

    #[test]
    fn la_foto_solo_puede_ser_una_que_haya_subido_y_los_adjuntos_nuevos_solo_txt_de_su_carpeta() {
        let e = estado();
        let nueva_foto = ficha_editada(|f| f.foto_url = Some("imagenes/otra.png".into()));
        assert!(ok(&e, 1, nueva_foto.clone()).is_err(), "una imagen que no ha subido");
        let subidas: HashSet<String> = ["imagenes/otra.png".to_string()].into();
        assert!(permitida(&e, 1, &pet(nueva_foto), &subidas).is_ok());

        let con = |ruta: &str| ficha_editada(|f| f.archivos_adjuntos.push(Some(ruta.into())));
        assert!(ok(&e, 1, con("archivos/entidad_10/nuevo.txt")).is_ok());
        assert!(ok(&e, 1, con("archivos/entidad_10/malo.pdf")).is_err(), "PDF prohibido");
        assert!(ok(&e, 1, con("archivos/entidad_10/malo.exe")).is_err());
        assert!(ok(&e, 1, con("archivos/entidad_11/ajeno.txt")).is_err(), "carpeta de otra ficha");
        assert!(ok(&e, 1, con("archivos/entidad_10/sub/dir.txt")).is_err());
        assert!(ok(&e, 1, con("../fuera.txt")).is_err());
    }

    fn adjunto(ruta: &str, id: u16) -> Value {
        json!({ "ruta": ruta, "entidad_archivo": serde_json::to_value(ficha(id, vec![])).unwrap() })
    }

    #[test]
    fn los_archivos_de_texto_son_solo_de_sus_fichas() {
        let e = estado();
        let ruta = "archivos/entidad_10/notas.txt";
        assert!(ok(&e, 1, json!({ "cmd": "leer_archivo_texto", "rutaRelativa": ruta })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "leer_archivo_texto", "rutaRelativa": "archivos/entidad_11/notas.txt" })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "leer_archivo_texto", "rutaRelativa": "imagenes/vieja.png" })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "guardar_archivo_texto", "adjunto": adjunto(ruta, 10), "contenido": "hola" })).is_ok());
        let enorme = "x".repeat(MAX_TEXTO_JUGADOR + 1);
        assert!(ok(&e, 1, json!({ "cmd": "guardar_archivo_texto", "adjunto": adjunto(ruta, 10), "contenido": enorme })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "crear_documento_texto", "entidad": serde_json::to_value(ficha(10, vec![])).unwrap() })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "crear_documento_texto", "entidad": serde_json::to_value(ficha(11, vec![])).unwrap() })).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "renombrar_archivo_adjunto", "adjunto": adjunto(ruta, 10), "nuevoNombre": "Diario" })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "renombrar_archivo_adjunto", "adjunto": adjunto(ruta, 10), "nuevoNombre": "../Diario" })).is_err());
    }

    #[test]
    fn la_carpeta_de_una_ficha_tiene_tope_de_archivos_y_de_espacio() {
        use crate::tablero_general::almacen::{pruebas::dir_temporal, Almacen};
        let raiz = dir_temporal("pet_tope_adjuntos");
        let state = AppState::nuevo(EstadoPartida::default(), Almacen::abrir(&raiz).unwrap(), raiz.clone());
        let carpeta = raiz.join("archivos/entidad_10");
        std::fs::create_dir_all(&carpeta).unwrap();
        for i in 0..MAX_ADJUNTOS_JUGADOR - 1 {
            std::fs::write(carpeta.join(format!("{i}.txt")), b"x").unwrap();
        }
        assert!(cabe_en_carpeta(&state, 10, None, 0).is_ok(), "aún cabe uno");
        std::fs::write(carpeta.join("ultimo.txt"), b"x").unwrap();
        assert!(cabe_en_carpeta(&state, 10, None, 0).is_err(), "lleno");
        assert!(cabe_en_carpeta(&state, 10, Some("ultimo.txt"), 1000).is_ok(), "sobrescribir uno que ya está sí");
        assert!(cabe_en_carpeta(&state, 10, Some("ultimo.txt"), MAX_BYTES_ADJUNTOS_JUGADOR as usize).is_err(), "pero no pasar del espacio");
        assert!(cabe_en_carpeta(&state, 11, None, 0).is_ok(), "otra ficha, otra carpeta");
        assert_eq!(carpeta_y_nombre("archivos/entidad_10/a.txt"), Ok((10, "a.txt")));
        assert!(carpeta_y_nombre("imagenes/x.png").is_err());
    }

    #[test]
    fn las_imagenes_de_una_ficha_tienen_su_propio_tope() {
        use crate::tablero_general::almacen::{pruebas::dir_temporal, Almacen};
        let raiz = dir_temporal("pet_tope_imagenes");
        let state = AppState::nuevo(EstadoPartida::default(), Almacen::abrir(&raiz).unwrap(), raiz.clone());
        let carpeta = raiz.join("archivos/entidad_10");
        std::fs::create_dir_all(&carpeta).unwrap();
        // Los textos no gastan el cupo de las imágenes ni al revés
        for i in 0..MAX_ADJUNTOS_JUGADOR {
            std::fs::write(carpeta.join(format!("{i}.txt")), b"x").unwrap();
        }
        assert!(cabe_en_carpeta(&state, 10, None, 0).is_err(), "textos llenos");
        assert!(cabe_imagen_en_carpeta(&state, 10, 1000).is_ok(), "pero las imágenes caben");
        for i in 0..MAX_IMAGENES_JUGADOR - 1 {
            std::fs::write(carpeta.join(format!("{i}.webp")), b"x").unwrap();
        }
        assert!(cabe_imagen_en_carpeta(&state, 10, 1000).is_ok(), "aún cabe una");
        std::fs::write(carpeta.join("ultima.webp"), b"x").unwrap();
        assert!(cabe_imagen_en_carpeta(&state, 10, 1000).is_err(), "llenas");
        assert!(cabe_imagen_en_carpeta(&state, 11, MAX_BYTES_IMAGENES_JUGADOR as usize + 1).is_err(), "pasa del espacio, aunque sea otra ficha");
        assert!(cabe_imagen_en_carpeta(&state, 11, MAX_BYTES_IMAGENES_JUGADOR as usize).is_ok());
    }

    #[test]
    fn un_jugador_solo_adjunta_imagenes_que_subio_el_a_una_ficha_suya() {
        let e = estado();
        let subidas: HashSet<String> = ["imagenes/mia.png".to_string()].into();
        let adjuntar = |id: u16, ruta: &str, nombre: &str| {
            pet(json!({ "cmd": "adjuntar_imagen", "entidad": serde_json::to_value(ficha(id, vec![])).unwrap(), "ruta": ruta, "nombre": nombre }))
        };
        assert!(permitida(&e, 1, &adjuntar(10, "imagenes/mia.png", "foto.png"), &subidas).is_ok());
        assert!(permitida(&e, 1, &adjuntar(11, "imagenes/mia.png", "foto.png"), &subidas).is_err(), "ficha de otro");
        assert!(permitida(&e, 1, &adjuntar(10, "imagenes/de_otro.png", "foto.png"), &subidas).is_err(), "no la subió él");
        assert!(permitida(&e, 1, &adjuntar(10, "archivos/entidad_10/notas.txt", "x.png"), &subidas).is_err(), "solo subidas, nunca archivos del disco");
        assert!(permitida(&e, 1, &adjuntar(10, "imagenes/mia.png", &"x".repeat(MAX_NOMBRE_ARCHIVO + 1)), &subidas).is_err(), "nombre largo");
        // Una imagen no se lee ni se escribe como texto, pero sí se renombra
        let leer = pet(json!({ "cmd": "leer_archivo_texto", "rutaRelativa": "archivos/entidad_10/foto.webp" }));
        assert!(permitida(&e, 1, &leer, &HashSet::new()).is_err());
        let renombrar = pet(json!({ "cmd": "renombrar_archivo_adjunto", "adjunto": adjunto("archivos/entidad_10/foto.webp", 10), "nuevoNombre": "Retrato" }));
        assert!(permitida(&e, 1, &renombrar, &HashSet::new()).is_ok());
    }

    #[test]
    fn descartar_solo_lo_suyo_y_la_miniatura_solo_de_sus_fichas() {
        let e = estado();
        let subidas: HashSet<String> = ["imagenes/mia.png".to_string()].into();
        let descartar = |rutas: Vec<&str>| pet(json!({ "cmd": "descartar_archivos_borrador", "rutas": rutas }));
        assert!(permitida(&e, 1, &descartar(vec!["imagenes/mia.png", "archivos/entidad_10/x.txt"]), &subidas).is_ok());
        assert!(permitida(&e, 1, &descartar(vec!["imagenes/de_otro.png"]), &subidas).is_err());
        assert!(permitida(&e, 1, &descartar(vec!["archivos/entidad_11/x.txt"]), &subidas).is_err());

        let mini = |id: u16, n: usize| pet(json!({ "cmd": "guardar_miniatura_ficha", "id": id, "datos": vec![0u8; n] }));
        assert!(permitida(&e, 1, &mini(10, 100), &HashSet::new()).is_ok());
        assert!(permitida(&e, 1, &mini(11, 100), &HashSet::new()).is_err());
        assert!(permitida(&e, 1, &mini(10, MAX_MINIATURA + 1), &HashSet::new()).is_err());
    }

    #[test]
    fn ping_y_recorrido_solo_en_mapas_compartidos_y_el_foco_se_acepta_sin_mas() {
        let e = estado();
        let ping = |m: u16| json!({ "cmd": "avisar_tablero", "aviso": { "Ping": { "id_mapa": m, "casilla": { "x": 1, "y": 1 } } } });
        assert!(ok(&e, 1, ping(1)).is_ok());
        assert!(ok(&e, 1, ping(2)).is_err());
        assert!(ok(&e, 1, json!({ "cmd": "avisar_tablero", "aviso": { "RecorridoBorrado": { "id_mapa": 1 } } })).is_ok());
        assert!(ok(&e, 1, json!({ "cmd": "avisar_tablero", "aviso": { "Foco": { "ids_instancias": [3] } } })).is_ok());
    }

    #[test]
    fn el_arrastre_en_vivo_solo_nombra_fichas_suyas_en_un_mapa_compartido() {
        let e = estado();
        let arrastre = |mapa: u16, ids: &[u16]| {
            let piezas: Vec<Value> = ids.iter().map(|id| json!({ "id_instancia": id, "casilla": { "x": 1, "y": 1 } })).collect();
            json!({ "cmd": "avisar_tablero", "aviso": { "Arrastre": { "id_mapa": mapa, "piezas": piezas } } })
        };
        let fin = |mapa: u16, ids: &[u16]| json!({ "cmd": "avisar_tablero", "aviso": { "ArrastreFin": { "id_mapa": mapa, "ids_instancias": ids } } });
        assert!(ok(&e, 1, arrastre(1, &[1])).is_ok());
        assert!(ok(&e, 1, arrastre(1, &[1, 2])).is_err(), "la 2 es del host");
        assert!(ok(&e, 1, arrastre(1, &[3])).is_err(), "la 3 es de otro jugador");
        assert!(ok(&e, 1, arrastre(2, &[1])).is_err(), "mapa sin compartir");
        assert!(ok(&e, 1, fin(1, &[1])).is_ok());
        assert!(ok(&e, 1, fin(1, &[2])).is_err());
        assert!(ok(&e, ID_HOST, arrastre(2, &[1, 2, 3])).is_ok(), "el host no tiene esos límites");
    }

    #[test]
    fn una_ficha_nueva_solo_con_borrador_propio_en_una_zona_que_ve_y_con_topes() {
        let mut e = estado();
        let (subidas, ninguno) = (HashSet::from(["imagenes/mia.png".to_string()]), HashSet::new());
        let suyos = HashSet::from([50u16]);
        let con = |e: &EstadoPartida, v: Value, b: &HashSet<u16>| permitida_con(e, 1, &pet(v), &subidas, b);
        let iniciar = |foto: Value| json!({ "cmd": "iniciar_borrador_entidad", "zonaId": 1, "fotoUrl": foto });

        // Empezar: con un mapa compartido en la zona sí; la foto solo si la subió él
        assert!(con(&e, iniciar(Value::Null), &ninguno).is_ok());
        assert!(con(&e, iniciar(json!("imagenes/mia.png")), &ninguno).is_ok());
        assert!(con(&e, iniciar(json!("imagenes/de_otro.png")), &ninguno).is_err());
        // Tope de borradores abiertos
        assert!(con(&e, iniciar(Value::Null), &HashSet::from([1, 2, 3])).is_err());
        // Tope de fichas propias
        for id in 100..(100 + MAX_FICHAS_PROPIAS as u16) {
            e.banco_entidades.push(ficha(id, vec![1]));
        }
        assert!(con(&e, iniciar(Value::Null), &ninguno).is_err());
        e.banco_entidades.truncate(3);

        // Guardar: solo un borrador suyo, en una zona que ve, con .txt de su carpeta
        let mut nueva = ficha(50, vec![]);
        nueva.foto_url = None;
        nueva.archivos_adjuntos = vec![Some("archivos/entidad_50/a.txt".into())];
        let crear = |n: &Entidad| json!({ "cmd": "crear_entidad", "entidad": serde_json::to_value(n).unwrap() });
        assert!(con(&e, crear(&nueva), &suyos).is_ok());
        assert!(con(&e, crear(&nueva), &ninguno).is_err(), "no es un borrador suyo");
        let mut otra_zona = nueva.clone();
        otra_zona.zona_id = 9;
        assert!(con(&e, crear(&otra_zona), &suyos).is_err());
        let mut pdf = nueva.clone();
        pdf.archivos_adjuntos = vec![Some("archivos/entidad_50/a.pdf".into())];
        assert!(con(&e, crear(&pdf), &suyos).is_err());
        let mut ajeno = nueva.clone();
        ajeno.archivos_adjuntos = vec![Some("archivos/entidad_11/a.txt".into())];
        assert!(con(&e, crear(&ajeno), &suyos).is_err());
        let mut foto = nueva.clone();
        foto.foto_url = Some("imagenes/de_otro.png".into());
        assert!(con(&e, crear(&foto), &suyos).is_err());

        // Los .txt del borrador valen mientras es un borrador, y cancelarlo
        let leer = json!({ "cmd": "leer_archivo_texto", "rutaRelativa": "archivos/entidad_50/a.txt" });
        assert!(con(&e, leer.clone(), &suyos).is_ok());
        assert!(con(&e, leer, &ninguno).is_err());
        let cancelar = |id: u16| json!({ "cmd": "cancelar_borrador_entidad", "id": id, "rutas": ["imagenes/mia.png", "archivos/entidad_50/a.txt"] });
        assert!(con(&e, cancelar(50), &suyos).is_ok());
        assert!(con(&e, cancelar(51), &suyos).is_err());
        // Un mapa sin compartir no abre ninguna zona
        e.mapas.iter_mut().for_each(|m| m.compartido = false);
        assert!(con(&e, iniciar(Value::Null), &ninguno).is_err());
    }
}
