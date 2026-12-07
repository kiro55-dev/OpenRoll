// src-tauri/src/tablero_general/partida.rs
//
// Comandos de Tauri y estado compartido. La lógica de estado/deltas está en `estado.rs`
// y el acceso a disco en `almacen.rs`.
use std::collections::HashSet;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::red::{self, Red};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::tablero_general::almacen::{bloquear, Almacen};
use crate::tablero_general::archivos;
use crate::tablero_general::cambios_entidad;
use crate::tablero_general::estado::{self, DeltaPartida, EstadoPartida};
use crate::tablero_general::imagenes;
use crate::tablero_general::instancias;
use crate::tablero_general::jugadores;
use crate::tablero_general::mazmorra::{self, Borde, EdicionMazmorra};
use crate::tablero_general::miniaturas::{self, Tipo};
use crate::tablero_general::modelos::*;
use crate::tablero_general::papelera;
use crate::tablero_general::partidas;
use crate::tablero_general::recursos;
use crate::tablero_general::tablero::{self, AvisoTablero, Rejilla};
use crate::tablero_general::variables::{self, normalizar_variables};
use crate::tablero_general::visibilidad;
use crate::tablero_general::macros;
use crate::tablero_general::mapa_exportado;
use crate::tablero_general::zona_exportada;

pub struct AppState {
    /// En `Arc` para que el servidor de la sala (red/) también pueda leer y registrar cambios.
    pub estado: Arc<Mutex<EstadoPartida>>,
    pub almacen: Arc<Almacen>,
    /// Ids reservados por fichas NUEVAS que se están editando y todavía no están en el banco.
    /// Orden de bloqueo: siempre `estado` primero y `borradores` (o la red) después.
    borradores: Mutex<HashSet<u16>>,
    /// Carpeta de datos de la app: las partidas están en `<raiz>/partidas/`.
    pub raiz: PathBuf,
    /// La sala de la partida abierta (ver red/).
    pub red: Arc<Red>,
}

impl AppState {
    pub fn nuevo(estado: EstadoPartida, almacen: Almacen, raiz: PathBuf) -> Self {
        let estado = Arc::new(Mutex::new(estado));
        let almacen = Arc::new(almacen);
        let red = Arc::new(Red::nueva(estado.clone(), almacen.clone(), raiz.clone()));
        Self { estado, almacen, borradores: Mutex::new(HashSet::new()), raiz, red }
    }

    pub fn lock(&self) -> MutexGuard<'_, EstadoPartida> {
        bloquear(&self.estado)
    }

    pub(crate) fn reservas(&self) -> MutexGuard<'_, HashSet<u16>> {
        bloquear(&self.borradores)
    }
}

// ========================================================
// DESPACHO DE CAMBIOS
// ========================================================

/// Registra un delta con el lock YA cogido (para comandos que leen y escriben a la vez).
///
/// Si el cambio puede dejar sin uso imágenes o archivos (borrar un mapa o una ficha, cambiar una
/// foto, quitar un adjunto...), se comparan las referencias de antes y de después y se borra lo que
/// sobra, pero solo cuando el delta ya está escrito en el log: si algo falla, el cambio no se da
/// por hecho y no se borra nada.
///
/// Con la sala abierta, cada jugador conectado recibe lo que cambió en SU vista (red::tras_cambio), todavía
/// bajo el mismo lock: el orden de lo que reciben es el del log.
pub(crate) fn registrar(est: &mut EstadoPartida, almacen: &Almacen, delta: DeltaPartida) {
    let antes = recursos::afecta_a_recursos(&delta).then(|| recursos::referencias(est));
    // Quién tenía el turno, para lanzar las macros ONTURN de quien lo recibe (aquí y no en `aplicar_delta`, que se repite al cargar)
    let turnos = macros::vigilar_turnos(est).then(|| macros::turnos(est));
    // Si puede cambiar lo que ven las fichas de los jugadores (mazmorras): se recalcula y se registra lo que descubren
    let vision = crate::tablero_general::vision::afecta(&delta);

    match est.registrar(almacen, delta) {
        Ok(()) => {
            if let Some(antes) = antes {
                let liberadas = recursos::liberar(&almacen.dir(), &antes, &recursos::referencias(est));
                if !liberadas.is_empty() {
                    eprintln!("[recursos] liberados: {liberadas:?}");
                }
            }
            if let Some(turnos) = turnos {
                macros::tras_cambio_de_turno(est, almacen, &turnos);
            }
            if vision {
                crate::tablero_general::vision::recalcular_todo(est);
                for (id_mapa, cambios) in crate::tablero_general::vision::descubierto(est) {
                    registrar(est, almacen, DeltaPartida::MazmorraCambiada { id_mapa, cambios });
                }
            }
        }
        Err(e) => eprintln!("[partida] {e}"),
    }
    red::tras_cambio(est);
}

/// Punto de entrada para cualquier cambio: lo aplica en RAM y lo añade al log, en ese orden
/// y bajo el mismo lock, así el orden del log siempre coincide con el del estado.
pub fn procesar_delta(state: &AppState, delta: DeltaPartida) {
    let mut est = state.lock();
    registrar(&mut est, &state.almacen, delta);
}

// Función específica para registrar tiradas (llamada por dados.rs).
// Recibe el desglose y el total por separado: releer el total de un texto con `parse().unwrap_or(0)`
// guardaba un 0 silencioso cuando el número no cabía.
// `jugador` es quien tiró (`ID_HOST` o un jugador de la sala): su nombre se guarda en la tirada para el chat.
// `valoracion`: el resultado de una comparación (`1d100 <= acro`) con el nombre que le da la escala del conjunto; `None` en una tirada normal.
pub fn registrar_tirada(state: &AppState, jugador: IdJugador, desglose: &str, total: i32, publica: bool, valoracion: Option<&crate::tablero_general::escalas::Valoracion>) {
    let mut est = state.lock();
    registrar_tirada_en(&mut est, &state.almacen, jugador, desglose, total, publica, valoracion, false);
}

/// Como `registrar_tirada`, con el estado ya bloqueado (para quien registra más cosas en el mismo paso).
pub(crate) fn registrar_tirada_en(est: &mut EstadoPartida, almacen: &Almacen, jugador: IdJugador, desglose: &str, total: i32, publica: bool, valoracion: Option<&crate::tablero_general::escalas::Valoracion>, informativa: bool) {
    let autor = est.jugadores.iter().find(|j| j.id == jugador).map(|j| j.nombre.clone()).unwrap_or_default();
    let tirada = Tiradas {
        total,
        comando: desglose.to_string(),
        hora: chrono::Local::now().format("%H:%M").to_string(),
        jugador,
        autor,
        publica,
        veredicto: valoracion.map(|v| v.nombre.clone()).unwrap_or_default(),
        acierta: valoracion.map(|v| v.acierta),
        especial: valoracion.is_some_and(|v| v.especial),
        informativa,
    };

    registrar(est, almacen, DeltaPartida::TiradaRealizada(tirada));
}

// Historial personal de comandos (dados.rs)
pub fn registrar_comando_personal(state: &AppState, comando: &str) {
    state.almacen.anadir_historial(comando);
}

// ========================================================
// GUARDADO
// ========================================================

/// Vuelca la RAM a partida.json (atómico) y vacía el log. Mantiene el lock durante la
/// operación a propósito: si se soltara antes de vaciar el log, un delta llegado entre
/// medias se perdería.
pub fn compactar_partida(state: &AppState) {
    let est = state.lock();
    if let Err(e) = estado::compactar(&state.almacen, &est) {
        eprintln!("[partida] {e}");
    }
}

// BUCLE DE AUTOGUARDADO CADA 10 MINUTOS
pub fn iniciar_autoguardado(app_handle: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut intervalo = tokio::time::interval(std::time::Duration::from_secs(600));
        intervalo.tick().await; // el primer tick es inmediato: lo descartamos

        loop {
            intervalo.tick().await;
            if let Some(state) = app_handle.try_state::<AppState>() {
                compactar_partida(&state);
            }
        }
    });
}

// ========================================================
// PARTIDAS (una carpeta cada una)
// ========================================================

/// Nombre de la partida abierta: la última parte de la ruta de su carpeta.
fn nombre_partida_actual(state: &AppState) -> String {
    state
        .almacen
        .dir()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Guarda la partida abierta y pasa a la otra. Con el lock del estado cogido todo el tiempo (igual
/// que `compactar_partida`): ningún comando puede cambiar nada a mitad, y el log nunca recibe un
/// delta de una partida en la carpeta de otra. Si algo falla, la partida abierta sigue como estaba.
fn cambiar_de_partida(state: &AppState, nombre: &str) -> Result<(), String> {
    let mut est = state.lock();
    cambiar_con_lock(state, &mut est, nombre, true)
}

/// El cuerpo de `cambiar_de_partida` con el lock del estado ya cogido por quien llama. `guardar_antes = false` solo cuando
/// la que se deja se va a borrar (no tiene sentido guardarla).
fn cambiar_con_lock(state: &AppState, est: &mut EstadoPartida, nombre: &str, guardar_antes: bool) -> Result<(), String> {
    let reservas = state.reservas();
    // Orden de bloqueo: `estado` y luego `borradores`. Una ficha nueva abierta tiene su id reservado
    // en ESTA partida y su carpeta de archivos en ella: no puede acompañarnos a la otra.
    if !reservas.is_empty() {
        return Err("Cierra la ficha que tienes abierta antes de cambiar de partida".into());
    }
    // Los jugadores conectados están en ESTA partida (cada partida es un mundo aparte, con su sala)
    if state.red.esta_abierta() {
        return Err("Cierra la sala antes de cambiar de partida".into());
    }

    // `buscar` solo devuelve carpetas que existen, así que el nombre nunca sale de `partidas/`
    let nombre = partidas::buscar(&state.raiz, nombre).ok_or("Esa partida no existe")?;
    let anterior = state.almacen.dir();
    let nueva = partidas::ruta_partida(&state.raiz, &nombre);
    if nueva == anterior {
        return Ok(());
    }

    // 1. Se guarda la que se deja (snapshot atómico + log vacío) ANTES de tocar nada. Se sale de ella
    //    de forma normal, así que su papelera se vacía (si no, sus archivos se quedarían para siempre).
    if guardar_antes {
        vaciar_papelera(est, &state.almacen);
        estado::compactar(&state.almacen, est).map_err(|e| format!("No se pudo guardar la partida actual: {e}"))?;
    }

    // 2. Se abre la nueva; si no se puede leer, se vuelve a la anterior (intacta en memoria)
    state.almacen.cambiar_dir(&nueva).map_err(|e| format!("No se pudo abrir la partida: {e}"))?;
    match estado::cargar(&state.almacen) {
        Ok((mut nuevo, informe)) => {
            eprintln!("[partida] abierta «{nombre}» · {informe:?}");
            migrar_fondos_antiguos(&mut nuevo, &state.almacen);
            corregir_tamanos_mapas(&mut nuevo, &state.almacen);
            if informe.conviene_compactar() {
                if let Err(e) = estado::compactar(&state.almacen, &nuevo) {
                    eprintln!("[partida] {e}");
                }
            }
            *est = nuevo;
            partidas::guardar_ultima(&state.raiz, &nombre);
            Ok(())
        }
        Err(e) => {
            if let Err(e2) = state.almacen.cambiar_dir(&anterior) {
                eprintln!("[partida] no se pudo volver a la partida anterior: {e2}");
            }
            Err(e)
        }
    }
}

/// Borra una partida para siempre, la abierta incluida. Con el lock del estado cogido todo el rato, para que nadie cambie
/// de partida (ni abra la que se va a borrar) a mitad.
///  * Otra partida distinta de la abierta: se borra su carpeta y ya (no la usa ningún jugador ni la sala, así que se puede
///    con la sala abierta).
///  * La abierta: primero se pasa a otra (la primera de las demás, por orden alfabético; si no hay ninguna, se crea una
///    nueva vacía llamada «Partida 1»), SIN guardar la que se deja, y solo si eso salió bien se borra su carpeta. Se
///    rechaza con la sala abierta (sus jugadores están en esta partida) o con una ficha nueva abierta, igual que al
///    cambiar de partida. Si algo falla, no se borra nada.
fn borrar_partida_en(state: &AppState, nombre: &str) -> Result<(), String> {
    let mut est = state.lock();
    let nombre = partidas::buscar(&state.raiz, nombre).ok_or("Esa partida no existe")?;
    if partidas::ruta_partida(&state.raiz, &nombre) == state.almacen.dir() {
        let otra = partidas::listar(&state.raiz).into_iter().find(|n| *n != nombre);
        let destino = match otra {
            Some(n) => n,
            // Era la única: se deja una vacía para no quedarse sin partida (el nombre del que se va ya no importa)
            None => {
                let nueva = if nombre.eq_ignore_ascii_case(partidas::PRIMERA) { "Partida nueva" } else { partidas::PRIMERA };
                partidas::crear(&state.raiz, nueva)?
            }
        };
        let creada = otra_es_nueva(&state.raiz, &destino, &nombre);
        if let Err(e) = cambiar_con_lock(state, &mut est, &destino, false) {
            // No se pudo pasar a otra: la abierta sigue como estaba y se deshace lo que se creó para esto
            if creada {
                let _ = partidas::borrar(&state.raiz, &destino);
            }
            return Err(e);
        }
    }
    partidas::borrar(&state.raiz, &nombre)?;
    eprintln!("[partida] borrada «{nombre}»");
    Ok(())
}

/// ¿`destino` se acaba de crear solo para sustituir a `borrada` (no había otra partida)? Es cierto si no era una de las que
/// ya había: la lista solo tiene `borrada` y `destino`.
fn otra_es_nueva(raiz: &std::path::Path, destino: &str, borrada: &str) -> bool {
    let nombres = partidas::listar(raiz);
    nombres.len() == 2 && nombres.iter().any(|n| n == destino) && nombres.iter().any(|n| n == borrada) && destino != borrada && {
        // Una partida recién creada solo tiene la carpeta de imágenes: aún no tiene partida.json
        !partidas::ruta_partida(raiz, destino).join("partida.json").exists()
    }
}

/// Cambia el nombre de una partida (el de su carpeta). Con el lock del estado cogido todo el rato, para que nadie cambie
/// de partida a mitad.
///  * Otra distinta de la abierta: se renombra su carpeta y ya (no la usa nadie; vale con la sala abierta).
///  * La abierta: se rechaza con la sala abierta (la sala guarda la ruta de la carpeta y `sala.json` vive dentro) o con una
///    ficha nueva abierta (su carpeta de archivos cuelga de esta partida), como al cambiar de partida. Si no: se guarda, se
///    sueltan los archivos abiertos del `Almacen`, se renombra la carpeta y se apunta el `Almacen` a la nueva. Si el
///    renombrado falla, el `Almacen` sigue en la carpeta de antes y no se pierde nada.
/// Lo de dentro no cambia: el juego guarda rutas relativas.
fn renombrar_partida_en(state: &AppState, nombre: &str, nuevo: &str) -> Result<(), String> {
    let est = state.lock();
    let reservas = state.reservas();
    let Some((viejo, nuevo)) = partidas::plan_renombrado(&state.raiz, nombre, nuevo)? else {
        return Ok(()); // el mismo nombre
    };
    let ruta_vieja = partidas::ruta_partida(&state.raiz, &viejo);
    if ruta_vieja != state.almacen.dir() {
        partidas::renombrar(&state.raiz, &viejo, &nuevo)?;
        return Ok(());
    }
    if !reservas.is_empty() {
        return Err("Cierra la ficha que tienes abierta antes de renombrar la partida".into());
    }
    if state.red.esta_abierta() {
        return Err("Cierra la sala antes de renombrar la partida abierta".into());
    }
    estado::compactar(&state.almacen, &est).map_err(|e| format!("No se pudo guardar la partida antes de renombrarla: {e}"))?;
    state.almacen.soltar_archivos();
    match partidas::renombrar(&state.raiz, &viejo, &nuevo) {
        Ok(definitivo) => {
            state.almacen.cambiar_dir(partidas::ruta_partida(&state.raiz, &definitivo)).map_err(|e| format!("No se pudo abrir la partida renombrada: {e}"))?;
            partidas::guardar_ultima(&state.raiz, &definitivo);
            eprintln!("[partida] «{viejo}» ahora se llama «{definitivo}»");
            Ok(())
        }
        Err(e) => {
            let _ = state.almacen.cambiar_dir(ruta_vieja); // sigue donde estaba
            Err(e)
        }
    }
}

#[derive(Serialize)]
pub struct InfoPartidas {
    pub actual: String,
    pub partidas: Vec<String>,
}

#[tauri::command]
pub fn obtener_partidas(state: State<'_, AppState>) -> InfoPartidas {
    InfoPartidas { actual: nombre_partida_actual(&state), partidas: partidas::listar(&state.raiz) }
}

/// Guarda la partida abierta y abre otra.
#[tauri::command]
pub async fn abrir_partida(nombre: String, state: State<'_, AppState>) -> Result<(), String> {
    cambiar_de_partida(&state, &nombre)
}

/// Cambia el nombre de una partida (la ventana de partidas).
#[tauri::command]
pub async fn renombrar_partida(nombre: String, nuevo: String, state: State<'_, AppState>) -> Result<(), String> {
    renombrar_partida_en(&state, &nombre, &nuevo)
}

/// Borra PARA SIEMPRE una partida, la abierta incluida (la ventana pide confirmación antes).
#[tauri::command]
pub async fn borrar_partida(nombre: String, state: State<'_, AppState>) -> Result<(), String> {
    borrar_partida_en(&state, &nombre)
}

/// Crea una partida vacía (con los parámetros de serie) y pasa a ella, guardando antes la actual.
#[tauri::command]
pub async fn crear_partida(nombre: String, state: State<'_, AppState>) -> Result<(), String> {
    let nombre = partidas::crear(&state.raiz, &nombre)?;
    cambiar_de_partida(&state, &nombre)
}

// Comando opcional por si se implementa botón de guardar partida
#[tauri::command]
pub async fn _guardar_partida(state: State<'_, AppState>) -> Result<(), String> {
    compactar_partida(&state);
    Ok(())
}

// ========================================================
// COMANDOS DE LECTURA (leen de RAM)
// ========================================================

#[tauri::command]
pub fn obtener_historial_tiradas(state: State<'_, AppState>) -> Vec<Tiradas> {
    state.lock().historial_tiradas.clone()
}

#[tauri::command]
pub fn obtener_definiciones_parametros(state: State<'_, AppState>) -> Vec<DefinicionParametro> {
    state.lock().definiciones_parametros.clone()
}

const MAX_PARAMETROS: usize = 40;

/// Comprueba una definición NUEVA contra las que ya existen.
pub(crate) fn validar_definicion(existentes: &[DefinicionParametro], d: &DefinicionParametro) -> Result<(), String> {
    let clave = d.clave.trim();
    if clave.is_empty() {
        return Err("El parámetro necesita un nombre".into());
    }
    if clave.chars().count() > 30 {
        return Err("El nombre del parámetro no puede pasar de 30 caracteres".into());
    }
    // En el chat se escribe `@nombre` y el nombre llega hasta el siguiente operador: no puede llevar ninguno
    if clave.contains(['+', '-', '*', '<', '>', '=']) || clave.split_whitespace().any(|p| p.eq_ignore_ascii_case("vs")) {
        return Err("El nombre del parámetro no puede llevar + - * < > = ni la palabra «vs» (se usan en las tiradas)".into());
    }
    if existentes.iter().any(|e| e.clave.trim().to_lowercase() == clave.to_lowercase()) {
        return Err(format!("Ya existe un parámetro llamado «{clave}»"));
    }
    if existentes.len() >= MAX_PARAMETROS {
        return Err(format!("No puede haber más de {MAX_PARAMETROS} parámetros"));
    }
    if d.tiene_maximo && !matches!(d.valor_por_defecto, ValorParametro::Numero(_)) {
        return Err("Solo un número puede tener máximo".into());
    }
    if matches!(d.valor_por_defecto, ValorParametro::Numero(n) if n < 0) {
        return Err("El valor por defecto no puede ser negativo".into());
    }
    if d.unidad.as_deref().is_some_and(|u| u.chars().count() > 8) {
        return Err("La unidad no puede pasar de 8 caracteres".into());
    }
    if let Some(Forma::Rombo(c) | Forma::Circulo(c) | Forma::Cuadrado(c) | Forma::BarraVida(c) | Forma::Resumen(c)) =
        &d.representar_mapa
    {
        if c.len() != 4 {
            return Err("El color de la forma no es válido".into());
        }
        if !matches!(d.valor_por_defecto, ValorParametro::Numero(_)) {
            return Err("Solo un número puede dibujarse en el tablero".into());
        }
    }
    if matches!(d.representar_mapa, Some(Forma::Resumen(_))) && !d.tiene_maximo {
        return Err("El resumen «actual/máx» solo vale para parámetros con máximo".into());
    }
    if d.atenuar_si_negativo && !d.tiene_maximo {
        return Err("Atenuar la ficha solo vale para parámetros con máximo".into());
    }
    Ok(())
}

/// Crea un parámetro común a todas las fichas (el id lo pone Rust). Cada ficha lo recibe con su valor por defecto.
#[tauri::command]
pub fn crear_definicion_parametro(
    definicion: DefinicionParametro,
    state: State<'_, AppState>,
) -> Result<DefinicionParametro, String> {
    let mut est = state.lock();
    validar_definicion(&est.definiciones_parametros, &definicion)?;
    variables::validar_parametro_calculado(&definicion, &est.definiciones_variables)?;

    // Un id nunca usado por ninguna definición actual (los de las borradas ya no están en ninguna ficha)
    let id = est.definiciones_parametros.iter().map(|d| d.id).max().unwrap_or(0) + 1;
    let nueva = DefinicionParametro {
        id,
        clave: definicion.clave.trim().to_string(),
        unidad: definicion.unidad.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()),
        ..definicion
    };
    registrar(&mut est, &state.almacen, DeltaPartida::ParametroCreado(nueva.clone()));
    Ok(nueva)
}

/// Cambia la configuración de un parámetro (nombre, máximo, unidad, forma, visibilidad, valor por
/// defecto). El tipo no se puede cambiar: los valores que ya tienen las fichas dejarían de valer.
#[tauri::command]
pub fn modificar_definicion_parametro(
    definicion: DefinicionParametro,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut est = state.lock();
    let actual = est
        .definiciones_parametros
        .iter()
        .find(|d| d.id == definicion.id)
        .ok_or("El parámetro ya no existe")?;
    if !actual.valor_por_defecto.mismo_tipo(&definicion.valor_por_defecto) {
        return Err("No se puede cambiar el tipo de un parámetro; créalo de nuevo".into());
    }

    let otras: Vec<DefinicionParametro> =
        est.definiciones_parametros.iter().filter(|d| d.id != definicion.id).cloned().collect();
    validar_definicion(&otras, &definicion)?;
    variables::validar_parametro_calculado(&definicion, &est.definiciones_variables)?;
    // Una derivada que lo usa de fuente exige que siga siendo un número escrito a mano (si no, habría ciclos con las variables)
    if !variables::parametro_como_fuente(&definicion) {
        if let Some(d) = est.definiciones_variables.iter().find(|d| d.parametros.iter().chain(&d.parametros_opcionales).any(|p| *p == definicion.id)) {
            return Err(format!("«{}» es fuente de la variable «{}»: quítalo de ella antes de calcularlo con variables", definicion.clave.trim(), d.nombre));
        }
    }

    let nueva = DefinicionParametro {
        clave: definicion.clave.trim().to_string(),
        unidad: definicion.unidad.clone().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()),
        ..definicion
    };
    registrar(&mut est, &state.almacen, DeltaPartida::ParametroModificado(nueva));
    Ok(())
}

/// Borra un parámetro: desaparece de la lista y de todas las fichas (y sus instancias).
#[tauri::command]
pub fn borrar_definicion_parametro(id: u16, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    if !est.definiciones_parametros.iter().any(|d| d.id == id) {
        return Err("El parámetro ya no existe".into());
    }
    registrar(&mut est, &state.almacen, DeltaPartida::ParametroBorrado(id));
    Ok(())
}

/// Cambia el orden de los parámetros (que es el que siguen las fichas). `ids` debe tener todos, una vez.
#[tauri::command]
pub fn reordenar_definiciones_parametros(ids: Vec<u16>, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    let mut actuales: Vec<u16> = est.definiciones_parametros.iter().map(|d| d.id).collect();
    let mut pedidos = ids.clone();
    actuales.sort_unstable();
    pedidos.sort_unstable();
    if actuales != pedidos {
        return Err("La lista de parámetros ha cambiado; vuelve a intentarlo".into());
    }
    registrar(&mut est, &state.almacen, DeltaPartida::ParametrosReordenados(ids));
    Ok(())
}

// ------------------------------------------------------------------
// Variables (Fuerza «f»...): solo el host las define. Ver variables.rs.
// ------------------------------------------------------------------

#[tauri::command]
pub fn obtener_definiciones_variables(state: State<'_, AppState>) -> Vec<DefinicionVariable> {
    state.lock().definiciones_variables.clone()
}

/// Nombre y abreviatura sin espacios de los lados (el nombre, con los de dentro reducidos a uno). Una derivada no usa
/// neutro ni escala: se guardan 0 y 1.
fn limpiar_variable(d: DefinicionVariable, grupos: &[GrupoVariables]) -> DefinicionVariable {
    let derivada = variables::tipo_de_grupo(grupos, d.grupo) == Some(TipoGrupoVariables::Derivadas);
    DefinicionVariable {
        nombre: d.nombre.split_whitespace().collect::<Vec<_>>().join(" "),
        abreviatura: d.abreviatura.trim().to_string(),
        neutro: if derivada { 0 } else { d.neutro },
        escala: if derivada { 1.0 } else { d.escala },
        // Una base no lleva fórmula ni opciones
        multiplicador: if derivada { d.multiplicador } else { 1 },
        divisor: if derivada { d.divisor } else { 1 },
        constante: if derivada { d.constante } else { 0 },
        // La lista de rangos solo en una derivada; sus opciones son una copia que Rust rellena (`rangos::normalizar_rangos`)
        rangos: if derivada { d.rangos } else { None },
        formulas_entradas: if derivada { d.formulas_entradas } else { vec![] },
        opciones: vec![],
        ..d
    }
}

/// La lista de rangos que usa una derivada tiene que existir.
fn comprobar_lista_de_rangos(est: &EstadoPartida, d: &DefinicionVariable) -> Result<(), String> {
    match d.rangos {
        Some(id) if !est.listas_rangos.iter().any(|l| l.id == id) => Err("Esa lista de rangos ya no existe".into()),
        _ => Ok(()),
    }
}

/// Crea una variable común a todas las fichas (el id lo pone Rust). Cada ficha la recibe con el valor neutro.
#[tauri::command]
pub fn crear_definicion_variable(definicion: DefinicionVariable, state: State<'_, AppState>) -> Result<DefinicionVariable, String> {
    crear_definicion_variable_en(definicion, &state)
}

pub fn crear_definicion_variable_en(definicion: DefinicionVariable, state: &AppState) -> Result<DefinicionVariable, String> {
    let mut est = state.lock();
    let definicion = limpiar_variable(definicion, &est.grupos_variables);
    // Un doble guardado (clic fuera y Enter a la vez...) llega dos veces: la segunda devuelve la que ya hay, sin error
    if let Some(ya) = est.definiciones_variables.iter().find(|d| variables::es_la_misma(d, &definicion)) {
        return Ok(ya.clone());
    }
    variables::validar_definicion(&est.definiciones_variables, &est.grupos_variables, &est.definiciones_parametros, &definicion)?;
    comprobar_lista_de_rangos(&est, &definicion)?;
    let id = est.definiciones_variables.iter().map(|d| d.id).max().unwrap_or(0) + 1;
    let nueva = DefinicionVariable { id, ..definicion };
    registrar(&mut est, &state.almacen, DeltaPartida::VariableCreada(nueva.clone()));
    Ok(nueva)
}

/// Cambia el nombre, la abreviatura, el neutro o la escala de una variable (o, en una derivada, sus bases y opcionales).
/// Los valores de las fichas no cambian (su resultado sí). El grupo no se cambia: se conserva el guardado.
#[tauri::command]
pub fn modificar_definicion_variable(definicion: DefinicionVariable, state: State<'_, AppState>) -> Result<(), String> {
    modificar_definicion_variable_en(definicion, &state)
}

pub fn modificar_definicion_variable_en(definicion: DefinicionVariable, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    let Some(actual) = est.definiciones_variables.iter().find(|d| d.id == definicion.id) else {
        return Err("La variable ya no existe".into());
    };
    // Las opciones son una copia de su lista de rangos (la deja Rust): no cuentan para saber si algo cambió
    let definicion = DefinicionVariable {
        opciones: actual.opciones.clone(),
        ..limpiar_variable(DefinicionVariable { grupo: actual.grupo, ..definicion }, &est.grupos_variables)
    };
    if *actual == definicion {
        return Ok(());
    }
    let otras: Vec<DefinicionVariable> = est.definiciones_variables.iter().filter(|d| d.id != definicion.id).cloned().collect();
    variables::validar_definicion(&otras, &est.grupos_variables, &est.definiciones_parametros, &definicion)?;
    comprobar_lista_de_rangos(&est, &definicion)?;
    registrar(&mut est, &state.almacen, DeltaPartida::VariableModificada(definicion));
    Ok(())
}

/// Pasa una variable a otro grupo del MISMO tipo (de bases a bases, de derivadas a derivadas). Solo cambia el grupo: sus
/// valores, bases y opcionales siguen igual. Mismo grupo = no hace nada.
#[tauri::command]
pub fn mover_variable_a_grupo(id: u16, grupo: u16, state: State<'_, AppState>) -> Result<(), String> {
    mover_variable_a_grupo_en(id, grupo, &state)
}

pub fn mover_variable_a_grupo_en(id: u16, grupo: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    let Some(actual) = est.definiciones_variables.iter().find(|d| d.id == id).cloned() else {
        return Err("La variable ya no existe".into());
    };
    if actual.grupo == grupo {
        return Ok(());
    }
    let destino = variables::tipo_de_grupo(&est.grupos_variables, grupo).ok_or("Ese grupo de variables ya no existe")?;
    if variables::tipo_de_grupo(&est.grupos_variables, actual.grupo) != Some(destino) {
        return Err("Solo se puede mover entre grupos del mismo tipo (bases con bases, derivadas con derivadas)".into());
    }
    let movida = DefinicionVariable { grupo, ..actual };
    registrar(&mut est, &state.almacen, DeltaPartida::VariableModificada(movida));
    Ok(())
}

/// Borra una variable: desaparece de la lista y de todas las fichas, en cascada (sale de las derivadas que la usan, y las que
/// se quedan sin bases también se borran). El front avisa antes con `efectoDeBorrar`.
#[tauri::command]
pub fn borrar_definicion_variable(id: u16, state: State<'_, AppState>) -> Result<(), String> {
    borrar_definicion_variable_en(id, &state)
}

pub fn borrar_definicion_variable_en(id: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    if !est.definiciones_variables.iter().any(|d| d.id == id) {
        return Err("La variable ya no existe".into());
    }
    registrar(&mut est, &state.almacen, DeltaPartida::VariableBorrada(id));
    Ok(())
}

#[tauri::command]
pub fn obtener_grupos_variables(state: State<'_, AppState>) -> Vec<GrupoVariables> {
    state.lock().grupos_variables.clone()
}

/// Crea un grupo de variables (bases o derivadas). El id lo pone Rust.
#[tauri::command]
pub fn crear_grupo_variables(nombre: String, tipo: TipoGrupoVariables, state: State<'_, AppState>) -> Result<GrupoVariables, String> {
    crear_grupo_variables_en(nombre, tipo, &state)
}

pub fn crear_grupo_variables_en(nombre: String, tipo: TipoGrupoVariables, state: &AppState) -> Result<GrupoVariables, String> {
    let mut est = state.lock();
    variables::validar_grupo(&est.grupos_variables, &nombre)?;
    let id = est.grupos_variables.iter().map(|g| g.id).max().unwrap_or(0) + 1;
    let grupo = GrupoVariables { id, nombre: nombre.trim().to_string(), tipo };
    registrar(&mut est, &state.almacen, DeltaPartida::GrupoVariablesCreado(grupo.clone()));
    Ok(grupo)
}

/// Otro nombre para un grupo de variables (sin cambio no hay delta).
#[tauri::command]
pub fn renombrar_grupo_variables(id: u16, nombre: String, state: State<'_, AppState>) -> Result<(), String> {
    renombrar_grupo_variables_en(id, nombre, &state)
}

pub fn renombrar_grupo_variables_en(id: u16, nombre: String, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    let actual = est.grupos_variables.iter().find(|g| g.id == id).ok_or("Ese grupo ya no existe")?;
    let nombre = nombre.trim().to_string();
    if actual.nombre == nombre {
        return Ok(());
    }
    let otros: Vec<GrupoVariables> = est.grupos_variables.iter().filter(|g| g.id != id).cloned().collect();
    variables::validar_grupo(&otros, &nombre)?;
    registrar(&mut est, &state.almacen, DeltaPartida::GrupoVariablesRenombrado { id, nombre });
    Ok(())
}

/// Borra un grupo con todas sus variables, en cascada como `borrar_definicion_variable`.
#[tauri::command]
pub fn borrar_grupo_variables(id: u16, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    if !est.grupos_variables.iter().any(|g| g.id == id) {
        return Err("Ese grupo ya no existe".into());
    }
    registrar(&mut est, &state.almacen, DeltaPartida::GrupoVariablesBorrado(id));
    Ok(())
}

/// Cambia el orden de las variables (el que siguen las fichas). `ids` debe tenerlas todas, una vez.
#[tauri::command]
pub fn reordenar_definiciones_variables(ids: Vec<u16>, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    let mut actuales: Vec<u16> = est.definiciones_variables.iter().map(|d| d.id).collect();
    let mut pedidos = ids.clone();
    actuales.sort_unstable();
    pedidos.sort_unstable();
    if actuales != pedidos {
        return Err("La lista de variables ha cambiado; vuelve a intentarlo".into());
    }
    registrar(&mut est, &state.almacen, DeltaPartida::VariablesReordenadas(ids));
    Ok(())
}

#[tauri::command]
pub fn obtener_zonas(state: State<'_, AppState>) -> Vec<Zona> {
    state.lock().zonas.clone()
}

#[tauri::command]
pub fn obtener_mapas_zona(zona_id: u16, state: State<'_, AppState>) -> Vec<Mapa> {
    state.lock().mapas.iter().filter(|m| m.id_zona == zona_id).cloned().collect()
}

#[tauri::command]
pub fn obtener_banco_entidades(state: State<'_, AppState>) -> Vec<Entidad> {
    state.lock().banco_entidades.clone()
}

/// Las instancias tal como las muestra la pantalla del máster: enteras (ver
/// `visibilidad::OCULTAR_PRIVADOS_AL_MASTER`); lo público solo decide lo que se envía a los jugadores.
#[tauri::command]
pub fn obtener_instancias_activas(state: State<'_, AppState>) -> Vec<Instancia> {
    let est = state.lock();
    visibilidad::instancias_para_el_master(&est.instancias_activas, visibilidad::OCULTAR_PRIVADOS_AL_MASTER, &est.definiciones_parametros)
}

// Instancias: las reglas (ficha única, casilla encajada, id nuevo...) están en `instancias.rs`;
// aquí solo se registra el delta que devuelven.

/// Instancia una ficha del banco en una casilla (`destino`) o solo como activa (`None`).
/// Una ficha única que ya tenía instancia la reutiliza. Devuelve la instancia resultante.
#[tauri::command]
pub fn instanciar_entidad(id_entidad: u16,
    destino: Option<instancias::Destino>, oculto: Option<bool>, state: State<'_, AppState>) -> Result<Instancia, String> {
    instanciar_entidad_en(id_entidad, destino, oculto.unwrap_or(false), &state)
}

/// Lo que hace `instanciar_entidad`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
/// `oculto`: solo lo pone el host (arrastrar con el botón derecho); un jugador siempre pasa `false`.
pub fn instanciar_entidad_en(id_entidad: u16,
    destino: Option<instancias::Destino>, oculto: bool, state: &AppState) -> Result<Instancia, String> {
    let mut est = state.lock();
    let delta = instancias::instanciar(&est, id_entidad, destino, oculto)?;
    let (DeltaPartida::InstanciaCreada(i) | DeltaPartida::InstanciaModificada(i)) = &delta else {
        unreachable!("instanciar solo crea o modifica")
    };
    let instancia = i.clone();
    registrar(&mut est, &state.almacen, delta);
    // Lo que vuelve a la pantalla del máster, igual que `obtener_instancias_activas`
    Ok(visibilidad::instancias_para_el_master(&[instancia], visibilidad::OCULTAR_PRIVADOS_AL_MASTER, &est.definiciones_parametros).remove(0))
}

/// Instancia varias fichas del banco de golpe (selección múltiple). Con `destino`, la primera cae en esa
/// casilla y las demás a su derecha y debajo, en cuadrícula (`tablero::disposicion_en_cuadricula`); sin
/// él, todas quedan activas sin colocar. Cada una es un delta normal, registrado en orden bajo el mismo lock.
#[tauri::command]
pub fn instanciar_entidades(ids: Vec<u16>,
    destino: Option<instancias::Destino>, oculto: Option<bool>, state: State<'_, AppState>) -> Result<Vec<Instancia>, String> {
    instanciar_entidades_en(ids, destino, oculto.unwrap_or(false), &state)
}

/// Lo que hace `instanciar_entidades`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn instanciar_entidades_en(ids: Vec<u16>,
    destino: Option<instancias::Destino>, oculto: bool, state: &AppState) -> Result<Vec<Instancia>, String> {
    let mut est = state.lock();
    let mut creadas = Vec::new();
    for (id, destino) in ids.iter().copied().zip(destinos_de_grupo(&est, &ids, destino)?) {
        let delta = instancias::instanciar(&est, id, destino, oculto)?;
        if let DeltaPartida::InstanciaCreada(i) | DeltaPartida::InstanciaModificada(i) = &delta {
            creadas.push(i.clone());
        }
        registrar(&mut est, &state.almacen, delta);
    }
    Ok(visibilidad::instancias_para_el_master(&creadas, visibilidad::OCULTAR_PRIVADOS_AL_MASTER, &est.definiciones_parametros))
}

/// Dónde cae cada ficha de un grupo que se instancia de golpe: con casilla, la primera en ella y las demás en cuadrícula
/// (`tablero::disposicion_en_cuadricula`); asignadas a un mapa sin casilla, todas igual; sin destino, ninguna colocada.
pub fn destinos_de_grupo(est: &EstadoPartida, ids: &[u16], destino: Option<instancias::Destino>) -> Result<Vec<Option<instancias::Destino>>, String> {
    let Some(d) = destino else { return Ok(vec![None; ids.len()]) };
    let mapa = est.mapas.iter().find(|m| m.id == d.id_mapa).ok_or("Ese mapa no existe")?;
    let lados: Vec<(u16, u16)> = ids
        .iter()
        .map(|id| {
            let e = est.banco_entidades.iter().find(|e| e.id == *id).ok_or("Esa ficha no existe")?;
            // Una única que ya está en el tablero conserva su giro al moverse
            let reutilizada = e.es_unico.then(|| est.instancias_activas.iter().find(|i| i.base.id == e.id)).flatten();
            Ok(reutilizada.map_or_else(|| tablero::tamano_cuerpo(&e.cuerpo), tablero::lados_instancia))
        })
        .collect::<Result<_, String>>()?;
    Ok(match d.casilla {
        Some(primera) => tablero::disposicion_en_cuadricula(tablero::Rejilla::de(mapa), primera, &lados)
            .into_iter()
            .map(|casilla| Some(instancias::Destino { id_mapa: d.id_mapa, casilla: Some(casilla) }))
            .collect(),
        // Asignadas al mapa sin casilla: no hay cuadrícula que repartir
        None => vec![Some(d); ids.len()],
    })
}

/// Mueve una instancia a otra casilla o, con `None`, la quita del tablero (sigue activa).
#[tauri::command]
pub fn mover_instancia(id_instancia: u16, destino: Option<instancias::Destino>, state: State<'_, AppState>) -> Result<(), String> {
    mover_instancia_en(id_instancia, destino, &state)
}

/// Lo que hace `mover_instancia`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn mover_instancia_en(id_instancia: u16, destino: Option<instancias::Destino>, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    let delta = instancias::mover(&est, id_instancia, destino)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

/// Asigna instancias a un mapa sin casilla (soltarlas sobre su tarjeta de la lista): salen del tablero si estaban en él y siguen
/// siendo de ese mapa. Solo el host (no está en la lista blanca de los jugadores).
#[tauri::command]
pub fn asignar_instancias_a_mapa(ids: Vec<u16>, id_mapa: u16, state: State<'_, AppState>) -> Result<(), String> {
    asignar_instancias_a_mapa_en(ids, id_mapa, &state)
}

/// Lo que hace `asignar_instancias_a_mapa`, con el estado ya en la mano.
pub fn asignar_instancias_a_mapa_en(ids: Vec<u16>, id_mapa: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    for delta in instancias::asignar_a_mapa(&est, &ids, id_mapa)? {
        registrar(&mut est, &state.almacen, delta);
    }
    Ok(())
}

/// Mueve varias instancias del mismo mapa a la vez `(dx, dy)` casillas, conservando sus distancias
/// (las seleccionadas que se arrastran juntas). Un `InstanciaModificada` por ficha, en orden y bajo el mismo lock.
#[tauri::command]
pub fn mover_instancias(ids: Vec<u16>, id_mapa: u16, dx: i32, dy: i32, state: State<'_, AppState>) -> Result<(), String> {
    mover_instancias_en(ids, id_mapa, dx, dy, &state)
}

/// Lo que hace `mover_instancias`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn mover_instancias_en(ids: Vec<u16>, id_mapa: u16, dx: i32, dy: i32, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    for delta in instancias::mover_grupo(&est, &ids, id_mapa, dx, dy)? {
        registrar(&mut est, &state.almacen, delta);
    }
    Ok(())
}

/// Gira la instancia un cuarto de vuelta en el sentido del reloj.
#[tauri::command]
pub fn rotar_instancia(id_instancia: u16, state: State<'_, AppState>) -> Result<(), String> {
    rotar_instancia_en(id_instancia, &state)
}

/// Lo que hace `rotar_instancia`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn rotar_instancia_en(id_instancia: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    let delta = instancias::rotar(&est, id_instancia)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

/// Pone o quita el espejo de la imagen de la instancia (solo aspecto).
#[tauri::command]
pub fn espejar_instancia(id_instancia: u16, state: State<'_, AppState>) -> Result<(), String> {
    espejar_instancia_en(id_instancia, &state)
}

/// Lo que hace `espejar_instancia`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn espejar_instancia_en(id_instancia: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    let delta = instancias::espejar(&est, id_instancia)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

/// Pone la luz que emite la instancia (metros, 0 = ninguna; una antorcha). Ilumina para todos y es parte de la vista de la ficha (ver
/// `vision`). Quien controla la ficha: el host o su dueño (`permitida`). Sin cambio no hay delta.
#[tauri::command]
pub fn poner_luz(id_instancia: u16, luz: u16, state: State<'_, AppState>) -> Result<(), String> {
    poner_luz_en(id_instancia, luz, &state)
}

/// Lo que hace `poner_luz`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn poner_luz_en(id_instancia: u16, luz: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    if let Some(delta) = instancias::poner_luz(&est, id_instancia, luz)? {
        registrar(&mut est, &state.almacen, delta);
    }
    Ok(())
}

/// La luz actual de una ficha única, escrita en la ficha (host y dueño). Sin cambio no hay delta.
#[tauri::command]
pub fn poner_luz_ficha(id_entidad: u16, luz: u16, state: State<'_, AppState>) -> Result<(), String> {
    poner_luz_ficha_en(id_entidad, luz, &state)
}

pub fn poner_luz_ficha_en(id_entidad: u16, luz: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    if let Some(delta) = instancias::poner_luz_ficha(&est, id_entidad, luz)? {
        registrar(&mut est, &state.almacen, delta);
    }
    Ok(())
}

/// Cuánto suman o restan los botones − / + del valor `id_definicion` de la ficha `id_entidad` (de 1 a `PASO_VALOR_MAX`; 1 =
/// el de serie). Es de la ENTIDAD: lo comparten todas sus instancias y se conserva aunque se quiten. Lo cambia quien controla
/// la ficha (el host o su dueño: `permitida`); un delta `EntidadCambiada { PasoValor }`, sin cambio no hay delta.
#[tauri::command]
pub fn poner_paso_valor(id_entidad: u16, id_definicion: u16, paso: u16, state: State<'_, AppState>) -> Result<(), String> {
    poner_paso_valor_en(id_entidad, id_definicion, paso, &state)
}

/// Lo que hace `poner_paso_valor`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn poner_paso_valor_en(id_entidad: u16, id_definicion: u16, paso: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    if !(1..=PASO_VALOR_MAX).contains(&paso) {
        return Err(format!("La variación debe estar entre 1 y {PASO_VALOR_MAX}"));
    }
    if !est.definiciones_parametros.iter().any(|d| d.id == id_definicion && d.tiene_maximo) {
        return Err("Ese parámetro no tiene valor actual".into());
    }
    let ficha = est.banco_entidades.iter().find(|e| e.id == id_entidad).ok_or("La ficha ya no existe")?;
    let actual = ficha.pasos_valor.iter().find(|p| p.id_definicion == id_definicion).map_or(1, |p| p.paso);
    if actual == paso {
        return Ok(());
    }
    let delta = DeltaPartida::EntidadCambiada {
        id: id_entidad,
        cambios: vec![cambios_entidad::CambioEntidad::PasoValor(PasoValor { id_definicion, paso })],
    };
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

/// Oculta o muestra una instancia: oculta, solo el host la ve (a los jugadores no se les envía nada). Solo el host:
/// no está en la lista blanca de los jugadores. `oculto` `None` = alternar.
#[tauri::command]
pub fn ocultar_instancia(id_instancia: u16, oculto: Option<bool>, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    if let Some(delta) = instancias::ocultar(&est, id_instancia, oculto)? {
        registrar(&mut est, &state.almacen, delta);
    }
    Ok(())
}

/// Nuevo orden de «Fichas activas» (todas las instancias, de arriba abajo).
#[tauri::command]
pub fn reordenar_instancias(ids: Vec<u16>, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    let delta = instancias::reordenar(&est, ids)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

/// La instancia deja de estar activa.
#[tauri::command]
pub fn borrar_instancia(id_instancia: u16, state: State<'_, AppState>) -> Result<(), String> {
    borrar_instancia_en(id_instancia, &state)
}

/// Lo que hace `borrar_instancia`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn borrar_instancia_en(id_instancia: u16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    let delta = instancias::borrar(&est, id_instancia)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

/// Suma `delta` al valor actual (p. ej. la vida) de una instancia, sin bajar de 0 ni pasar del máximo.
#[tauri::command]
pub fn modificar_valor_actual(id_instancia: u16,
    id_definicion: u16,
    delta: i16, state: State<'_, AppState>) -> Result<(), String> {
    modificar_valor_actual_en(id_instancia, id_definicion, delta, &state)
}

/// Lo que hace `modificar_valor_actual`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn modificar_valor_actual_en(id_instancia: u16,
    id_definicion: u16,
    delta: i16, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    if let Some(delta) = instancias::cambiar_valor_actual(&est, id_instancia, id_definicion, delta)? {
        registrar(&mut est, &state.almacen, delta);
    }
    Ok(())
}

#[tauri::command]
pub fn obtener_historial_personal(state: State<'_, AppState>) -> Vec<String> {
    state.almacen.leer_historial()
}

// ========================================================
// ZONAS Y MAPAS
// ========================================================

#[tauri::command]
pub fn crear_zona(state: State<'_, AppState>) -> Zona {
    crear_zona_en(&state, None)
}

/// Crea una zona al final de la lista. `nombre`: el que lleva (una zona importada); sin él, «Zona N».
pub fn crear_zona_en(state: &AppState, nombre: Option<String>) -> Zona {
    // Calcular el id y registrar el delta en la MISMA sección crítica: dos llamadas
    // simultáneas ya no pueden obtener el mismo id.
    let mut est = state.lock();

    // Nunca el de una zona que está en la papelera: al restaurarla tiene que estar libre
    let id = est.zonas.iter().map(|z| z.id).max().unwrap_or(0).max(papelera::reservados(&est).zona) + 1;
    let orden = est.zonas.iter().map(|z| z.orden).max().map(|o| o + 1).unwrap_or(0);

    let nueva_zona = Zona {
        id,
        nombre: nombre.unwrap_or_else(|| format!("Zona {}", id)),
        orden,
    };

    registrar(&mut est, &state.almacen, DeltaPartida::ZonaCreada(nueva_zona.clone()));
    nueva_zona
}

/// Manda la zona a la papelera con sus mapas y sus fichas (se puede restaurar con Ctrl+Z).
#[tauri::command]
pub fn eliminar_zona(zona: Zona, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    let delta = papelera::borrar_zona(&est, zona.id)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

#[tauri::command]
pub fn modificar_zona(zona: Zona, state: State<'_, AppState>) {
    procesar_delta(&state, DeltaPartida::ZonaModificada(zona));
}

/// `url_imagen_fondo` es la ruta RELATIVA devuelta por `importar_imagen`
/// (p. ej. "imagenes/ab12...png"), no una URL ni una ruta del sistema.
#[tauri::command]
pub fn crear_mapa(
    id_zona: u16,
    url_imagen_fondo: Option<String>,
    state: State<'_, AppState>,
) -> Result<Mapa, String> {
    crear_mapa_en(&state, id_zona, url_imagen_fondo)
}

/// Lo que hace `crear_mapa`, con el estado ya en la mano (también lo usa `importar_zona_en`).
pub fn crear_mapa_en(state: &AppState, id_zona: u16, url_imagen_fondo: Option<String>) -> Result<Mapa, String> {
    // Solo lee la cabecera de la imagen: se hace antes de coger el lock
    let (ancho, alto) = tamano_de_fondo(&state.almacen.dir(), url_imagen_fondo.as_deref());
    let mut est = state.lock();

    let zona = est
        .zonas
        .iter()
        .find(|z| z.id == id_zona)
        .cloned()
        .ok_or_else(|| format!("La zona {} no existe", id_zona))?;

    // ID secuencial global para evitar cualquier colisión entre zonas
    let id = est.mapas.iter().map(|m| m.id).max().unwrap_or(0).max(papelera::reservados(&est).mapa) + 1;
    let orden = est
        .mapas
        .iter()
        .filter(|m| m.id_zona == id_zona)
        .map(|m| m.orden)
        .max()
        .map(|o| o + 1)
        .unwrap_or(0);

    let nuevo_mapa = Mapa {
        id,
        id_zona,
        nombre: id.to_string(), // Nombre por defecto es su propio ID
        url_imagen_fondo,
        ancho,
        alto,
        rejilla: 50,
        color_opacidad: vec![255, 255, 255, 76],
        grosor: 1,
        orden,
        compartido: false, batalla: None, mazmorra: None,
    };

    registrar(&mut est, &state.almacen, DeltaPartida::MapaCreado(zona, nuevo_mapa.clone()));
    Ok(nuevo_mapa)
}

/// El tamaño del mapa (`ancho`/`alto`) no lo decide el front: es el de su imagen de fondo y lo
/// calcula Rust. Si cambia el fondo se vuelve a leer; si no, se conserva el guardado. Tampoco decide si
/// está compartido (eso es `compartir_mapa`): una copia vieja del front no puede dejar de compartirlo.
#[tauri::command]
pub fn modificar_mapa(mut mapa: Mapa, state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.almacen.dir();
    let mut est = state.lock();
    let guardado = est.mapas.iter().find(|m| m.id == mapa.id).ok_or("Ese mapa no existe")?;

    mapa.compartido = guardado.compartido;
    mapa.batalla = guardado.batalla.clone();
    mapa.mazmorra = guardado.mazmorra.clone();
    (mapa.ancho, mapa.alto) = if guardado.url_imagen_fondo == mapa.url_imagen_fondo {
        (guardado.ancho, guardado.alto)
    } else {
        tamano_de_fondo(&dir, mapa.url_imagen_fondo.as_deref())
    };
    tablero::validar_mapa(&mapa)?;

    registrar(&mut est, &state.almacen, DeltaPartida::MapaModificado(mapa));
    Ok(())
}

/// Tamaño de un mapa sin imagen, o con una que no se puede leer.
const TAMANO_MAPA_DEFECTO: (u16, u16) = (1000, 1000);

/// Tamaño en px que debe tener un mapa con este fondo.
fn tamano_de_fondo(dir: &Path, url_imagen_fondo: Option<&str>) -> (u16, u16) {
    url_imagen_fondo.and_then(|u| imagenes::dimensiones(dir, u)).unwrap_or(TAMANO_MAPA_DEFECTO)
}

/// Pone a cada mapa con fondo el tamaño real de su imagen (los mapas antiguos se crearon todos
/// con 1000×1000). Se llama al abrir una partida, ANTES de compactar. Cada corrección es un
/// `MapaModificado` normal, así que queda en el log como cualquier otro cambio.
pub fn corregir_tamanos_mapas(est: &mut EstadoPartida, almacen: &Almacen) {
    let dir = almacen.dir();
    let corregidos: Vec<Mapa> = est
        .mapas
        .iter()
        .filter_map(|m| {
            let (ancho, alto) = imagenes::dimensiones(&dir, m.url_imagen_fondo.as_deref()?)?;
            (m.ancho != ancho || m.alto != alto).then(|| Mapa { ancho, alto, ..m.clone() })
        })
        .collect();
    for mapa in corregidos {
        eprintln!("[partida] mapa {} pasa a medir {}×{} px", mapa.id, mapa.ancho, mapa.alto);
        registrar(est, almacen, DeltaPartida::MapaModificado(mapa));
    }
}

/// El archivo del disco al que apunta una URL de versiones antiguas de la app (`http://asset.localhost/<ruta
/// codificada>` en Windows, `asset://localhost/<ruta>` en otros sistemas). `None` si no es una de ellas.
fn ruta_de_url_antigua(url: &str) -> Option<PathBuf> {
    let resto = ["http://asset.localhost/", "https://asset.localhost/", "asset://localhost/"]
        .iter()
        .find_map(|p| url.strip_prefix(p))?;
    let resto = resto.split(['?', '#']).next().unwrap_or("");
    let bytes = resto.as_bytes();
    let mut salida = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            salida.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            salida.push(bytes[i]);
            i += 1;
        }
    }
    let ruta = String::from_utf8(salida).ok()?;
    (!ruta.is_empty()).then(|| PathBuf::from(ruta))
}

/// Las imágenes de versiones antiguas se guardaban como URL de un archivo del disco del host (fuera de la carpeta
/// de datos): el host las veía, pero no se podían medir, ni proteger, ni servir a un jugador. Aquí se copian a
/// `imagenes/` y la partida pasa a usar la ruta nueva (un delta normal por cada una). Si el archivo ya no existe
/// se deja como estaba. Se llama al abrir una partida, ANTES de `corregir_tamanos_mapas` (que mide el mapa nuevo).
pub fn migrar_fondos_antiguos(est: &mut EstadoPartida, almacen: &Almacen) {
    let dir = almacen.dir();
    let migrar = |url: &str, uso: imagenes::Uso| -> Option<String> {
        let origen = ruta_de_url_antigua(url)?;
        match imagenes::importar(&dir, &origen, uso) {
            Ok(nueva) => Some(nueva),
            Err(e) => {
                eprintln!("[partida] no se pudo migrar {}: {e}", origen.display());
                None
            }
        }
    };
    let mapas: Vec<Mapa> = est
        .mapas
        .iter()
        .filter_map(|m| {
            let nueva = migrar(m.url_imagen_fondo.as_deref()?, imagenes::Uso::Mapa)?;
            Some(Mapa { url_imagen_fondo: Some(nueva), ..m.clone() })
        })
        .collect();
    for mapa in mapas {
        eprintln!("[partida] el fondo del mapa {} pasa a imagenes/", mapa.id);
        registrar(est, almacen, DeltaPartida::MapaModificado(mapa));
    }
    let fotos: Vec<(u16, String)> = est
        .banco_entidades
        .iter()
        .filter_map(|e| Some((e.id, migrar(e.foto_url.as_deref()?, imagenes::Uso::Ficha)?)))
        .collect();
    for (id, nueva) in fotos {
        eprintln!("[partida] la foto de la ficha {id} pasa a imagenes/");
        let cambios = vec![cambios_entidad::CambioEntidad::Foto(Some(nueva))];
        registrar(est, almacen, DeltaPartida::EntidadCambiada { id, cambios });
    }
}

/// El host abre un mapa (o ninguno). Los jugadores no eligen mapa: ven el que el host tiene abierto si lo
/// comparte, y si entra en uno que no se comparte no notan nada (ver `visibilidad::mapa_visible`). Es efímero: no
/// cambia la partida, no se guarda ni va al log.
#[tauri::command]
pub fn abrir_mapa(id: Option<u16>, state: State<'_, AppState>) {
    abrir_mapa_en(id, &state)
}

pub fn abrir_mapa_en(id: Option<u16>, state: &AppState) {
    let mut est = state.lock();
    est.mapa_del_host.abierto = id;
    if let Some(compartido) = id.filter(|i| est.mapas.iter().any(|m| m.id == *i && m.compartido)) {
        est.mapa_del_host.ultimo_publico = Some(compartido);
    }
    state.red.tras_cambio(&est);
}

/// Lo que el host quita a los jugadores (ver `jugadores::RestriccionJugadores`). Se guarda con la partida (un delta, sin cambio no hay
/// delta). Los jugadores lo reciben en su vista y el host lo vuelve a comprobar en cada petición.
#[tauri::command]
pub fn poner_restriccion_jugadores(restriccion: crate::tablero_general::jugadores::RestriccionJugadores, state: State<'_, AppState>) {
    let mut est = state.lock();
    if est.restriccion_jugadores != restriccion {
        registrar(&mut est, &state.almacen, DeltaPartida::RestriccionJugadoresCambiada(restriccion));
    }
}

#[tauri::command]
pub fn obtener_restriccion_jugadores(state: State<'_, AppState>) -> crate::tablero_general::jugadores::RestriccionJugadores {
    state.lock().restriccion_jugadores
}

/// La casilla de un mapa: lo ven (o dejan de ver) los jugadores de la sala, al instante. Es independiente
/// del mapa que tenga abierto el host, así puede preparar otros sin que se vean.
#[tauri::command]
pub fn compartir_mapa(id: u16, compartido: bool, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut est = state.lock();
        let mapa = est.mapas.iter().find(|m| m.id == id).ok_or("Ese mapa no existe")?;
        if mapa.compartido == compartido {
            return Ok(());
        }
        // Si es el que el host tiene abierto, pasa a ser también el último que ven los jugadores
        if compartido && est.mapa_del_host.abierto == Some(id) {
            est.mapa_del_host.ultimo_publico = Some(id);
        }
        registrar(&mut est, &state.almacen, DeltaPartida::MapaCompartido { id, compartido });
    }
    state.red.avisar(); // la ventana de la sala lista los mapas compartidos
    Ok(())
}

/// Modo creador: el host cambia la mazmorra de un mapa (pinta suelo, pone muros o puertas, oscuridad, luces...). Rust valida
/// la edición y la resuelve (muros automáticos incluidos, ver `mazmorra::resolver`) en UN delta; sin cambios no hay delta.
/// Devuelve el mapa como queda.
#[tauri::command]
pub fn editar_mazmorra(id_mapa: u16, edicion: EdicionMazmorra, state: State<'_, AppState>) -> Result<Mapa, String> {
    editar_mazmorra_en(id_mapa, &edicion, &state)
}

pub fn editar_mazmorra_en(id_mapa: u16, edicion: &EdicionMazmorra, state: &AppState) -> Result<Mapa, String> {
    let mut est = state.lock();
    let mapa = est.mapas.iter().find(|m| m.id == id_mapa).ok_or("Ese mapa no existe")?;
    let cambios = mazmorra::resolver(mapa, edicion)?;
    // Un decorado nuevo o que cambia de imagen tiene que nombrar una imagen que existe (la del banco)
    let dir = state.almacen.dir();
    let ya: HashSet<&str> = mazmorra::rutas_de_decorados(mapa).collect();
    for d in cambios.decorados_poner.iter().filter(|d| !ya.contains(d.ruta.as_str())) {
        if !archivos::ruta_segura(&dir, &d.ruta, &["imagenes"]).is_ok_and(|p| p.is_file()) {
            return Err("La imagen de ese decorado no existe".into());
        }
    }
    registrar_mazmorra_deshacible(&mut est, &state.almacen, id_mapa, cambios);
    est.mapas.iter().find(|m| m.id == id_mapa).cloned().ok_or_else(|| "Ese mapa no existe".into())
}

/// Registra unos cambios de mazmorra del host y apila su inverso para Ctrl+Z (vaciando lo que se podía rehacer). Sin cambios, nada.
fn registrar_mazmorra_deshacible(est: &mut EstadoPartida, almacen: &Almacen, id_mapa: u16, cambios: mazmorra::CambiosMazmorra) {
    if cambios.vacio() {
        return;
    }
    let Some(mapa) = est.mapas.iter().find(|m| m.id == id_mapa) else { return };
    let inverso = mazmorra::inverso(mapa, &cambios);
    registrar(est, almacen, DeltaPartida::MazmorraCambiada { id_mapa, cambios });
    est.deshacer_mazmorra.push((id_mapa, inverso));
    if est.deshacer_mazmorra.len() > MAX_DESHACER_MAZMORRA {
        est.deshacer_mazmorra.remove(0);
    }
    est.rehacer_mazmorra.clear(); // una edición nueva deja sin sentido lo que se podía rehacer
}

// ---------------------------------------------------------------------------
// Exportar / importar un mapa con su mazmorra (`mapa_exportado.rs`)
// ---------------------------------------------------------------------------

/// Lo justo de un mapa que trae una imagen, para decidir el aviso antes de importarla.
#[derive(serde::Serialize)]
pub struct ResumenMapaImagen {
    pub nombre: String,
    pub tiene_mazmorra: bool,
}

/// ¿Trae esta imagen (un `.webp` exportado por OpenRoll) un mapa? `None` si no trae ninguno.
#[tauri::command]
pub async fn leer_mapa_de_imagen(origen: String) -> Result<Option<ResumenMapaImagen>, String> {
    let datos = tauri::async_runtime::spawn_blocking(move || mapa_exportado::leer_archivo(Path::new(&origen)))
        .await
        .map_err(|e| format!("No se pudo leer la imagen: {e}"))??;
    Ok(datos.map(|d| ResumenMapaImagen { nombre: d.nombre_limpio().unwrap_or_default(), tiene_mazmorra: d.mazmorra.is_some() }))
}

/// Tras poner `origen` de fondo del mapa `id_mapa`: si la imagen trae un mapa de OpenRoll, el mapa toma su rejilla (con las mismas
/// casillas aunque la imagen se haya reducido), su nombre si `con_nombre` (un mapa nuevo) y su mazmorra, que SUSTITUYE a la que tuviera
/// (se deshace con Ctrl+Z en el modo creador). Se lee del archivo de ORIGEN: el fondo guardado ya no lleva el bloque. Devuelve el mapa
/// como queda, o `None` si la imagen no traía nada (y no se toca nada).
#[tauri::command]
pub async fn cargar_mapa_de_imagen(
    id_mapa: u16,
    origen: String,
    con_nombre: bool,
    state: State<'_, AppState>,
) -> Result<Option<Mapa>, String> {
    let datos = tauri::async_runtime::spawn_blocking(move || mapa_exportado::leer_archivo(Path::new(&origen)))
        .await
        .map_err(|e| format!("No se pudo leer la imagen: {e}"))??;
    let Some(datos) = datos else { return Ok(None) };
    cargar_mapa_exportado_en(id_mapa, &datos, con_nombre, &state).map(Some)
}

pub fn cargar_mapa_exportado_en(
    id_mapa: u16,
    datos: &mapa_exportado::MapaExportado,
    con_nombre: bool,
    state: &AppState,
) -> Result<Mapa, String> {
    // Las imágenes de los decorados se guardan antes de tomar el candado (disco); los decorados pasan a nombrar las guardadas
    let imagenes = mapa_exportado::guardar_imagenes(&state.almacen.dir(), datos);
    let mazmorra_traida = datos.mazmorra.clone().map(|mut m| {
        m.decorados = m
            .decorados
            .into_iter()
            .filter_map(|d| imagenes.get(&d.ruta).map(|(img, _)| mazmorra::Decorado { ruta: img.ruta.clone(), ..d }))
            .collect();
        m
    });
    let mut est = state.lock();
    let actual = est.mapas.iter().find(|m| m.id == id_mapa).cloned().ok_or("Ese mapa no existe")?;
    // Todo se comprueba ANTES de registrar nada: si algo no vale, el mapa se queda como estaba
    let mut nuevo = actual.clone();
    nuevo.rejilla = mapa_exportado::rejilla_para(datos, actual.ancho, actual.alto)?;
    nuevo.grosor = datos.grosor.min(20);
    if datos.color_opacidad.len() == 4 {
        nuevo.color_opacidad = datos.color_opacidad.clone();
    }
    if con_nombre {
        if let Some(nombre) = datos.nombre_limpio() {
            nuevo.nombre = nombre;
        }
    }
    tablero::validar_mapa(&nuevo)?;
    let cambios = match &mazmorra_traida {
        Some(m) => {
            let importada = mazmorra::validar_importada(Rejilla::de(&nuevo), m)?;
            let antes = actual.mazmorra.clone().unwrap_or_default();
            let mut c = mazmorra::diferencia(&antes, &importada);
            if antes.ocultar_fuera != importada.ocultar_fuera {
                c.ocultar_fuera = Some(importada.ocultar_fuera);
            }
            c
        }
        None => mazmorra::CambiosMazmorra::default(),
    };

    if nuevo != actual {
        registrar(&mut est, &state.almacen, DeltaPartida::MapaModificado(nuevo));
    }
    registrar_mazmorra_deshacible(&mut est, &state.almacen, id_mapa, cambios);
    // Las imágenes que usan sus decorados entran también en el banco (si ya estaban, no se repiten; con el banco lleno, no entran)
    let usadas: HashSet<String> = mazmorra_traida.iter().flat_map(|m| m.decorados.iter().map(|d| d.ruta.clone())).collect();
    let mut nuevas: Vec<_> = imagenes.values().filter(|(img, _)| usadas.contains(&img.ruta)).collect();
    nuevas.sort_by(|a, b| a.0.ruta.cmp(&b.0.ruta));
    for (img, nombre) in nuevas {
        let _ = crate::tablero_general::decoraciones::anadir_al_banco(&mut est, &state.almacen, img, nombre);
    }
    est.mapas.iter().find(|m| m.id == id_mapa).cloned().ok_or_else(|| "Ese mapa no existe".into())
}

/// Exporta el mapa a `destino` (se le pone la extensión `.webp`): su fondo con el mapa (mazmorra, rejilla y nombre) en el bloque XMP.
#[tauri::command]
pub async fn exportar_mapa(id_mapa: u16, destino: String, state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.almacen.dir().to_path_buf();
    let (mapa, nombres) = {
        let est = state.lock();
        (est.mapas.iter().find(|m| m.id == id_mapa).cloned().ok_or("Ese mapa no existe")?, nombres_decoraciones(&est))
    };
    tauri::async_runtime::spawn_blocking(move || exportar_mapa_a(&dir, &mapa, &nombres, Path::new(&destino)))
        .await
        .map_err(|e| format!("No se pudo exportar el mapa: {e}"))?
}

/// El nombre en el banco de cada imagen de decoración (para exportarlo con el mapa).
fn nombres_decoraciones(est: &EstadoPartida) -> mapa_exportado::NombresDecoraciones {
    est.decoraciones.iter().map(|d| (d.ruta.clone(), d.nombre.clone())).collect()
}

fn exportar_mapa_a(dir: &Path, mapa: &Mapa, nombres: &mapa_exportado::NombresDecoraciones, destino: &Path) -> Result<(), String> {
    let bytes = mapa_exportado::exportar(dir, mapa, nombres)?;
    let mut destino = destino.to_path_buf();
    if !destino.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("webp")) {
        destino.set_extension("webp");
    }
    // Temporal + rename: nunca queda un archivo a medias con el nombre elegido
    let mut tmp = destino.clone().into_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, &bytes).map_err(|e| format!("No se pudo guardar el mapa: {e}"))?;
    std::fs::rename(&tmp, &destino).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("No se pudo guardar el mapa: {e}")
    })
}

// ---------------------------------------------------------------------------
// Exportar / importar una ZONA entera en un .tar (`zona_exportada.rs`)
// ---------------------------------------------------------------------------

/// Exporta la zona `id_zona` con todos sus mapas (en su orden) a `destino` (se le pone la extensión `.tar`).
#[tauri::command]
pub async fn exportar_zona(id_zona: u16, destino: String, state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.almacen.dir().to_path_buf();
    let (zona, mapas, nombres) = {
        let est = state.lock();
        let zona = est.zonas.iter().find(|z| z.id == id_zona).cloned().ok_or("Esa zona no existe")?;
        let mut mapas: Vec<Mapa> = est.mapas.iter().filter(|m| m.id_zona == id_zona).cloned().collect();
        mapas.sort_by_key(|m| m.orden);
        (zona, mapas, nombres_decoraciones(&est))
    };
    tauri::async_runtime::spawn_blocking(move || exportar_zona_a(&dir, &zona.nombre, &mapas, &nombres, Path::new(&destino)))
        .await
        .map_err(|e| format!("No se pudo exportar la zona: {e}"))?
}

fn exportar_zona_a(dir: &Path, nombre: &str, mapas: &[Mapa], nombres: &mapa_exportado::NombresDecoraciones, destino: &Path) -> Result<(), String> {
    let mut destino = destino.to_path_buf();
    if !destino.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("tar")) {
        destino.set_extension("tar");
    }
    // Temporal + rename: nunca queda un archivo a medias con el nombre elegido
    let mut tmp = destino.clone().into_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let escrito = std::fs::File::create(&tmp)
        .map_err(|e| format!("No se pudo guardar la zona: {e}"))
        .and_then(|f| zona_exportada::escribir(dir, nombre, mapas, nombres, std::io::BufWriter::new(f)));
    if let Err(e) = escrito {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &destino).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("No se pudo guardar la zona: {e}")
    })
}

/// Lo que devuelve `importar_zona`: la zona nueva, cuántos mapas entraron y los que no (con su motivo).
#[derive(serde::Serialize, Debug)]
pub struct ResumenImportacionZona {
    pub zona: Zona,
    pub mapas_importados: usize,
    pub fallidos: Vec<String>,
}

/// Carpeta temporal con los `.webp` de una zona al importarla (`imagenes::importar` lee de un archivo); se borra al soltarla.
struct CarpetaTemporal(PathBuf);

impl CarpetaTemporal {
    fn nueva() -> Result<Self, String> {
        let ruta = std::env::temp_dir().join(format!("openroll-zona-{:016x}", rand::random::<u64>()));
        std::fs::create_dir_all(&ruta).map_err(|e| format!("No se pudo preparar la importación: {e}"))?;
        Ok(Self(ruta))
    }
}

impl Drop for CarpetaTemporal {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Importa un `.tar` exportado con `exportar_zona`: crea una zona NUEVA (al final de la lista) con sus mapas, cada uno con su rejilla, su
/// nombre y su mazmorra. Solo lectura hasta saber que al menos un mapa vale (si ninguno, no se crea nada); los que fallan después se
/// cuentan en `fallidos` y los demás entran. Las fichas, lo compartido y las batallas no viajan.
#[tauri::command]
pub async fn importar_zona(origen: String, app: AppHandle) -> Result<ResumenImportacionZona, String> {
    tauri::async_runtime::spawn_blocking(move || importar_zona_en(&app.state::<AppState>(), Path::new(&origen)))
        .await
        .map_err(|e| format!("No se pudo importar la zona: {e}"))?
}

pub fn importar_zona_en(state: &AppState, origen: &Path) -> Result<ResumenImportacionZona, String> {
    // 1) Solo se mira: cada mapa se valida igual que al importarlo suelto, sin crear nada
    let mut validos = 0usize;
    let mut primer_fallo: Option<String> = None;
    let manifiesto = zona_exportada::recorrer(origen, |_, m, datos| {
        let valido = datos.and_then(|bytes| match mapa_exportado::leer(&bytes) {
            Some(Ok(_)) => Ok(()),
            Some(Err(e)) => Err(e),
            None => Err("El archivo no trae un mapa de OpenRoll".into()),
        });
        match valido {
            Ok(()) => validos += 1,
            Err(e) => {
                primer_fallo.get_or_insert_with(|| format!("«{}»: {e}", m.nombre));
            }
        }
    })?;
    if validos == 0 {
        return Err(format!("La zona no trae ningún mapa que se pueda importar{}", primer_fallo.map(|f| format!(" ({f})")).unwrap_or_default()));
    }

    // 2) La zona y sus mapas, uno a uno (el mapa se lee del archivo de origen: el fondo guardado ya no lleva el bloque)
    let carpeta = CarpetaTemporal::nueva()?;
    let zona = crear_zona_en(state, Some(if manifiesto.nombre.is_empty() { "Zona importada".to_string() } else { manifiesto.nombre.clone() }));
    let dir = state.almacen.dir().to_path_buf();
    let mut importados = 0usize;
    let mut fallidos: Vec<String> = Vec::new();
    // Un solo recorrido: cada mapa se importa según llega (los escribe `escribir` en el orden de la zona)
    zona_exportada::recorrer(origen, |i, m, datos| {
        let etiqueta = if m.nombre.is_empty() { format!("mapa {}", i + 1) } else { format!("«{}»", m.nombre) };
        let resultado = datos.and_then(|bytes| {
            let datos_mapa = match mapa_exportado::leer(&bytes) {
                Some(Ok(d)) => d,
                Some(Err(e)) => return Err(e),
                None => return Err("El archivo no trae un mapa de OpenRoll".to_string()),
            };
            let archivo = carpeta.0.join("mapa.webp");
            std::fs::write(&archivo, &bytes).map_err(|e| format!("No se pudo preparar el mapa: {e}"))?;
            let fondo = imagenes::importar(&dir, &archivo, imagenes::Uso::Mapa)?;
            let mapa = crear_mapa_en(state, zona.id, Some(fondo))?;
            // Rejilla, nombre y mazmorra; si esto falla el mapa queda con su imagen y la rejilla por defecto
            cargar_mapa_exportado_en(mapa.id, &datos_mapa, true, state)
                .map_err(|e| format!("se importó la imagen pero no su mazmorra ({e})"))?;
            Ok(())
        });
        match resultado {
            Ok(()) => importados += 1,
            Err(e) => fallidos.push(format!("{etiqueta}: {e}")),
        }
    })?;
    let zona = state.lock().zonas.iter().find(|z| z.id == zona.id).cloned().unwrap_or(zona);
    Ok(ResumenImportacionZona { zona, mapas_importados: importados, fallidos })
}

/// Cuántas ediciones de mazmorra se pueden deshacer.
const MAX_DESHACER_MAZMORRA: usize = 100;

/// Ctrl+Z en el modo creador: deshace la última edición de mazmorra de esta sesión (no los cambios de puertas del juego).
/// Devuelve el mapa como queda, o `None` si no hay nada que deshacer.
#[tauri::command]
pub fn deshacer_mazmorra(state: State<'_, AppState>) -> Result<Option<Mapa>, String> {
    deshacer_mazmorra_en(&state)
}

pub fn deshacer_mazmorra_en(state: &AppState) -> Result<Option<Mapa>, String> {
    pasar_por_el_historial(state, true)
}

/// Ctrl+Mayús+Z en el modo creador: rehace lo último que se deshizo. `None` si no hay nada que rehacer.
#[tauri::command]
pub fn rehacer_mazmorra(state: State<'_, AppState>) -> Result<Option<Mapa>, String> {
    rehacer_mazmorra_en(&state)
}

pub fn rehacer_mazmorra_en(state: &AppState) -> Result<Option<Mapa>, String> {
    pasar_por_el_historial(state, false)
}

/// Aplica lo último de la pila de deshacer (`deshaciendo`) o de la de rehacer, y deja su inverso en la otra.
fn pasar_por_el_historial(state: &AppState, deshaciendo: bool) -> Result<Option<Mapa>, String> {
    let mut est = state.lock();
    loop {
        let paso = if deshaciendo { est.deshacer_mazmorra.pop() } else { est.rehacer_mazmorra.pop() };
        let Some((id_mapa, cambios)) = paso else { return Ok(None) };
        let Some(mapa) = est.mapas.iter().find(|m| m.id == id_mapa) else {
            continue; // el mapa ya no existe (está en la papelera): se pasa a lo anterior
        };
        if !cambios.vacio() {
            let contrario = mazmorra::inverso(mapa, &cambios);
            registrar(&mut est, &state.almacen, DeltaPartida::MazmorraCambiada { id_mapa, cambios });
            let otra = if deshaciendo { &mut est.rehacer_mazmorra } else { &mut est.deshacer_mazmorra };
            otra.push((id_mapa, contrario));
            if otra.len() > MAX_DESHACER_MAZMORRA {
                otra.remove(0);
            }
        }
        return Ok(est.mapas.iter().find(|m| m.id == id_mapa).cloned());
    }
}

/// Abre o cierra la puerta de ese borde (con todos los bordes de puerta seguidos a él). Devuelve el mapa como queda. Si la puerta tiene
/// CANDADO, el host (este comando) solo se lo quita: queda cerrada y como una puerta normal; un jugador nunca la abre ni la desbloquea
/// (`alternar_puerta_de_jugador_en`).
#[tauri::command]
pub fn alternar_puerta(id_mapa: u16, borde: Borde, state: State<'_, AppState>) -> Result<Mapa, String> {
    alternar_puerta_en(id_mapa, borde, &state)
}

pub fn alternar_puerta_en(id_mapa: u16, borde: Borde, state: &AppState) -> Result<Mapa, String> {
    alternar_puerta_con(id_mapa, borde, true, state)
}

/// Lo que ejecuta el host cuando un JUGADOR pide abrir o cerrar una puerta: con candado es un error, no un desbloqueo.
pub fn alternar_puerta_de_jugador_en(id_mapa: u16, borde: Borde, state: &AppState) -> Result<Mapa, String> {
    alternar_puerta_con(id_mapa, borde, false, state)
}

fn alternar_puerta_con(id_mapa: u16, borde: Borde, puede_desbloquear: bool, state: &AppState) -> Result<Mapa, String> {
    let mut est = state.lock();
    let mapa = est.mapas.iter().find(|m| m.id == id_mapa).ok_or("Ese mapa no existe")?;
    if puede_desbloquear && mazmorra::tiene_candado(mapa, borde) {
        let cambios = mazmorra::resolver(mapa, &EdicionMazmorra::Candado { bordes: vec![borde], candado: false })?;
        if !cambios.vacio() {
            registrar(&mut est, &state.almacen, DeltaPartida::MazmorraCambiada { id_mapa, cambios });
        }
        return est.mapas.iter().find(|m| m.id == id_mapa).cloned().ok_or_else(|| "Ese mapa no existe".into());
    }
    let (bordes, abierta) = mazmorra::resolver_puerta(mapa, borde)?;
    registrar(&mut est, &state.almacen, DeltaPartida::PuertaAlternada { id_mapa, bordes, abierta });
    est.mapas.iter().find(|m| m.id == id_mapa).cloned().ok_or_else(|| "Ese mapa no existe".into())
}

/// Un jugador que no existe y no tiene fichas: «Vista jugador» del host mira como él (lo común a todos los jugadores).
/// Nunca se registra (los ids de jugador van de 1 a `MAX_JUGADORES`).
pub const ID_ESPECTADOR: crate::tablero_general::modelos::IdJugador = u16::MAX;

/// Lo que ven los jugadores, para «Vista jugador» del host: los mapas compartidos (con la mazmorra como la ven: niebla,
/// explorado…), las zonas que los tienen y qué instancias tienen a la vista.
#[derive(serde::Serialize, Debug)]
pub struct VistaJugadores {
    pub zonas: Vec<u16>,
    pub mapas: Vec<Mapa>,
    pub instancias: Vec<u16>,
}

/// Solo lee (host): ver `VistaJugadores`.
#[tauri::command]
pub fn obtener_vista_jugadores(state: State<'_, AppState>) -> VistaJugadores {
    vista_jugadores_en(&state.lock())
}

pub fn vista_jugadores_en(est: &EstadoPartida) -> VistaJugadores {
    use crate::tablero_general::visibilidad;
    let mapas = visibilidad::mapas_con_niebla(ID_ESPECTADOR, est);
    let compartidos: Vec<u16> = mapas.iter().map(|m| m.id).collect();
    VistaJugadores {
        zonas: visibilidad::zonas_para(ID_ESPECTADOR, &est.zonas, &est.mapas).iter().map(|z| z.id).collect(),
        instancias: visibilidad::instancias_a_la_vista(ID_ESPECTADOR, est, &compartidos).iter().map(|i| i.id_instancia).collect(),
        mapas,
    }
}

/// Ids de los mapas que ven los jugadores.
pub fn mapas_compartidos(est: &EstadoPartida) -> Vec<u16> {
    est.mapas.iter().filter(|m| m.compartido).map(|m| m.id).collect()
}

/// Manda el mapa a la papelera con las instancias que tenía (se puede restaurar con Ctrl+Z).
#[tauri::command]
pub fn borrar_mapa(mapa: Mapa, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    let delta = papelera::borrar_mapa(&est, mapa.id)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

// ========================================================
// AVISOS DEL TABLERO (efímeros)
// ========================================================

/// El host ha hecho un ping o ha movido su recorrido en el tablero (ver `AvisoTablero`). Un aviso no es un
/// delta (no se aplica al estado ni se guarda): su propio tablero ya lo ha dibujado, y esto lo envía a los
/// jugadores si es de un mapa que ven (`Red::difundir`). FUTURA RED: al RECIBIR uno de un jugador, se
/// emitirá al front el evento de Tauri "aviso-tablero" con el mismo contenido (src/lib/avisosTablero.ts).
#[tauri::command]
pub fn avisar_tablero(aviso: AvisoTablero, state: State<'_, AppState>) -> Result<(), String> {
    let mut aviso = aviso;
    let compartidos = {
        let est = state.lock();
        // Mover una instancia OCULTA no debe enseñar su camino a los jugadores
        if let AvisoTablero::Arrastre { piezas, .. } = &mut aviso {
            piezas.retain(|p| !est.instancias_activas.iter().any(|i| i.id_instancia == p.id_instancia && i.oculto));
            // Ni el de una que los jugadores no tienen a la vista (niebla de una mazmorra, oscuridad)
            piezas.retain(|p| {
                est.instancias_activas.iter().find(|i| i.id_instancia == p.id_instancia).is_none_or(|i| {
                    let mapa = i.id_mapa.and_then(|m| est.mapas.iter().find(|x| x.id == m));
                    let v = mapa.and_then(|m| crate::tablero_general::vision::de_mapa(&est, m));
                    crate::tablero_general::vision::instancia_a_la_vista(i, v.as_ref())
                })
            });
            if piezas.is_empty() {
                return Ok(());
            }
        }
        match aviso.id_mapa() {
            Some(id) => aviso.validar(est.mapas.iter().find(|m| m.id == id).ok_or("Ese mapa no existe")?)?,
            None => {
                let ids: Vec<u16> = est.instancias_activas.iter().map(|i| i.id_instancia).collect();
                aviso.validar_foco(&ids)?;
            }
        }
        mapas_compartidos(&est)
    };
    state.red.difundir(&aviso, &compartidos);
    Ok(())
}

// ========================================================
// IMÁGENES
// ========================================================

/// Directorio de datos de la app. El front lo usa para construir la URL de las imágenes
/// guardadas como ruta relativa (ver src/lib/imagenes.ts).
#[tauri::command]
pub fn obtener_dir_datos(state: State<'_, AppState>) -> String {
    state.almacen.dir().to_string_lossy().into_owned()
}

/// Copia la imagen elegida por el usuario al directorio de datos y devuelve su ruta relativa.
/// `uso` ("mapa" o "ficha") decide qué formatos se aceptan.
/// `uso` ("mapa" o "ficha") decide qué formatos se aceptan.
/// Es `async` + `spawn_blocking` para que copiar un archivo grande no congele la interfaz.
#[tauri::command]
pub async fn importar_imagen(origen: String, uso: imagenes::Uso, state: State<'_, AppState>) -> Result<String, String> {
    let dir = state.almacen.dir().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || imagenes::importar(&dir, Path::new(&origen), uso))
        .await
        .map_err(|e| format!("La importación falló: {e}"))?
}

// ========================================================
// FICHAS (entidades)
// ========================================================

/// Una ficha NUEVA recibe su id real en cuanto se pulsa «Añadir ficha» (o se arrastra una imagen),
/// aunque todavía no exista en el banco. Así sus archivos viven desde el primer momento en su carpeta
/// definitiva `archivos/entidad_<id>/` y no hay carpeta «temp» compartida.
///  * Guardar  -> `crear_entidad`, que la añade al banco con ese mismo id.
///  * Cancelar -> `cancelar_borrador_entidad`, que borra la carpeta y la reserva.
#[tauri::command]
pub fn iniciar_borrador_entidad(
    zona_id: u16,
    foto_url: Option<String>,
    state: State<'_, AppState>,
) -> Result<Entidad, String> {
    iniciar_borrador_entidad_en(zona_id, foto_url, &state)
}

/// Lo que hace `iniciar_borrador_entidad`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn iniciar_borrador_entidad_en(zona_id: u16, foto_url: Option<String>, state: &AppState) -> Result<Entidad, String> {
    let est = state.lock();
    let mut reservas = state.reservas();

    if !est.zonas.iter().any(|z| z.id == zona_id) {
        return Err("Crea primero una zona para poder añadir fichas".into());
    }
    if let Some(f) = foto_url.as_deref().filter(|f| !f.trim().is_empty()) {
        archivos::ruta_segura(&state.almacen.dir(), f, &["imagenes"])?;
    }

    let id = recursos::siguiente_id_entidad(&est, &reservas);
    reservas.insert(id);

    // Si quedó una carpeta de una ficha que nunca se guardó (cierre brusco), este id está libre
    // y esos archivos no son de nadie: se limpia aquí, en el único momento en que es seguro.
    archivos::borrar_carpeta_entidad(&state.almacen.dir(), id);

    // Los archivos de texto con los que nace toda ficha del conjunto (se crean ya en su carpeta: cancelar la ficha la borra entera)
    let mut adjuntos: Vec<Option<String>> = Vec::new();
    for a in &est.archivos_texto_defecto {
        match archivos::crear_texto_con_nombre(&state.almacen.dir(), id, &a.nombre, &a.contenido) {
            Ok(ruta) => adjuntos.push(Some(ruta)),
            Err(e) => {
                archivos::borrar_carpeta_entidad(&state.almacen.dir(), id);
                reservas.remove(&id);
                return Err(e);
            }
        }
    }

    // Sin valores todavía: normalizar pone el de por defecto de cada parámetro
    let mut parametros = Vec::new();
    normalizar_parametros(&est.definiciones_parametros, &mut parametros);
    let mut variables = Vec::new();
    normalizar_variables(&est.definiciones_variables, &mut variables);
    let mut ficha = Entidad {
        id,
        nombre: "Nueva Ficha".into(),
        tipo: TipoEntidad::Enemigo,
        parametros,
        variables,
        pasos_valor: vec![],
        cuerpo: Cuerpo::Pequenio,
        zona_id,
        foto_url,
        miniatura_url: None,
        foto_encuadre: Default::default(),
        archivos_adjuntos: adjuntos,
        es_unico: false, vision: 0, plantilla_id: None, actuales: vec![], luz: 0,
        propietarios: vec![],
    };
    // Los parámetros calculados nacen ya con el valor que dan las variables de por defecto
    variables::recalcular_parametros(&est.definiciones_parametros, &est.definiciones_variables, &mut ficha);
    Ok(ficha)
}

/// Cancela una ficha nueva: libera su id, borra su carpeta y descarta lo creado en la sesión
/// (la foto, etc.) siempre que la partida no lo use.
#[tauri::command]
pub fn cancelar_borrador_entidad(id: u16, rutas: Vec<String>, state: State<'_, AppState>) {
    cancelar_borrador_entidad_en(id, rutas, &state)
}

/// Lo que hace `cancelar_borrador_entidad`, con el estado ya en la mano.
pub fn cancelar_borrador_entidad_en(id: u16, rutas: Vec<String>, state: &AppState) {
    let est = state.lock();
    let mut reservas = state.reservas();

    if reservas.remove(&id) && !est.banco_entidades.iter().any(|e| e.id == id) {
        archivos::borrar_carpeta_entidad(&state.almacen.dir(), id);
    }
    recursos::descartar(&state.almacen.dir(), &est, &rutas);
}

/// Descarta archivos o imágenes creados durante una edición (al cancelar, o los que sobran al
/// guardar). Nunca borra nada que la partida esté usando.
#[tauri::command]
pub fn descartar_archivos_borrador(rutas: Vec<String>, state: State<'_, AppState>) {
    descartar_archivos_borrador_en(rutas, &state)
}

/// Lo que hace `descartar_archivos_borrador`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn descartar_archivos_borrador_en(rutas: Vec<String>, state: &AppState) {
    let est = state.lock();
    recursos::descartar(&state.almacen.dir(), &est, &rutas);
}

/// Comprueba los parámetros de una ficha YA normalizada (uno por definición, en su orden).
fn validar_parametros(defs: &[DefinicionParametro], parametros: &[Parametro]) -> Result<(), String> {
    for (d, p) in defs.iter().zip(parametros) {
        if !p.valor.mismo_tipo(&d.valor_por_defecto) {
            return Err(format!("{}: el valor no es del tipo correcto", d.clave));
        }
        if d.tiene_maximo && !matches!(d.valor_por_defecto, ValorParametro::Numero(_)) {
            return Err(format!("{}: solo un número puede tener máximo", d.clave));
        }
        if matches!(p.valor, ValorParametro::Numero(n) if n < 0) {
            return Err(format!("{}: no puede ser negativo", d.clave));
        }
    }
    Ok(())
}

/// Topes de lo que se escribe en una ficha (también llegan de los jugadores: sin ellos cada guardado podría
/// meter medio mega en el log de deltas).
pub const MAX_NOMBRE_FICHA: usize = 100;
pub const MAX_TEXTO_PARAMETRO: usize = 2000;
pub const MAX_ADJUNTOS_FICHA: usize = 50;
/// Tope de la visión de una ficha, en metros.
pub const MAX_VISION: u16 = 10_000;

fn validar_entidad(est: &EstadoPartida, dir: &Path, e: &Entidad) -> Result<(), String> {
    if e.nombre.trim().is_empty() {
        return Err("La ficha necesita un nombre".into());
    }
    if e.nombre.chars().count() > MAX_NOMBRE_FICHA {
        return Err(format!("El nombre de la ficha no puede pasar de {MAX_NOMBRE_FICHA} caracteres"));
    }
    if e.nombre.chars().any(jugadores::caracter_enganoso) {
        return Err("El nombre de la ficha tiene caracteres no permitidos".into());
    }
    for (d, p) in est.definiciones_parametros.iter().zip(&e.parametros) {
        if matches!(&p.valor, ValorParametro::Texto(t) if t.chars().count() > MAX_TEXTO_PARAMETRO) {
            return Err(format!("{}: el texto no puede pasar de {MAX_TEXTO_PARAMETRO} caracteres", d.clave));
        }
    }
    let adjuntos: Vec<&String> = e.archivos_adjuntos.iter().flatten().collect();
    if adjuntos.len() > MAX_ADJUNTOS_FICHA {
        return Err(format!("Una ficha no puede tener más de {MAX_ADJUNTOS_FICHA} archivos"));
    }
    if adjuntos.iter().filter(|r| r.to_lowercase().ends_with(".txt")).count() > archivos::MAX_ARCHIVOS_TEXTO {
        return Err(format!("Una ficha no puede tener más de {} archivos de texto", archivos::MAX_ARCHIVOS_TEXTO));
    }
    if adjuntos.iter().collect::<std::collections::HashSet<_>>().len() != adjuntos.len() {
        return Err("Hay un archivo adjunto repetido".into());
    }
    validar_parametros(&est.definiciones_parametros, &e.parametros)?;
    variables::validar_valores(&est.definiciones_variables, &e.variables)?;
    if let Cuerpo::Grande(dim) = &e.cuerpo {
        if dim.len() != 2 || dim.iter().any(|&d| d == 0) {
            return Err("El tamaño del cuerpo no es válido".into());
        }
    }
    // La identidad de plantilla: un UUID (o parecido) que escribe la plantilla; nada de texto libre
    if let Some(id) = &e.plantilla_id {
        if !(8..=64).contains(&id.len()) || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("La identidad de la plantilla no es válida".into());
        }
    }
    if e.vision > MAX_VISION {
        return Err(format!("La visión no puede pasar de {MAX_VISION} metros"));
    }
    if !est.zonas.iter().any(|z| z.id == e.zona_id) {
        return Err("La zona de la ficha ya no existe".into());
    }
    if let Some(f) = e.foto_url.as_deref().filter(|f| !f.trim().is_empty()) {
        archivos::ruta_segura(dir, f, &["imagenes"])?;
    }
    if !e.foto_encuadre.es_valido() {
        return Err("El encuadre de la foto no es válido".into());
    }
    for a in e.archivos_adjuntos.iter().flatten() {
        archivos::ruta_segura(dir, a, &["archivos"])?;
    }
    jugadores::validar_propietarios(est, &e.propietarios)?;
    Ok(())
}

/// Añade al banco una ficha iniciada con `iniciar_borrador_entidad` (su id ya es el definitivo).
#[tauri::command]
pub fn crear_entidad(entidad: Entidad, state: State<'_, AppState>) -> Result<Entidad, String> {
    crear_entidad_en(entidad, &state)
}

/// Lo que hace `crear_entidad`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn crear_entidad_en(mut entidad: Entidad, state: &AppState) -> Result<Entidad, String> {
    let mut est = state.lock();
    let mut reservas = state.reservas();

    if !reservas.contains(&entidad.id) {
        return Err("Esta ficha no se inició con «Añadir ficha»".into());
    }
    if est.banco_entidades.iter().any(|e| e.id == entidad.id) {
        return Err("Esta ficha ya está guardada".into());
    }
    normalizar_parametros(&est.definiciones_parametros, &mut entidad.parametros);
    normalizar_variables(&est.definiciones_variables, &mut entidad.variables);
    variables::recalcular_parametros(&est.definiciones_parametros, &est.definiciones_variables, &mut entidad);
    entidad.pasos_valor.clear(); // solo los cambia `poner_paso_valor`
    entidad.luz = 0; // solo la cambian `poner_luz` y `poner_luz_ficha`
    instancias::normalizar_actuales(&est.definiciones_parametros, &mut entidad, &[]);
    validar_entidad(&est, &state.almacen.dir(), &entidad)?;
    entidad.miniatura_url = None; // solo la pone `guardar_miniatura_ficha`

    reservas.remove(&entidad.id);
    registrar(&mut est, &state.almacen, DeltaPartida::EntidadCreada(entidad.clone()));
    liberar_plantilla_id(&mut est, &state.almacen, entidad.id, entidad.plantilla_id.as_deref());
    Ok(entidad)
}

/// La identidad de plantilla (`Entidad.plantilla_id`) es de UNA sola ficha: la última que la recibe (un archivo se importó como ficha
/// nueva, o sobre otra) se queda con ella y la anterior la pierde. Así el archivo apunta siempre a la ficha que el usuario espera.
fn liberar_plantilla_id(est: &mut EstadoPartida, almacen: &Almacen, conserva: u16, uuid: Option<&str>) {
    let Some(uuid) = uuid else { return };
    let otras: Vec<u16> =
        est.banco_entidades.iter().filter(|e| e.id != conserva && e.plantilla_id.as_deref() == Some(uuid)).map(|e| e.id).collect();
    for id in otras {
        registrar(est, almacen, DeltaPartida::EntidadCambiada { id, cambios: vec![crate::tablero_general::cambios_entidad::CambioEntidad::PlantillaId(None)] });
    }
}

/// Guarda los cambios de una ficha. El front manda la ficha entera, pero el delta (`EntidadCambiada`) solo
/// lleva los campos que cambiaron; sin cambios no se registra nada. Los adjuntos que ya no están en la
/// lista se borran solos (recursos.rs).
#[tauri::command]
pub fn modificar_entidad(entidad: Entidad, state: State<'_, AppState>) -> Result<(), String> {
    modificar_entidad_en(entidad, &state)
}

/// Lo que hace `modificar_entidad`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn modificar_entidad_en(mut entidad: Entidad, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();

    let Some(guardada) = est.banco_entidades.iter().find(|e| e.id == entidad.id) else {
        return Err("La ficha ya no existe (¿se borró su zona?)".into());
    };
    // La miniatura propia es de Rust (la cambia `guardar_miniatura_ficha`): se conserva la guardada, y si
    // la foto es otra deja de valer (era un recorte de la anterior): se vuelve a la automática, centrada.
    if entidad.foto_url == guardada.foto_url {
        entidad.miniatura_url = guardada.miniatura_url.clone();
    } else {
        entidad.miniatura_url = None;
    }
    normalizar_parametros(&est.definiciones_parametros, &mut entidad.parametros);
    normalizar_variables(&est.definiciones_variables, &mut entidad.variables);
    variables::recalcular_parametros(&est.definiciones_parametros, &est.definiciones_variables, &mut entidad);
    // La luz actual es de Rust: se conserva la guardada (y una ficha que no es única no la tiene)
    entidad.luz = if entidad.es_unico { est.banco_entidades.iter().find(|e| e.id == entidad.id).map_or(0, |e| e.luz) } else { 0 };
    // Los pasos de − / + son de Rust (los cambia `poner_paso_valor`): se conservan los guardados
    entidad.pasos_valor = est.banco_entidades.iter().find(|e| e.id == entidad.id).map(|e| e.pasos_valor.clone()).unwrap_or_default();
    // Una ficha única: los valores actuales que NO manda el front se conservan como están ahora: los de su instancia, si la tiene, o los
    // guardados en la ficha. La ventana de la ficha solo manda los que el usuario cambió en ella, así guardar nunca devuelve la vida a lo
    // que había cuando se abrió (la pudo cambiar la rueda, una tirada arrastrada o el dueño mientras tanto). Si acaba de hacerse única,
    // sin instancia, empiezan en el máximo.
    let de_instancia = est
        .instancias_activas
        .iter()
        .find(|i| i.base.id == entidad.id)
        .map(|i| i.valores_actuales.clone())
        .unwrap_or_else(|| guardada.actuales.clone());
    instancias::normalizar_actuales(&est.definiciones_parametros, &mut entidad, &de_instancia);
    validar_entidad(&est, &state.almacen.dir(), &entidad)?;

    let Some(delta) = delta_de_cambios(&est, &entidad) else { return Ok(()) };
    registrar(&mut est, &state.almacen, delta);
    liberar_plantilla_id(&mut est, &state.almacen, entidad.id, entidad.plantilla_id.as_deref());
    Ok(())
}

/// El delta que deja la ficha guardada como `entidad` (ya normalizada y validada): solo los campos que
/// cambian. `None` si no cambia nada o la ficha ya no existe.
fn delta_de_cambios(est: &EstadoPartida, entidad: &Entidad) -> Option<DeltaPartida> {
    let guardada = est.banco_entidades.iter().find(|e| e.id == entidad.id)?;
    let cambios = cambios_entidad::entre(guardada, entidad);
    (!cambios.is_empty()).then(|| DeltaPartida::EntidadCambiada { id: entidad.id, cambios })
}

/// Manda una ficha a la papelera con sus instancias (se usa la guardada, no la que manda el front).
/// Su foto y sus adjuntos siguen en disco hasta que se vacíe la papelera.
#[tauri::command]
pub fn borrar_entidad(entidad: Entidad, state: State<'_, AppState>) -> Result<(), String> {
    borrar_entidades(vec![entidad.id], state)
}

/// Manda varias fichas a la papelera de una vez (Supr con varias seleccionadas): un Ctrl+Z las devuelve todas.
#[tauri::command]
pub fn borrar_entidades(ids: Vec<u16>, state: State<'_, AppState>) -> Result<(), String> {
    let mut est = state.lock();
    let delta = papelera::borrar_entidades(&est, &ids)?;
    registrar(&mut est, &state.almacen, delta);
    Ok(())
}

/// Ctrl+Z: devuelve el último grupo de la papelera. `None` si no había nada que restaurar.
#[tauri::command]
pub fn restaurar_papelera(state: State<'_, AppState>) -> Result<Option<papelera::Restaurado>, String> {
    let mut est = state.lock();
    let Some((delta, restaurado)) = papelera::restaurar(&est)? else { return Ok(None) };
    registrar(&mut est, &state.almacen, delta);
    Ok(Some(restaurado))
}

/// Vacía la papelera (con el lock cogido): se liberan sus imágenes, miniaturas y adjuntos (recursos.rs)
/// y la carpeta de cada ficha que se va. Solo al cerrar la aplicación o al salir de la partida.
fn vaciar_papelera(est: &mut EstadoPartida, almacen: &Almacen) {
    if est.papelera.is_empty() && est.imagenes_sustituidas.is_empty() {
        return;
    }
    let fichas = papelera::ids_entidades(est);
    registrar(est, almacen, DeltaPartida::PapeleraVaciada);
    for id in fichas.into_iter().filter(|id| !est.banco_entidades.iter().any(|e| e.id == *id)) {
        archivos::borrar_carpeta_entidad(&almacen.dir(), id);
    }
}

/// Al cerrar la ventana principal: se vacía la papelera y se guarda la partida.
pub fn cerrar_partida(state: &AppState) {
    // Los jugadores reciben «sala cerrada» (se espera un instante a que les llegue) y luego el túnel se para
    tauri::async_runtime::block_on(state.red.cerrar_avisando());
    let mut est = state.lock();
    vaciar_papelera(&mut est, &state.almacen);
    if let Err(e) = estado::compactar(&state.almacen, &est) {
        eprintln!("[partida] {e}");
    }
}

// ========================================================
// ARCHIVOS ADJUNTOS
// ========================================================

/// Solo se pueden adjuntar archivos a una ficha que existe o que se está creando.
fn comprobar_ficha_usable(state: &AppState, id: u16) -> Result<(), String> {
    let est = state.lock();
    let reservas = state.reservas();
    if est.banco_entidades.iter().any(|e| e.id == id) || reservas.contains(&id) {
        Ok(())
    } else {
        Err("La ficha no existe".into())
    }
}

#[tauri::command]
pub async fn importar_archivo(
    adjunto: ArchivoAdjunto,
    origen: String,
    state: State<'_, AppState>,
) -> Result<ArchivoAdjunto, String> {
    comprobar_ficha_usable(&state, adjunto.entidad_archivo.id)?;
    let dir = state.almacen.dir().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        archivos::importar(&dir, adjunto.entidad_archivo, Path::new(&origen))
    })
    .await
    .map_err(|e| format!("Fallo al importar archivo: {e}"))?
}

/// Adjunta a una ficha una imagen que llega en memoria como base64 (la que trae una plantilla HTML): se valida, se convierte a WebP si se
/// puede y se guarda en la carpeta de la ficha. Solo del host; un jugador usa `AdjuntarImagen` (sube la imagen y luego la adjunta).
#[tauri::command]
pub fn adjuntar_imagen_base64(entidad: Entidad, nombre: String, datos: String, state: State<'_, AppState>) -> Result<ArchivoAdjunto, String> {
    use base64::Engine;
    // Antes de decodificar: el base64 de 8 MiB son ~11 MB de texto
    if datos.len() > crate::tablero_general::imagenes::MAX_BYTES_SUBIDA / 3 * 4 + 8 {
        return Err("La imagen es demasiado grande".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(datos.trim()).map_err(|_| "La imagen está dañada".to_string())?;
    adjuntar_imagen_en(entidad, &nombre, &bytes, &state).map(|(a, _)| a)
}

/// Lo que hacen `adjuntar_imagen_base64` y la petición `AdjuntarImagen` de un jugador. Devuelve también los bytes guardados.
pub fn adjuntar_imagen_en(entidad: Entidad, nombre: &str, bytes: &[u8], state: &AppState) -> Result<(ArchivoAdjunto, u64), String> {
    comprobar_ficha_usable(state, entidad.id)?;
    archivos::importar_bytes_imagen(&state.almacen.dir(), entidad, bytes, nombre)
}

#[tauri::command]
pub fn crear_documento_texto(entidad: Entidad, state: State<'_, AppState>) -> Result<ArchivoAdjunto, String> {
    crear_documento_texto_en(entidad, &state)
}

/// Lo que hace `crear_documento_texto`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn crear_documento_texto_en(entidad: Entidad, state: &AppState) -> Result<ArchivoAdjunto, String> {
    comprobar_ficha_usable(&state, entidad.id)?;
    archivos::crear_documento_texto(&state.almacen.dir(), entidad)
}

#[tauri::command]
pub fn guardar_archivo_texto(adjunto: ArchivoAdjunto,
    contenido: String, state: State<'_, AppState>) -> Result<ArchivoAdjunto, String> {
    guardar_archivo_texto_en(adjunto, contenido, &state)
}

/// Lo que hace `guardar_archivo_texto`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn guardar_archivo_texto_en(adjunto: ArchivoAdjunto,
    contenido: String, state: &AppState) -> Result<ArchivoAdjunto, String> {
    archivos::guardar_texto(&state.almacen.dir(), adjunto, &contenido)
}

#[tauri::command]
pub fn leer_archivo_texto(ruta_relativa: String, state: State<'_, AppState>) -> Result<String, String> {
    leer_archivo_texto_en(ruta_relativa, &state)
}

/// Lo que hace `leer_archivo_texto`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn leer_archivo_texto_en(ruta_relativa: String, state: &AppState) -> Result<String, String> {
    archivos::leer_texto(&state.almacen.dir(), &ruta_relativa)
}

/// Un archivo que la partida guardada ya usa se COPIA con el nombre nuevo (el original se libera
/// solo si se guarda la ficha, y no se toca si se cancela). Uno creado en esta edición se mueve.
#[tauri::command]
pub fn renombrar_archivo_adjunto(adjunto: ArchivoAdjunto,
    nuevo_nombre: String, state: State<'_, AppState>) -> Result<ArchivoAdjunto, String> {
    renombrar_archivo_adjunto_en(adjunto, nuevo_nombre, &state)
}

/// Lo que hace `renombrar_archivo_adjunto`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn renombrar_archivo_adjunto_en(adjunto: ArchivoAdjunto,
    nuevo_nombre: String, state: &AppState) -> Result<ArchivoAdjunto, String> {
    let copiar = {
        let est = state.lock();
        recursos::esta_referenciada(&est, &adjunto.ruta)
    };
    archivos::renombrar(&state.almacen.dir(), adjunto, &nuevo_nombre, copiar)
}

/// Tipos que nunca se abren con el sistema desde la app (podrían ejecutar código).
const NO_ABRIR: [&str; 32] = [
    "exe", "bat", "cmd", "com", "scr", "msi", "msp", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta",
    "cpl", "jar", "lnk", "url", "reg", "dll", "sh", "app", "appimage", "pif", "gadget", "msc", "scf", "apk", "bin", "run",
];

#[tauri::command]
pub fn abrir_archivo_en_sistema(
    app: tauri::AppHandle,
    ruta_relativa: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let path = archivos::ruta_segura(&state.almacen.dir(), &ruta_relativa, &["archivos"])?;
    if !path.is_file() {
        return Err("El archivo no existe".into());
    }
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if NO_ABRIR.contains(&extension.as_str()) {
        return Err(format!("Por seguridad no se abren archivos .{extension} desde la aplicación"));
    }

    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("No se pudo abrir el archivo: {e}"))
}

// ========================================================
// MINIATURAS
// ========================================================

/// Ruta relativa de la miniatura WebP de una imagen (se genera la primera vez), o `None` si esa
/// imagen no se puede reducir y hay que usar la original. `tipo`: "ficha" o "mapa".
#[tauri::command]
pub async fn obtener_miniatura(
    ruta: String,
    tipo: String,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let tipo = Tipo::desde_texto(&tipo).ok_or("Tipo de miniatura desconocido")?;
    let dir = state.almacen.dir().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || miniaturas::asegurar(&dir, &ruta, tipo))
        .await
        .map_err(|e| format!("No se pudo generar la miniatura: {e}"))?
}

/// Guarda la miniatura propia de una ficha: el front recorta la foto con el encuadre del editor y manda el
/// WebP ya hecho; el archivo se guarda tal cual y el cambio entra como delta (`MiniaturaFichaCambiada`),
/// con lo que queda en el log y en el snapshot, y recursos.rs borra la miniatura anterior.
#[tauri::command]
pub fn guardar_miniatura_ficha(id: u16, datos: Vec<u8>, state: State<'_, AppState>) -> Result<(), String> {
    guardar_miniatura_ficha_en(id, datos, &state)
}

/// Lo que hace `guardar_miniatura_ficha`, con el estado ya en la mano (así también lo ejecuta el host a petición de un jugador).
pub fn guardar_miniatura_ficha_en(id: u16, datos: Vec<u8>, state: &AppState) -> Result<(), String> {
    let mut est = state.lock();
    if !est.banco_entidades.iter().any(|e| e.id == id) {
        return Err("La ficha no existe".into());
    }
    let ruta = miniaturas::guardar_de_ficha(&state.almacen.dir(), id, &datos)?;
    registrar(&mut est, &state.almacen, DeltaPartida::MiniaturaFichaCambiada { id, ruta: Some(ruta) });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con_valores(valores: [ValorParametro; 4]) -> Vec<Parametro> {
        let defs = parametros_por_defecto();
        defs.iter()
            .zip(valores)
            .map(|(d, valor)| Parametro { id_definicion: d.id, valor, publico: false })
            .collect()
    }

    #[test]
    fn validar_parametros_acepta_los_de_serie_y_rechaza_tipos_y_negativos() {
        use ValorParametro::{Numero, Texto};
        let defs = parametros_por_defecto();
        assert!(validar_parametros(&defs, &con_valores([Numero(10), Numero(0), Numero(6), Numero(1)])).is_ok());
        assert_eq!(
            validar_parametros(&defs, &con_valores([Numero(10), Texto("x".into()), Numero(6), Numero(1)])),
            Err("Armadura: el valor no es del tipo correcto".into())
        );
        assert_eq!(
            validar_parametros(&defs, &con_valores([Numero(10), Numero(1), Numero(-1), Numero(1)])),
            Err("Velocidad: no puede ser negativo".into())
        );
    }

    fn ficha_valida(propietarios: Vec<IdJugador>) -> Entidad {
        let mut parametros = Vec::new();
        normalizar_parametros(&parametros_por_defecto(), &mut parametros);
        Entidad {
            id: 1,
            nombre: "Orco".into(),
            tipo: TipoEntidad::Enemigo,
            parametros,
            variables: vec![], pasos_valor: vec![], cuerpo: Cuerpo::Pequenio,
            zona_id: 1,
            foto_url: None,
            miniatura_url: None,
            foto_encuadre: Default::default(),
            archivos_adjuntos: vec![],
            es_unico: false, vision: 0, plantilla_id: None, actuales: vec![], luz: 0,
            propietarios,
        }
    }

    fn estado_con_jugadores() -> EstadoPartida {
        let mut est = EstadoPartida::default();
        est.zonas = vec![Zona { id: 1, nombre: "Z".into(), orden: 0 }];
        est.jugadores = vec![Jugador { id: 1, nombre: "Ana".into() }];
        est
    }

    #[test]
    fn una_ficha_solo_puede_ser_de_jugadores_registrados() {
        let est = estado_con_jugadores();
        let dir = Path::new("datos");
        assert!(validar_entidad(&est, dir, &ficha_valida(vec![])).is_ok());
        assert!(validar_entidad(&est, dir, &ficha_valida(vec![1])).is_ok());
        for malos in [vec![7], vec![1, 1], vec![ID_HOST]] {
            assert!(validar_entidad(&est, dir, &ficha_valida(malos.clone())).is_err(), "{malos:?}");
        }
    }

    #[test]
    fn guardar_una_ficha_solo_registra_lo_que_cambia() {
        let mut est = estado_con_jugadores();
        est.banco_entidades = vec![ficha_valida(vec![])];

        assert!(delta_de_cambios(&est, &ficha_valida(vec![])).is_none(), "sin cambios no hay delta");

        let mut nueva = ficha_valida(vec![1]);
        nueva.nombre = "Orco jefe".into();
        let Some(DeltaPartida::EntidadCambiada { id, cambios }) = delta_de_cambios(&est, &nueva) else { panic!() };
        assert_eq!(id, 1);
        assert_eq!(
            cambios,
            vec![cambios_entidad::CambioEntidad::Nombre("Orco jefe".into()), cambios_entidad::CambioEntidad::Propietarios(vec![1])]
        );
        assert!(delta_de_cambios(&est, &Entidad { id: 9, ..nueva }).is_none(), "una ficha que ya no existe");
    }

    #[test]
    fn un_parametro_de_texto_no_puede_tener_maximo() {
        let defs = vec![DefinicionParametro {
            id: 9,
            clave: "Apodo".into(),
            valor_por_defecto: ValorParametro::Texto(String::new()),
            tiene_maximo: true,
            representar_mapa: None,
            visibilidad: Visibilidad::Variable,
            unidad: None,
            atenuar_si_negativo: false,
            calculo: None,
        }];
        let ps = vec![Parametro { id_definicion: 9, valor: ValorParametro::Texto("Bob".into()), publico: false }];
        assert!(validar_parametros(&defs, &ps).is_err());
    }
}

#[cfg(test)]
mod tests_definiciones {
    use super::*;

    fn nueva(clave: &str) -> DefinicionParametro {
        DefinicionParametro {
            id: 0,
            clave: clave.into(),
            valor_por_defecto: ValorParametro::Numero(1),
            tiene_maximo: false,
            representar_mapa: None,
            visibilidad: Visibilidad::Variable,
            unidad: None,
            atenuar_si_negativo: false,
            calculo: None,
        }
    }

    #[test]
    fn validar_definicion_rechaza_nombres_repetidos_vacios_y_combinaciones_absurdas() {
        let defs = parametros_por_defecto();
        assert!(validar_definicion(&defs, &nueva("Cordura")).is_ok());
        assert!(validar_definicion(&defs, &nueva("  ")).is_err());
        assert!(validar_definicion(&defs, &nueva(" vida ")).is_err(), "repetido sin mirar mayúsculas ni espacios");
        // Se escriben en el chat como `@nombre` hasta el siguiente operador: no pueden llevar ninguno
        for malo in ["Bono+1", "Daño-fuego", "A*B", "X<Y", "Z>1", "Igual=", "Tiro vs magia", "VS"] {
            assert!(validar_definicion(&defs, &nueva(malo)).is_err(), "{malo}");
        }
        assert!(validar_definicion(&defs, &nueva("Rango del arco")).is_ok(), "espacios, sí");
        assert!(validar_definicion(&defs, &nueva("Versus")).is_ok(), "«vs» solo como palabra suelta");

        let texto_con_maximo = DefinicionParametro {
            valor_por_defecto: ValorParametro::Texto("x".into()),
            tiene_maximo: true,
            ..nueva("Apodo")
        };
        assert!(validar_definicion(&defs, &texto_con_maximo).is_err());

        let color_malo = DefinicionParametro { representar_mapa: Some(Forma::Circulo(vec![1, 2, 3])), ..nueva("Aura") };
        assert!(validar_definicion(&defs, &color_malo).is_err());
        let texto_en_mapa = DefinicionParametro {
            valor_por_defecto: ValorParametro::Texto("x".into()),
            representar_mapa: Some(Forma::Circulo(vec![1, 2, 3, 4])),
            ..nueva("Lema")
        };
        assert!(validar_definicion(&defs, &texto_en_mapa).is_err());

        let resumen = |tiene_maximo| DefinicionParametro {
            representar_mapa: Some(Forma::Resumen(vec![1, 2, 3, 4])),
            tiene_maximo,
            ..nueva("Maná")
        };
        assert!(validar_definicion(&defs, &resumen(true)).is_ok());
        assert!(validar_definicion(&defs, &resumen(false)).is_err(), "Resumen sin máximo");

        let atenua = |tiene_maximo| DefinicionParametro { atenuar_si_negativo: true, tiene_maximo, ..nueva("Aguante") };
        assert!(validar_definicion(&defs, &atenua(true)).is_ok());
        assert!(validar_definicion(&defs, &atenua(false)).is_err(), "atenuar sin máximo");
    }
}

#[cfg(test)]
mod tests_partidas {
    use super::*;
    use crate::tablero_general::almacen::pruebas::dir_temporal;

    fn zona(id: u16) -> Zona {
        Zona { id, nombre: format!("Z{id}"), orden: 0 }
    }

    /// Una raíz con las partidas «A» y «B», abierta en «A».
    fn estado_en_a(nombre: &str) -> AppState {
        let raiz = dir_temporal(nombre);
        std::fs::create_dir_all(&raiz).unwrap();
        partidas::crear(&raiz, "A").unwrap();
        partidas::crear(&raiz, "B").unwrap();
        let almacen = Almacen::abrir(partidas::ruta_partida(&raiz, "A")).unwrap();
        AppState::nuevo(EstadoPartida::default(), almacen, raiz)
    }

    fn zonas(state: &AppState) -> Vec<u16> {
        state.lock().zonas.iter().map(|z| z.id).collect()
    }

    fn ficha_con_instancias(state: &AppState) {
        procesar_delta(state, DeltaPartida::ZonaCreada(zona(1)));
        let mut e = state.lock();
        let ficha = |id: u16| Entidad {
            id, nombre: format!("F{id}"), tipo: TipoEntidad::Enemigo,
            parametros: parametros_por_defecto().iter().map(|d| Parametro { id_definicion: d.id, valor: d.valor_por_defecto.clone(), publico: true }).collect(),
            variables: vec![], pasos_valor: vec![], cuerpo: Cuerpo::Pequenio, zona_id: 1, foto_url: None, miniatura_url: None,
            foto_encuadre: Default::default(), archivos_adjuntos: vec![], es_unico: false, vision: 0, plantilla_id: None, actuales: vec![], luz: 0, propietarios: vec![],
        };
        e.aplicar_delta(&DeltaPartida::EntidadCreada(ficha(1)));
        e.aplicar_delta(&DeltaPartida::EntidadCreada(ficha(2)));
        for (i, id) in [(1u16, 1u16), (2, 1), (3, 2)] {
            let d = instancias::instanciar(&e, id, None, false).unwrap();
            e.aplicar_delta(&d);
            assert_eq!(e.instancias_activas.last().unwrap().id_instancia, i);
        }
    }

    #[test]
    fn rehacer_la_mazmorra_vuelve_a_lo_deshecho_y_una_edicion_nueva_lo_vacia() {
        use crate::tablero_general::mazmorra::{self, EdicionMazmorra, EstiloMuro, Tramo};
        let state = estado_en_a("rehacer_mazmorra");
        let mapa = Mapa {
            id: 1, id_zona: 1, nombre: "1".into(), url_imagen_fondo: None, ancho: 1000, alto: 1000, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: true, batalla: None, mazmorra: None,
        };
        procesar_delta(&state, DeltaPartida::MapaCreado(zona(1), mapa));
        let muro = EstiloMuro { color: [0, 0, 0, 255], grosor: 3 };
        let suelo = |x1: u16| vec![Tramo { y: 0, x0: 0, x1, v: 1 }];
        let casillas = |s: &AppState| s.lock().mapas[0].mazmorra.as_ref().map_or(0, |m| mazmorra::contar(&m.suelo));
        editar_mazmorra_en(1, &EdicionMazmorra::Suelo { casillas: suelo(3), color: Some([90, 90, 90, 255]), muro }, &state).unwrap();
        assert_eq!(casillas(&state), 4);
        assert!(rehacer_mazmorra_en(&state).unwrap().is_none(), "no hay nada que rehacer todavía");
        deshacer_mazmorra_en(&state).unwrap();
        assert_eq!(casillas(&state), 0);
        rehacer_mazmorra_en(&state).unwrap().expect("rehace");
        assert_eq!(casillas(&state), 4);
        // Se puede ir y venir
        deshacer_mazmorra_en(&state).unwrap();
        rehacer_mazmorra_en(&state).unwrap();
        assert_eq!(casillas(&state), 4);
        // Una edición nueva deja sin sentido lo que se podía rehacer
        deshacer_mazmorra_en(&state).unwrap();
        editar_mazmorra_en(1, &EdicionMazmorra::Suelo { casillas: suelo(1), color: Some([90, 90, 90, 255]), muro }, &state).unwrap();
        assert!(rehacer_mazmorra_en(&state).unwrap().is_none());
        assert_eq!(casillas(&state), 2);
    }

    #[test]
    fn cargar_un_mapa_exportado_pone_rejilla_nombre_y_mazmorra_y_ctrl_z_la_quita() {
        use crate::tablero_general::mapa_exportado::MapaExportado;
        use crate::tablero_general::mazmorra::{EdicionMazmorra, EstiloMuro, Mazmorra, Tramo};
        let state = estado_en_a("cargar_mapa_exportado");
        // El mapa de destino: 1000×500 con la imagen ya reducida, rejilla 50 y algo de mazmorra propia
        let destino = Mapa {
            id: 1, id_zona: 1, nombre: "1".into(), url_imagen_fondo: None, ancho: 1000, alto: 500, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: false, batalla: None, mazmorra: None,
        };
        procesar_delta(&state, DeltaPartida::MapaCreado(zona(1), destino));
        let muro = EstiloMuro { color: [0, 0, 0, 255], grosor: 3 };
        editar_mazmorra_en(1, &EdicionMazmorra::Suelo { casillas: vec![Tramo { y: 9, x0: 0, x1: 1, v: 1 }], color: Some([9, 9, 9, 255]), muro }, &state)
            .unwrap();
        let propia = state.lock().mapas[0].mazmorra.clone();

        // Lo exportado: 2000×1000 con rejilla 40 → 50 × 25 casillas
        let mazmorra = Mazmorra {
            suelo: vec![Tramo { y: 20, x0: 40, x1: 49, v: 7 }],
            explorado: vec![Tramo { y: 20, x0: 40, x1: 42, v: 1 }],
            ocultar_fuera: true,
            ..Mazmorra::default()
        };
        let origen = Mapa {
            id: 9, id_zona: 9, nombre: "Cripta".into(), url_imagen_fondo: None, ancho: 2000, alto: 1000, rejilla: 40,
            color_opacidad: vec![1, 2, 3, 4], grosor: 5, orden: 0, compartido: false, batalla: None, mazmorra: Some(mazmorra.clone()),
        };
        let datos = MapaExportado::de_mapa(&origen, 2000, 1000);

        // Una mazmorra que no cabe no toca nada
        let mut mala = datos.clone();
        mala.mazmorra = Some(Mazmorra { suelo: vec![Tramo { y: 30, x0: 0, x1: 0, v: 1 }], ..Mazmorra::default() });
        assert!(cargar_mapa_exportado_en(1, &mala, true, &state).is_err());
        assert_eq!(state.lock().mapas[0].rejilla, 50);

        let mapa = cargar_mapa_exportado_en(1, &datos, true, &state).unwrap();
        assert_eq!((mapa.rejilla, mapa.grosor, mapa.color_opacidad.clone()), (20, 5, vec![1, 2, 3, 4]));
        assert_eq!(Rejilla::de(&mapa), Rejilla { columnas: 50, filas: 25 });
        assert_eq!(mapa.nombre, "Cripta");
        assert_eq!(mapa.mazmorra, Some(mazmorra));

        // Ctrl+Z en el modo creador devuelve la mazmorra de antes (la rejilla se queda)
        deshacer_mazmorra_en(&state).unwrap();
        assert_eq!(state.lock().mapas[0].mazmorra, propia);

        // Sin `con_nombre` (cambiar la imagen de un mapa que ya existe) el nombre no cambia
        renombrar_mapa_para_prueba(&state, "Mío");
        let mapa = cargar_mapa_exportado_en(1, &datos, false, &state).unwrap();
        assert_eq!(mapa.nombre, "Mío");
    }

    #[test]
    fn un_mapa_exportado_lleva_las_imagenes_de_sus_decorados_y_entran_en_el_banco() {
        use crate::tablero_general::mazmorra::{Decorado, EdicionMazmorra};
        let origen = estado_en_a("decorados_origen");
        let mapa = Mapa {
            id: 1, id_zona: 1, nombre: "Sala".into(), url_imagen_fondo: None, ancho: 400, alto: 200, rejilla: 40,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: false, batalla: None, mazmorra: None,
        };
        procesar_delta(&origen, DeltaPartida::MapaCreado(zona(1), mapa));
        // Una imagen al banco y dos decorados con ella, y uno con una imagen que ya no está
        let carpeta = crate::tablero_general::almacen::pruebas::dir_temporal("decorados_png");
        std::fs::create_dir_all(&carpeta).unwrap();
        let png = carpeta.join("Mesa.png");
        image::RgbaImage::from_pixel(30, 20, image::Rgba([200, 10, 10, 128])).save(&png).unwrap();
        let banco = crate::tablero_general::decoraciones::importar_en(&origen, 1, &[png], &|_| {});
        let ruta = banco[0].decoracion.clone().unwrap().ruta;
        let deco = |x: f32, ruta: &str| Decorado { id: 0, ruta: ruta.into(), x, y: 2.0, ancho: 1.5, alto: 1.0, rotacion: 30.0, opacidad: 200, orden: 0, espejo_x: false, espejo_y: false };
        let poner = EdicionMazmorra::Decorados { poner: vec![deco(1.0, &ruta), deco(3.0, &ruta)] };
        editar_mazmorra_en(1, &poner, &origen).unwrap();
        // Una imagen que no existe no se puede poner desde el editor…
        let falta = EdicionMazmorra::Decorados { poner: vec![deco(5.0, "imagenes/noesta.webp")] };
        assert!(editar_mazmorra_en(1, &falta, &origen).is_err());
        // …pero puede quedar uno así (p. ej. la imagen se perdió): al exportar se omite
        let suelto = mazmorra::CambiosMazmorra { decorados_poner: vec![Decorado { id: 50, ..deco(5.0, "imagenes/noesta.webp") }], ..Default::default() };
        procesar_delta(&origen, DeltaPartida::MazmorraCambiada { id_mapa: 1, cambios: suelto });
        let (mapa, nombres) = {
            let est = origen.lock();
            (est.mapas[0].clone(), nombres_decoraciones(&est))
        };
        let webp = mapa_exportado::exportar(&origen.almacen.dir(), &mapa, &nombres).unwrap();
        let datos = mapa_exportado::leer(&webp).unwrap().unwrap();
        assert_eq!(datos.imagenes.len(), 1, "cada imagen una vez, y la que no está se omite");
        assert_eq!(datos.imagenes[0].nombre, "Mesa");

        // En otra partida: los decorados nombran la imagen guardada allí y la imagen entra en el banco con su nombre
        let destino = estado_en_a("decorados_destino");
        let vacio = Mapa { mazmorra: None, ..mapa.clone() };
        procesar_delta(&destino, DeltaPartida::MapaCreado(zona(1), vacio));
        let importado = cargar_mapa_exportado_en(1, &datos, false, &destino).unwrap();
        let decorados = importado.mazmorra.unwrap().decorados;
        assert_eq!(decorados.len(), 2, "el de la imagen que faltaba no entra");
        assert!(decorados.iter().all(|d| destino.almacen.dir().join(&d.ruta).is_file() && d.rotacion == 30.0 && d.opacidad == 200));
        let est = destino.lock();
        assert_eq!(est.decoraciones.len(), 1);
        assert_eq!((est.decoraciones[0].nombre.as_str(), est.decoraciones[0].ruta.as_str()), ("Mesa", decorados[0].ruta.as_str()));
    }

    #[test]
    fn una_zona_se_exporta_a_un_tar_y_se_importa_como_zona_nueva_con_todos_sus_mapas() {
        use crate::tablero_general::mazmorra::{Mazmorra, Tramo};
        let origen = estado_en_a("zona_origen");
        procesar_delta(&origen, DeltaPartida::ZonaCreada(Zona { id: 1, nombre: "Mazmorra del rey".into(), orden: 0 }));
        let mazmorra = Mazmorra {
            suelo: vec![Tramo { y: 2, x0: 1, x1: 3, v: 7 }],
            explorado: vec![Tramo { y: 2, x0: 1, x1: 2, v: 1 }],
            ocultar_fuera: true,
            ..Mazmorra::default()
        };
        let mapa = |id: u16, nombre: &str, orden: u16, mazmorra: Option<Mazmorra>| Mapa {
            id, id_zona: 1, nombre: nombre.into(), url_imagen_fondo: None, ancho: 400, alto: 200, rejilla: 40,
            color_opacidad: vec![9, 8, 7, 6], grosor: 4, orden, compartido: true, batalla: None, mazmorra,
        };
        // Ids y orden «al revés» de propósito: el orden de la zona es el del campo `orden`, no el del id
        let b = mapa(2, "Sótano", 1, Some(mazmorra.clone()));
        let a = mapa(5, "Entrada", 0, None);
        procesar_delta(&origen, DeltaPartida::MapaCreado(zona(1), b));
        procesar_delta(&origen, DeltaPartida::MapaCreado(zona(1), a));
        let mut mapas: Vec<Mapa> = origen.lock().mapas.clone();
        mapas.sort_by_key(|m| m.orden);
        let carpeta = crate::tablero_general::almacen::pruebas::dir_temporal("zona_tar");
        std::fs::create_dir_all(&carpeta).unwrap();
        let tar = carpeta.join("zona");
        exportar_zona_a(&origen.almacen.dir(), "Mazmorra del rey", &mapas, &Default::default(), &tar).unwrap(); // sin extensión: se le pone .tar
        let tar = carpeta.join("zona.tar");
        assert!(tar.exists() && !carpeta.join("zona.tar.tmp").exists());

        let destino = estado_en_a("zona_destino");
        let zonas_antes = destino.lock().zonas.len();
        let resumen = importar_zona_en(&destino, &tar).unwrap();
        assert_eq!((resumen.mapas_importados, resumen.fallidos.len()), (2, 0), "{:?}", resumen.fallidos);
        assert_eq!(resumen.zona.nombre, "Mazmorra del rey");
        let est = destino.lock();
        assert_eq!(est.zonas.len(), zonas_antes + 1, "es una zona NUEVA");
        let mut importados: Vec<&Mapa> = est.mapas.iter().filter(|m| m.id_zona == resumen.zona.id).collect();
        importados.sort_by_key(|m| m.orden);
        assert_eq!(importados.iter().map(|m| m.nombre.as_str()).collect::<Vec<_>>(), ["Entrada", "Sótano"]);
        assert!(importados.iter().all(|m| m.rejilla == 40 && m.grosor == 4 && m.color_opacidad == vec![9, 8, 7, 6] && !m.compartido));
        assert_eq!(importados[0].mazmorra, None);
        assert_eq!(importados[1].mazmorra, Some(mazmorra));
        assert!(importados.iter().all(|m| m.url_imagen_fondo.is_some()), "el fondo (negro, el mapa no tenía) se guardó en imagenes/");
    }

    #[test]
    fn importar_una_zona_con_un_mapa_roto_trae_los_buenos_y_sin_ninguno_bueno_no_crea_nada() {
        use crate::tablero_general::zona_exportada::{MapaDeZona, ZonaExportada, FORMATO, VERSION};
        let origen = estado_en_a("zona_rota_origen");
        let bueno = Mapa {
            id: 1, id_zona: 1, nombre: "Bueno".into(), url_imagen_fondo: None, ancho: 200, alto: 100, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: false, batalla: None, mazmorra: None,
        };
        let webp = mapa_exportado::exportar(&origen.almacen.dir(), &bueno, &Default::default()).unwrap();
        let tar = |entradas: Vec<(&str, Vec<u8>)>| {
            let mut t = tar::Builder::new(Vec::new());
            let manifiesto = ZonaExportada {
                formato: FORMATO.into(),
                version: VERSION,
                nombre: "Rota".into(),
                mapas: entradas.iter().skip(0).map(|(n, _)| MapaDeZona { archivo: (*n).into(), nombre: (*n).into() }).collect(),
            };
            let mut todas = vec![("zona.json", serde_json::to_vec(&manifiesto).unwrap())];
            todas.extend(entradas);
            for (n, d) in todas {
                let mut h = tar::Header::new_gnu();
                h.set_size(d.len() as u64);
                h.set_mode(0o644);
                t.append_data(&mut h, n, d.as_slice()).unwrap();
            }
            t.into_inner().unwrap()
        };
        let carpeta = crate::tablero_general::almacen::pruebas::dir_temporal("zona_rota");
        std::fs::create_dir_all(&carpeta).unwrap();
        let destino = estado_en_a("zona_rota_destino");

        // Uno bueno y uno que no trae mapa: entra el bueno y se avisa del otro
        let parcial = carpeta.join("parcial.tar");
        std::fs::write(&parcial, tar(vec![("mapas/001.webp", webp.clone()), ("mapas/002.webp", b"basura".to_vec())])).unwrap();
        let r = importar_zona_en(&destino, &parcial).unwrap();
        assert_eq!(r.mapas_importados, 1);
        assert_eq!(r.fallidos.len(), 1);
        assert!(r.fallidos[0].contains("mapas/002.webp"), "{:?}", r.fallidos);

        // Ninguno bueno: error y no se crea la zona
        let zonas = destino.lock().zonas.len();
        let mal = carpeta.join("mal.tar");
        std::fs::write(&mal, tar(vec![("mapas/001.webp", b"basura".to_vec())])).unwrap();
        assert!(importar_zona_en(&destino, &mal).is_err());
        assert_eq!(destino.lock().zonas.len(), zonas);
        // Un archivo que no es un tar
        let no_tar = carpeta.join("no.tar");
        std::fs::write(&no_tar, b"no soy un tar").unwrap();
        assert!(importar_zona_en(&destino, &no_tar).is_err());
        assert_eq!(destino.lock().zonas.len(), zonas);
    }

    fn renombrar_mapa_para_prueba(state: &AppState, nombre: &str) {
        let mapa = Mapa { nombre: nombre.into(), ..state.lock().mapas[0].clone() };
        procesar_delta(state, DeltaPartida::MapaModificado(mapa));
    }

    #[test]
    fn las_fichas_de_jugadores_exploran_la_mazmorra_y_las_del_host_no() {
        use crate::tablero_general::instancias::Destino;
        use crate::tablero_general::mazmorra::{self, Borde, EdicionMazmorra, EstiloMuro, Tramo};
        let state = estado_en_a("explorar");
        ficha_con_instancias(&state);
        // Mapa 1 (20×20) con dos habitaciones de suelo separadas por una pared en x = 5
        let mapa = Mapa {
            id: 1, id_zona: 1, nombre: "1".into(), url_imagen_fondo: None, ancho: 1000, alto: 1000, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: true, batalla: None, mazmorra: None,
        };
        procesar_delta(&state, DeltaPartida::MapaCreado(zona(1), mapa));
        let muro = EstiloMuro { color: [0, 0, 0, 255], grosor: 3 };
        let suelo: Vec<Tramo> = (0..4).map(|y| Tramo { y, x0: 0, x1: 9, v: 1 }).collect();
        editar_mazmorra_en(1, &EdicionMazmorra::Suelo { casillas: suelo, color: Some([90, 90, 90, 255]), muro }, &state).unwrap();
        let pared: Vec<Borde> = (0..4).map(|y| Borde { x: 5, y, vertical: true }).collect();
        editar_mazmorra_en(1, &EdicionMazmorra::Muros { bordes: pared, estilo: Some(muro) }, &state).unwrap();
        let explorado = |s: &AppState| mazmorra::contar(&s.lock().mapas[0].mazmorra.as_ref().unwrap().explorado);
        // La instancia 1 es de una ficha del host: ponerla no explora nada
        mover_instancia_en(1, Some(Destino { id_mapa: 1, casilla: Some(Casilla { x: 1, y: 1 }) }), &state).unwrap();
        assert_eq!(explorado(&state), 0);
        // La ficha 2 pasa a ser del jugador 1 (su instancia es la 3): explora la habitación de la izquierda
        {
            let mut e = state.lock();
            e.jugadores.push(crate::tablero_general::modelos::Jugador { id: 1, nombre: "Ana".into() });
            let mut f = e.banco_entidades.iter().find(|f| f.id == 2).unwrap().clone();
            f.propietarios = vec![1];
            drop(e);
            modificar_entidad_en(f, &state).unwrap();
        }
        mover_instancia_en(3, Some(Destino { id_mapa: 1, casilla: Some(Casilla { x: 2, y: 2 }) }), &state).unwrap();
        assert_eq!(explorado(&state), 20, "la habitación de la izquierda, no la otra");
        // Lo explorado se queda aunque la ficha se vaya; «Olvidar lo explorado» lo vacía salvo lo que ve ahora
        editar_mazmorra_en(1, &EdicionMazmorra::OlvidarExplorado, &state).unwrap();
        assert_eq!(explorado(&state), 20, "lo vuelve a descubrir al momento: lo está viendo");
        // Un jugador no recibe la otra habitación ni la instancia del host que está fuera de su vista
        mover_instancia_en(1, Some(Destino { id_mapa: 1, casilla: Some(Casilla { x: 8, y: 1 }) }), &state).unwrap();
        let v = vista_jugadores_en(&state.lock());
        assert!(!v.instancias.contains(&1) && v.instancias.contains(&3));
        assert_eq!(mazmorra::contar(&v.mapas[0].mazmorra.as_ref().unwrap().suelo), 20);
    }

    #[test]
    fn una_ficha_al_lado_de_una_puerta_ya_no_la_abre_y_el_candado_solo_lo_quita_el_host() {
        use crate::tablero_general::instancias::Destino;
        use crate::tablero_general::mazmorra::{Borde, EdicionMazmorra, EstiloMuro, Tramo};
        let state = estado_en_a("puerta_candado");
        ficha_con_instancias(&state);
        let mapa = Mapa {
            id: 1, id_zona: 1, nombre: "1".into(), url_imagen_fondo: None, ancho: 1000, alto: 1000, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: true, batalla: None, mazmorra: None,
        };
        procesar_delta(&state, DeltaPartida::MapaCreado(zona(1), mapa));
        let muro = EstiloMuro { color: [0, 0, 0, 255], grosor: 3 };
        let suelo: Vec<Tramo> = (0..4).map(|y| Tramo { y, x0: 0, x1: 9, v: 1 }).collect();
        editar_mazmorra_en(1, &EdicionMazmorra::Suelo { casillas: suelo, color: Some([90, 90, 90, 255]), muro }, &state).unwrap();
        let (puerta, vecina) = (Borde { x: 5, y: 2, vertical: true }, Borde { x: 5, y: 3, vertical: true });
        editar_mazmorra_en(1, &EdicionMazmorra::Puertas { bordes: vec![puerta, vecina], estilo: muro, puerta: true, atras: vec![] }, &state).unwrap();
        let muro_de = |s: &AppState, b: Borde| s.lock().mapas[0].mazmorra.as_ref().unwrap().muros.iter().find(|w| w.borde == b).unwrap().clone();
        assert_eq!(muro_de(&state, puerta).puerta, Some(false), "nace cerrada");
        // Una ficha puesta al lado (su borde derecho es la puerta) YA NO la abre
        mover_instancia_en(1, Some(Destino { id_mapa: 1, casilla: Some(Casilla { x: 4, y: 2 }) }), &state).unwrap();
        assert_eq!(muro_de(&state, puerta).puerta, Some(false));
        // Se abre a mano
        alternar_puerta_en(1, puerta, &state).unwrap();
        assert_eq!(muro_de(&state, puerta).puerta, Some(true));
        // Candado: a la puerta entera (los dos bordes), y la cierra
        editar_mazmorra_en(1, &EdicionMazmorra::Candado { bordes: vec![puerta], candado: true }, &state).unwrap();
        for b in [puerta, vecina] {
            let w = muro_de(&state, b);
            assert!(w.candado && w.puerta == Some(false), "{b:?}");
        }
        // Un jugador no la abre (ni la desbloquea); el host solo le quita el candado
        assert!(alternar_puerta_de_jugador_en(1, puerta, &state).unwrap_err().contains("candado"));
        assert!(muro_de(&state, puerta).candado);
        alternar_puerta_en(1, puerta, &state).unwrap();
        for b in [puerta, vecina] {
            let w = muro_de(&state, b);
            assert!(!w.candado && w.puerta == Some(false), "queda cerrada y normal: {b:?}");
        }
        // Y ya la abre cualquiera
        alternar_puerta_de_jugador_en(1, puerta, &state).unwrap();
        assert_eq!(muro_de(&state, puerta).puerta, Some(true));
        // Poner el candado se puede deshacer y rehacer (Ctrl+Z del modo creador)
        editar_mazmorra_en(1, &EdicionMazmorra::Candado { bordes: vec![vecina], candado: true }, &state).unwrap();
        assert!(muro_de(&state, puerta).candado);
        deshacer_mazmorra_en(&state).unwrap();
        let w = muro_de(&state, puerta);
        assert!(!w.candado && w.puerta == Some(true), "vuelve a estar abierta y sin candado");
        // Sin cambio no hay delta ni error; una puerta que no existe se ignora
        editar_mazmorra_en(1, &EdicionMazmorra::Candado { bordes: vec![puerta], candado: false }, &state).unwrap();
        editar_mazmorra_en(1, &EdicionMazmorra::Candado { bordes: vec![Borde { x: 1, y: 1, vertical: false }], candado: true }, &state).unwrap();
    }

    #[test]
    fn una_ficha_no_pasa_de_20_archivos_de_texto_y_un_texto_no_pasa_de_100000_caracteres() {
        let state = estado_en_a("tope_txt");
        ficha_con_instancias(&state);
        let mut f = state.lock().banco_entidades[0].clone();
        let txt = |n: usize| (0..n).map(|i| Some(format!("archivos/entidad_{}/N{i}.txt", f.id))).collect::<Vec<_>>();
        f.archivos_adjuntos = txt(archivos::MAX_ARCHIVOS_TEXTO);
        assert!(validar_entidad(&state.lock(), &state.almacen.dir(), &f).is_ok());
        f.archivos_adjuntos = txt(archivos::MAX_ARCHIVOS_TEXTO + 1);
        let e = validar_entidad(&state.lock(), &state.almacen.dir(), &f).unwrap_err();
        assert!(e.contains("archivos de texto"), "{e}");
        // Otros adjuntos (un PDF) no cuentan para el tope de .txt
        let mut g = f.clone();
        g.archivos_adjuntos = txt(archivos::MAX_ARCHIVOS_TEXTO);
        g.archivos_adjuntos.push(Some(format!("archivos/entidad_{}/mapa.pdf", f.id)));
        assert!(validar_entidad(&state.lock(), &state.almacen.dir(), &g).is_ok());

        // Guardar el texto de un archivo: 100 000 caracteres sí (aunque pasen de 100 000 bytes), uno más no
        let dir = state.almacen.dir();
        let adj = archivos::crear_documento_texto(&dir, f.clone()).unwrap();
        assert!(archivos::guardar_texto(&dir, adj.clone(), &"é".repeat(archivos::MAX_CARACTERES_TEXTO)).is_ok());
        let e = archivos::guardar_texto(&dir, adj, &"é".repeat(archivos::MAX_CARACTERES_TEXTO + 1)).unwrap_err();
        assert!(e.contains("100000"), "{e}");
    }

    #[test]
    fn guardar_una_ficha_unica_sin_mandar_sus_valores_actuales_no_los_devuelve_atras() {
        let state = estado_en_a("actuales_no_se_pisan");
        ficha_con_instancias(&state);
        let mut f = state.lock().banco_entidades.iter().find(|e| e.id == 2).unwrap().clone();
        f.es_unico = true;
        f.actuales = vec![];
        modificar_entidad_en(f, &state).unwrap();
        let id_instancia = state.lock().instancias_activas.iter().find(|i| i.base.id == 2).unwrap().id_instancia;
        let vida = |s: &AppState| s.lock().instancias_activas.iter().find(|i| i.id_instancia == id_instancia).unwrap().valores_actuales[0].valor;
        // La ventana se abre con la vida a 10; mientras está abierta, la rueda la baja a 4
        let mut ventana = state.lock().banco_entidades.iter().find(|e| e.id == 2).unwrap().clone();
        modificar_valor_actual_en(id_instancia, ID_VIDA, -6, &state).unwrap();
        // Se guarda la ventana cambiando solo el nombre: como la vida no se tocó en ella, no la manda y se queda en 4
        ventana.nombre = "Otro nombre".into();
        ventana.actuales = vec![];
        modificar_entidad_en(ventana.clone(), &state).unwrap();
        assert_eq!(vida(&state), 4);
        let en_ficha = |s: &AppState| s.lock().banco_entidades.iter().find(|e| e.id == 2).unwrap().actuales[0].valor;
        assert_eq!(en_ficha(&state), 4);
        // Si se cambia en la ventana, sí se manda y llega a la instancia
        ventana.actuales = vec![ValorActual { id_definicion: ID_VIDA, valor: 7 }];
        modificar_entidad_en(ventana.clone(), &state).unwrap();
        assert_eq!(vida(&state), 7);
        // Sin instancia también se conserva lo guardado en la ficha (no vuelve al máximo)
        borrar_instancia_en(id_instancia, &state).unwrap();
        ventana.actuales = vec![];
        ventana.nombre = "Tercer nombre".into();
        modificar_entidad_en(ventana, &state).unwrap();
        assert_eq!(en_ficha(&state), 7);
    }

    #[test]
    fn una_ficha_unica_guarda_su_valor_actual_en_la_ficha_y_lo_sincroniza_con_su_instancia() {
        let state = estado_en_a("actuales_unica");
        ficha_con_instancias(&state);
        let actual = |state: &AppState, id: u16| state.lock().banco_entidades.iter().find(|e| e.id == id).unwrap().actuales.clone();
        let vida = |v: i16| vec![ValorActual { id_definicion: ID_VIDA, valor: v }];
        let mut f = state.lock().banco_entidades.iter().find(|e| e.id == 2).unwrap().clone();

        // Una ficha que no es única no guarda valores actuales (aunque el front los mande)
        f.actuales = vida(3);
        modificar_entidad_en(f.clone(), &state).unwrap();
        assert!(actual(&state, 2).is_empty());

        // Al hacerla única nacen en el máximo (la 2 solo tiene una instancia: la 3, que tiene la vida llena)
        f.es_unico = true;
        f.actuales = vec![];
        modificar_entidad_en(f.clone(), &state).unwrap();
        assert_eq!(actual(&state, 2), vida(10));

        // Lo que se escribe en la ficha llega a su instancia (aunque pase del máximo: vida extra)
        f.actuales = vida(14);
        modificar_entidad_en(f.clone(), &state).unwrap();
        let en_instancia = |state: &AppState| {
            state.lock().instancias_activas.iter().find(|i| i.base.id == 2).unwrap().valores_actuales.iter().find(|v| v.id_definicion == ID_VIDA).unwrap().valor
        };
        assert_eq!(en_instancia(&state), 14);
        assert_eq!(state.lock().instancias_activas.iter().find(|i| i.base.id == 2).unwrap().base.actuales, vida(14), "y a su copia de la ficha");

        // Lo que cambia en el tablero llega a la ficha
        let id_instancia = state.lock().instancias_activas.iter().find(|i| i.base.id == 2).unwrap().id_instancia;
        modificar_valor_actual_en(id_instancia, ID_VIDA, -9, &state).unwrap();
        assert_eq!((en_instancia(&state), actual(&state, 2)), (5, vida(5)));

        // Borrar su instancia no pierde la vida: la siguiente nace con ella
        borrar_instancia_en(id_instancia, &state).unwrap();
        assert_eq!(actual(&state, 2), vida(5));
        let nueva = instanciar_entidad_en(2, None, false, &state).unwrap();
        assert_eq!(nueva.valores_actuales.iter().find(|v| v.id_definicion == ID_VIDA).unwrap().valor, 5);

        // Una ficha con varias instancias que se hace única conserva la vida que tenía la suya (no vuelve al máximo)
        let con_dos = state.lock().instancias_activas.iter().find(|i| i.base.id == 1).unwrap().id_instancia;
        modificar_valor_actual_en(con_dos, ID_VIDA, -4, &state).unwrap();
        let mut uno = state.lock().banco_entidades.iter().find(|e| e.id == 1).unwrap().clone();
        uno.es_unico = true;
        modificar_entidad_en(uno.clone(), &state).unwrap();
        assert_eq!(actual(&state, 1), vida(6));

        // Dejar de ser única la vacía
        uno.es_unico = false;
        modificar_entidad_en(uno, &state).unwrap();
        assert!(actual(&state, 1).is_empty());

        // Los jugadores que no son dueños no ven nada de esto
        let vista = visibilidad::vista_jugador(&state.lock().instancias_activas.iter().find(|i| i.base.id == 2).unwrap().clone(), &parametros_por_defecto());
        assert!(vista.base.actuales.is_empty());
    }

    #[test]
    fn la_identidad_de_plantilla_es_de_una_sola_ficha() {
        let state = estado_en_a("plantilla_id");
        ficha_con_instancias(&state);
        let uuid = "3f2a9c1e-7b64-4d2a-9a51-0c8e2d7f6b13";
        let con_uuid = |id: u16| {
            let mut f = state.lock().banco_entidades.iter().find(|e| e.id == id).unwrap().clone();
            f.plantilla_id = Some(uuid.into());
            f
        };
        let de = |id: u16| state.lock().banco_entidades.iter().find(|e| e.id == id).unwrap().plantilla_id.clone();
        modificar_entidad_en(con_uuid(1), &state).unwrap();
        assert_eq!((de(1).as_deref(), de(2)), (Some(uuid), None));
        // El archivo se importa como ficha NUEVA (la 2): se queda con la identidad y la 1 la pierde, también en sus instancias
        modificar_entidad_en(con_uuid(2), &state).unwrap();
        assert_eq!((de(1), de(2).as_deref()), (None, Some(uuid)));
        assert!(state.lock().instancias_activas.iter().filter(|i| i.base.id == 1).all(|i| i.base.plantilla_id.is_none()));
        // Una identidad inválida no entra
        let mut mala = con_uuid(2);
        mala.plantilla_id = Some("no vale <script>".into());
        assert!(modificar_entidad_en(mala, &state).is_err());
    }

    #[test]
    fn el_paso_de_menos_y_mas_es_de_la_ficha_y_no_de_la_instancia() {
        let state = estado_en_a("paso_valor");
        ficha_con_instancias(&state);
        let paso = |state: &AppState, id: u16, def: u16| {
            state.lock().banco_entidades.iter().find(|e| e.id == id).unwrap().pasos_valor.iter().find(|p| p.id_definicion == def).map_or(1, |p| p.paso)
        };

        poner_paso_valor_en(1, ID_VIDA, 5, &state).unwrap();
        assert_eq!([paso(&state, 1, ID_VIDA), paso(&state, 2, ID_VIDA)], [5, 1], "solo la ficha 1");
        // Las dos instancias de la ficha 1 lo comparten; la de la ficha 2, no
        let est = state.lock();
        let de = |id: u16| est.instancias_activas.iter().filter(|i| i.base.id == id).map(|i| i.base.pasos_valor.clone()).collect::<Vec<_>>();
        let esperado = vec![PasoValor { id_definicion: ID_VIDA, paso: 5 }];
        assert_eq!(de(1), vec![esperado.clone(), esperado]);
        assert_eq!(de(2), vec![vec![]]);
        drop(est);

        // Quitar las instancias y poner otra: se conserva (es de la ficha del banco)
        procesar_delta(&state, DeltaPartida::InstanciaBorrada(1));
        procesar_delta(&state, DeltaPartida::InstanciaBorrada(2));
        let nueva = instancias::instanciar(&state.lock(), 1, None, false).unwrap();
        procesar_delta(&state, nueva);
        assert_eq!(state.lock().instancias_activas.iter().find(|i| i.base.id == 1).unwrap().base.pasos_valor[0].paso, 5);

        // Guardar la ficha desde el editor (que manda lo suyo, aunque esté viejo) no lo pisa
        let mut ficha = state.lock().banco_entidades[0].clone();
        ficha.pasos_valor = vec![PasoValor { id_definicion: ID_VIDA, paso: 77 }];
        ficha.nombre = "Orco".into();
        modificar_entidad_en(ficha, &state).unwrap();
        assert_eq!(paso(&state, 1, ID_VIDA), 5);
        assert_eq!(state.lock().banco_entidades[0].nombre, "Orco");

        // Volver a 1 lo quita; sin cambio no hay delta; lo que no vale se rechaza
        let seq = state.lock().ultimo_seq;
        poner_paso_valor_en(1, ID_VIDA, 5, &state).unwrap();
        assert_eq!(state.lock().ultimo_seq, seq, "mismo paso: nada");
        poner_paso_valor_en(1, ID_VIDA, 1, &state).unwrap();
        assert!(state.lock().banco_entidades[0].pasos_valor.is_empty());
        for (id, def, p) in [(1u16, ID_VIDA, 0u16), (1, ID_VIDA, PASO_VALOR_MAX + 1), (9, ID_VIDA, 2), (1, ID_ARMADURA, 2), (1, 99, 2)] {
            assert!(poner_paso_valor_en(id, def, p, &state).is_err(), "{id} {def} {p}");
        }
    }

    #[test]
    fn grupos_y_derivadas_desde_los_comandos() {
        use crate::tablero_general::variables::pruebas::var;
        let state = estado_en_a("grupos_variables");
        let habilidades = crear_grupo_variables_en(" Habilidades ".into(), TipoGrupoVariables::Derivadas, &state).unwrap();
        assert_eq!((habilidades.id, habilidades.nombre.as_str()), (2, "Habilidades"));
        assert!(crear_grupo_variables_en("habilidades".into(), TipoGrupoVariables::Base, &state).is_err(), "nombre repetido");

        // Crear dos veces la misma variable (un doble guardado) no da error ni la duplica
        let rty = crear_definicion_variable_en(var(0, "Rty", "rty", 10, 2), &state).unwrap();
        let otra_vez = crear_definicion_variable_en(var(0, "Rty", "rty", 10, 2), &state).unwrap();
        assert_eq!(otra_vez.id, rty.id);
        assert_eq!(state.lock().definiciones_variables.len(), 1);
        // Una distinta con su nombre sí choca, y el error dice contra cuál
        let e = crear_definicion_variable_en(var(0, "Otra", "rty", 10, 2), &state).unwrap_err();
        assert!(e.contains("«Rty»"), "{e}");
        borrar_definicion_variable_en(rty.id, &state).unwrap();

        let des = crear_definicion_variable_en(var(0, "Destreza", "des", 10, 2), &state).unwrap();
        let com = crear_definicion_variable_en(var(0, "Competencia", "com", 0, 1), &state).unwrap();
        // Una derivada: neutro y escala no se usan (se guardan 0 y 1)
        let acro = DefinicionVariable {
            grupo: habilidades.id, bases: vec![des.id], opcionales: vec![com.id], ..var(0, "Acrobacias", "acro", 77, 9)
        };
        let acro = crear_definicion_variable_en(acro, &state).unwrap();
        assert_eq!((acro.neutro, acro.escala), (0, 1.0));
        // Una base en el grupo de derivadas, o una derivada sin bases, no valen
        assert!(crear_definicion_variable_en(DefinicionVariable { grupo: 2, ..var(0, "Sigilo", "sig", 10, 2) }, &state).is_err());

        // Modificar no cambia el grupo, aunque el front mande otro
        modificar_definicion_variable_en(DefinicionVariable { abreviatura: "acr".into(), grupo: 1, ..acro.clone() }, &state).unwrap();
        let guardada = state.lock().definiciones_variables.iter().find(|d| d.id == acro.id).cloned().unwrap();
        assert_eq!((guardada.abreviatura.as_str(), guardada.grupo), ("acr", 2));

        // Mover entre grupos: solo del mismo tipo
        let otras_bases = crear_grupo_variables_en("Otras".into(), TipoGrupoVariables::Base, &state).unwrap();
        let otras_der = crear_grupo_variables_en("Otras derivadas".into(), TipoGrupoVariables::Derivadas, &state).unwrap();
        mover_variable_a_grupo_en(des.id, otras_bases.id, &state).unwrap();
        mover_variable_a_grupo_en(acro.id, otras_der.id, &state).unwrap();
        {
            let est = state.lock();
            assert_eq!(est.definiciones_variables.iter().find(|d| d.id == des.id).unwrap().grupo, otras_bases.id);
            let a = est.definiciones_variables.iter().find(|d| d.id == acro.id).unwrap();
            assert_eq!((a.grupo, a.bases.clone()), (otras_der.id, vec![des.id]));
        }
        assert!(mover_variable_a_grupo_en(des.id, otras_der.id, &state).is_err(), "base a derivadas");
        assert!(mover_variable_a_grupo_en(acro.id, 1, &state).is_err(), "derivada a bases");
        assert!(mover_variable_a_grupo_en(des.id, 99, &state).is_err(), "grupo inexistente");
        mover_variable_a_grupo_en(des.id, otras_bases.id, &state).unwrap(); // el mismo: nada
        mover_variable_a_grupo_en(acro.id, 2, &state).unwrap(); // vuelve a su sitio para lo que sigue

        renombrar_grupo_variables_en(2, "Pericias".into(), &state).unwrap();
        assert_eq!(state.lock().grupos_variables[1].nombre, "Pericias");
        assert!(renombrar_grupo_variables_en(2, "Variables".into(), &state).is_err(), "el de serie ya se llama así");

        // Borrar Destreza se lleva Acrobacias (se queda sin bases)
        borrar_definicion_variable_en(des.id, &state).unwrap();
        assert_eq!(state.lock().definiciones_variables.iter().map(|d| d.id).collect::<Vec<_>>(), vec![com.id]);
        assert!(borrar_definicion_variable_en(des.id, &state).is_err(), "ya no existe");
    }

    #[test]
    fn borrar_un_parametro_borra_su_paso() {
        let state = estado_en_a("paso_valor_borrar");
        ficha_con_instancias(&state);
        poner_paso_valor_en(1, ID_VIDA, 5, &state).unwrap();
        procesar_delta(&state, DeltaPartida::ParametroBorrado(ID_VIDA));
        let e = state.lock();
        assert!(e.banco_entidades.iter().all(|f| f.pasos_valor.is_empty()));
        assert!(e.instancias_activas.iter().all(|i| i.base.pasos_valor.is_empty()));
    }

    #[test]
    fn alternar_guarda_la_que_se_deja_y_no_mezcla_partidas() {
        let state = estado_en_a("alternar");
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(1)));
        procesar_delta(&state, DeltaPartida::ParametroBorrado(ID_VIDA)); // A tiene 3 parámetros

        cambiar_de_partida(&state, "B").unwrap();
        assert_eq!(nombre_partida_actual(&state), "B");
        assert_eq!(zonas(&state), [1], "B nace con su zona (con un mapa vacío), sin lo de A");
        assert_eq!(state.lock().mapas.len(), 1);
        assert!(state.lock().mapas[0].url_imagen_fondo.is_none());
        assert_eq!(state.lock().definiciones_parametros, crate::tablero_general::conjuntos_serie::dnd5e().parametros, "B nace con los de D&D");
        let dir_a = partidas::ruta_partida(&state.raiz, "A");
        assert!(dir_a.join("partida.json").is_file(), "A se guardó antes de cambiar");
        assert_eq!(std::fs::read_to_string(dir_a.join("deltas.jsonl")).unwrap(), "", "y su log quedó vacío");

        // Un cambio en B va al log de B, no al de A
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(2)));
        assert!(std::fs::read_to_string(partidas::ruta_partida(&state.raiz, "B").join("deltas.jsonl")).unwrap().contains("ZonaCreada"));
        assert_eq!(std::fs::read_to_string(dir_a.join("deltas.jsonl")).unwrap(), "");

        // Volver (sin distinguir mayúsculas) deja A como estaba, sin lo de B
        cambiar_de_partida(&state, "a").unwrap();
        assert_eq!(zonas(&state), [1]);
        assert_eq!(state.lock().definiciones_parametros.len(), 3);
        cambiar_de_partida(&state, "B").unwrap();
        assert_eq!(zonas(&state), [1, 2], "lo de B también se guardó");
        assert_eq!(partidas::leer_ultima(&state.raiz).as_deref(), Some("B"));
    }

    #[test]
    fn renombrar_otra_partida_vale_siempre_y_la_abierta_solo_con_la_sala_cerrada_y_sigue_funcionando() {
        let state = estado_en_a("renombrar_partida");
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(1)));
        let dir_b = partidas::ruta_partida(&state.raiz, "B");
        std::fs::create_dir_all(dir_b.join("archivos")).unwrap();
        std::fs::write(dir_b.join("archivos/x.txt"), "x").unwrap();

        // Otra partida se renombra incluso con la sala abierta (no es la suya)
        state.red.abrir_sin_servidor();
        renombrar_partida_en(&state, "B", "Campaña").unwrap();
        assert_eq!(partidas::listar(&state.raiz), ["A", "Campaña"]);
        assert!(!dir_b.exists() && partidas::ruta_partida(&state.raiz, "Campaña").join("archivos/x.txt").is_file());

        // La abierta, no con la sala abierta ni con una ficha nueva abierta: nada se toca
        assert!(renombrar_partida_en(&state, "A", "Principal").unwrap_err().contains("Cierra la sala"));
        state.red.cerrar();
        state.reservas().insert(7);
        assert!(renombrar_partida_en(&state, "a", "Principal").unwrap_err().contains("Cierra la ficha"));
        state.reservas().clear();
        // Ni con nombres que no valen o que ya existen
        for mal in ["", "a/b", "con", "campaña", ".."] {
            assert!(renombrar_partida_en(&state, "A", mal).is_err(), "{mal:?}");
        }
        assert_eq!(partidas::listar(&state.raiz), ["A", "Campaña"]);
        assert_eq!((nombre_partida_actual(&state).as_str(), zonas(&state)), ("A", vec![1]));

        // La abierta se renombra: sigue siendo la abierta, con todo, y lo nuevo se escribe en SU carpeta nueva
        renombrar_partida_en(&state, "A", "Principal").unwrap();
        assert_eq!(nombre_partida_actual(&state), "Principal");
        assert_eq!(zonas(&state), [1]);
        assert_eq!(partidas::listar(&state.raiz), ["Campaña", "Principal"]);
        let dir_nueva = partidas::ruta_partida(&state.raiz, "Principal");
        assert!(!partidas::ruta_partida(&state.raiz, "A").exists(), "la vieja no se recrea");
        assert!(dir_nueva.join("partida.json").is_file(), "se guardó antes de renombrar");
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(2)));
        assert!(std::fs::read_to_string(dir_nueva.join("deltas.jsonl")).unwrap().contains("ZonaCreada"), "el log va a la carpeta nueva");
        assert!(!partidas::ruta_partida(&state.raiz, "A").exists(), "ni siquiera al seguir editando");
        assert_eq!(partidas::leer_ultima(&state.raiz).as_deref(), Some("Principal"));

        // Solo mayúsculas, y volver a otra y regresar: todo sigue ahí
        renombrar_partida_en(&state, "Principal", "principal").unwrap();
        assert_eq!(nombre_partida_actual(&state), "principal");
        cambiar_de_partida(&state, "Campaña").unwrap();
        cambiar_de_partida(&state, "principal").unwrap();
        assert_eq!(zonas(&state), [1, 2]);
        // El mismo nombre no hace nada
        renombrar_partida_en(&state, "principal", "principal").unwrap();
    }

    #[test]
    fn borrar_la_partida_abierta_pasa_a_otra_sin_guardar_la_borrada_y_si_era_la_unica_deja_una_nueva() {
        let state = estado_en_a("borrar_abierta");
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(1)));
        cambiar_de_partida(&state, "B").unwrap();
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(2)));
        cambiar_de_partida(&state, "A").unwrap();
        let dir_a = partidas::ruta_partida(&state.raiz, "A");
        assert_eq!(nombre_partida_actual(&state), "A");

        // Bloqueos de siempre: con la sala abierta, o con una ficha nueva abierta, no se toca nada
        state.red.abrir_sin_servidor();
        assert!(borrar_partida_en(&state, "A").unwrap_err().contains("Cierra la sala"));
        state.red.cerrar();
        state.reservas().insert(7);
        assert!(borrar_partida_en(&state, "a").unwrap_err().contains("Cierra la ficha"));
        state.reservas().clear();
        assert!(dir_a.exists() && nombre_partida_actual(&state) == "A" && zonas(&state) == [1], "nada cambió");

        // La abierta se borra: se pasa a B (con lo suyo) y la carpeta de A desaparece
        borrar_partida_en(&state, "A").unwrap();
        assert_eq!(nombre_partida_actual(&state), "B");
        assert_eq!(zonas(&state), [1, 2], "ahora es B");
        assert_eq!(partidas::listar(&state.raiz), ["B"]);
        assert!(!dir_a.exists());
        assert_eq!(partidas::leer_ultima(&state.raiz).as_deref(), Some("B"));
        // Un cambio nuevo va al log de B
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(3)));
        assert!(std::fs::read_to_string(partidas::ruta_partida(&state.raiz, "B").join("deltas.jsonl")).unwrap().contains("ZonaCreada"));

        // Era la única: queda una nueva (su zona con un mapa vacío), con los parámetros de serie
        borrar_partida_en(&state, "B").unwrap();
        assert_eq!(partidas::listar(&state.raiz), ["Partida 1"]);
        assert_eq!(nombre_partida_actual(&state), "Partida 1");
        assert_eq!(zonas(&state), [1]);
        assert_eq!(state.lock().definiciones_parametros, crate::tablero_general::conjuntos_serie::dnd5e().parametros);

        // Y si la única se llamaba «Partida 1», la nueva usa otro nombre (no hay choque con la que se va)
        borrar_partida_en(&state, "partida 1").unwrap();
        assert_eq!(partidas::listar(&state.raiz), ["Partida nueva"]);
        assert_eq!(nombre_partida_actual(&state), "Partida nueva");
    }

    #[test]
    fn borrar_una_partida_la_quita_del_disco_y_no_acepta_lo_que_no_existe() {
        let state = estado_en_a("borrar_partida");
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(1)));
        let dir_b = partidas::ruta_partida(&state.raiz, "B");
        std::fs::create_dir_all(dir_b.join("archivos/entidad_1")).unwrap();
        std::fs::write(dir_b.join("archivos/entidad_1/notas.txt"), "hola").unwrap();
        assert_eq!(partidas::listar(&state.raiz), ["A", "B"]);

        // Lo que no existe, o intenta salirse de `partidas/`, se rechaza sin tocar nada
        for mala in ["C", "../A", "..", "", "B/.."] {
            assert!(borrar_partida_en(&state, mala).is_err(), "debía rechazar {mala:?}");
        }
        assert_eq!(partidas::listar(&state.raiz), ["A", "B"]);

        // Otra partida se borra entera (con sus archivos), con la sala abierta incluso: no es la de sus jugadores
        state.red.abrir_sin_servidor();
        borrar_partida_en(&state, "b").unwrap();
        state.red.cerrar();
        assert_eq!(partidas::listar(&state.raiz), ["A"]);
        assert!(!dir_b.exists(), "la carpeta y todo lo de dentro desaparecieron");
        assert!(borrar_partida_en(&state, "B").is_err(), "ya no existe");
        // La abierta sigue funcionando
        assert_eq!(nombre_partida_actual(&state), "A");
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(2)));
        assert_eq!(zonas(&state), [1, 2]);
    }

    #[test]
    fn no_se_cambia_con_una_ficha_nueva_abierta_ni_a_una_partida_que_no_existe() {
        let state = estado_en_a("cambio_bloqueado");
        procesar_delta(&state, DeltaPartida::ZonaCreada(zona(1)));

        state.reservas().insert(7);
        assert!(cambiar_de_partida(&state, "B").unwrap_err().contains("Cierra la ficha"));
        state.reservas().clear();

        // Con la sala abierta tampoco: sus jugadores están en esta partida
        state.red.abrir_sin_servidor();
        assert!(cambiar_de_partida(&state, "B").unwrap_err().contains("Cierra la sala"));
        state.red.cerrar();

        for mala in ["C", "../A", "..", ""] {
            assert!(cambiar_de_partida(&state, mala).is_err(), "debía rechazar {mala:?}");
        }
        // Nada cambió: sigue en A con su zona
        assert_eq!(nombre_partida_actual(&state), "A");
        assert_eq!(zonas(&state), [1]);
        // Abrir la que ya está abierta no hace nada
        cambiar_de_partida(&state, "A").unwrap();
        assert_eq!(zonas(&state), [1]);
    }

    #[test]
    fn una_partida_nueva_se_crea_y_se_abre_con_los_parametros_de_serie() {
        let state = estado_en_a("crear_y_abrir");
        procesar_delta(&state, DeltaPartida::ParametroBorrado(ID_VIDA));
        let nombre = partidas::crear(&state.raiz, "  Tercera ").unwrap();
        cambiar_de_partida(&state, &nombre).unwrap();
        assert_eq!(nombre_partida_actual(&state), "Tercera");
        // Sus parámetros ya están en su partida.json, no solo en memoria
        let guardado = std::fs::read_to_string(partidas::ruta_partida(&state.raiz, "Tercera").join("partida.json")).unwrap();
        assert!(guardado.contains("Rango arma"));
        assert_eq!(state.lock().definiciones_parametros, crate::tablero_general::conjuntos_serie::dnd5e().parametros);
        assert!(partidas::crear(&state.raiz, "tercera").is_err(), "repetida");
    }
}

#[cfg(test)]
mod tests_fondos_antiguos {
    use super::*;
    use crate::tablero_general::almacen::pruebas::dir_temporal;

    #[test]
    fn reconoce_las_urls_antiguas_y_las_decodifica() {
        assert_eq!(
            ruta_de_url_antigua("http://asset.localhost/C%3A%5CMapas%5Cel%20desierto%5C1-1.png"),
            Some(PathBuf::from(r"C:\Mapas\el desierto\1-1.png"))
        );
        assert_eq!(ruta_de_url_antigua("asset://localhost/%2Fhome%2Fana%2Fmapa.png"), Some(PathBuf::from("/home/ana/mapa.png")));
        assert_eq!(ruta_de_url_antigua("imagenes/abc.png"), None);
        assert_eq!(ruta_de_url_antigua("https://example.com/mapa.png"), None);
    }

    fn mapa(id: u16, fondo: Option<String>) -> Mapa {
        Mapa {
            id, id_zona: 1, nombre: id.to_string(), url_imagen_fondo: fondo, ancho: 1000, alto: 1000, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: false, batalla: None, mazmorra: None,
        }
    }

    #[test]
    fn el_fondo_antiguo_pasa_a_imagenes_con_su_tamano_y_lo_que_no_se_puede_se_deja() {
        let dir = dir_temporal("fondos_antiguos");
        let origen = dir_temporal("fondos_antiguos_o");
        std::fs::create_dir_all(&origen).unwrap();
        image::RgbaImage::new(40, 30).save(origen.join("mi mapa.png")).unwrap();
        let url = format!("http://asset.localhost/{}", origen.join("mi mapa.png").to_string_lossy().replace('\\', "%5C").replace(' ', "%20").replace(':', "%3A"));
        let perdida = "http://asset.localhost/C%3A%5Cno%5Cexiste.png".to_string();

        let almacen = Almacen::abrir(&dir).unwrap();
        let mut est = EstadoPartida::default();
        let zona = Zona { id: 1, nombre: "Z".into(), orden: 0 };
        registrar(&mut est, &almacen, DeltaPartida::ZonaCreada(zona.clone()));
        registrar(&mut est, &almacen, DeltaPartida::MapaCreado(zona.clone(), mapa(1, Some(url))));
        registrar(&mut est, &almacen, DeltaPartida::MapaCreado(zona.clone(), mapa(2, Some(perdida.clone()))));
        registrar(&mut est, &almacen, DeltaPartida::MapaCreado(zona.clone(), mapa(3, Some("imagenes/ya.png".into()))));
        registrar(&mut est, &almacen, DeltaPartida::MapaCreado(zona, mapa(4, None)));

        migrar_fondos_antiguos(&mut est, &almacen);
        corregir_tamanos_mapas(&mut est, &almacen);

        let fondo = |id: u16| est.mapas.iter().find(|m| m.id == id).unwrap().url_imagen_fondo.clone();
        let nuevo = fondo(1).unwrap();
        assert!(nuevo.starts_with("imagenes/") && nuevo.ends_with(".webp"), "{nuevo}");
        assert!(dir.join(&nuevo).is_file(), "se copió a la carpeta de datos");
        let m1 = est.mapas.iter().find(|m| m.id == 1).unwrap();
        assert_eq!((m1.ancho, m1.alto), (40, 30), "y ya se pudo medir");
        assert_eq!(fondo(2), Some(perdida), "el archivo ya no existe: se deja");
        assert_eq!(fondo(3).as_deref(), Some("imagenes/ya.png"), "una ruta normal no se toca");
        assert_eq!(fondo(4), None);

        // Queda en el log como cualquier cambio: al reabrir, sale igual
        let (releido, _) = estado::cargar(&almacen).unwrap();
        assert_eq!(releido.mapas.iter().find(|m| m.id == 1).unwrap().url_imagen_fondo.as_deref(), Some(nuevo.as_str()));
    }
}
