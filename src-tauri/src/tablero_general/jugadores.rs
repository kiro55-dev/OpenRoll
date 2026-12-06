// src-tauri/src/tablero_general/jugadores.rs
//
// Jugadores de la partida y qué puede hacer cada uno. Preparado para la red (etapa 2): de momento solo
// juega el host, que lo puede todo, y nadie llama todavía a estas funciones fuera de los tests.
//
//  * El registro (`EstadoPartida.jugadores`) guarda un id por jugador: quien vuelve otro día conserva sus
//    fichas. El host es `ID_HOST` (0) y no está en la lista.
//  * Un jugador controla las fichas en cuyos `propietarios` está: las ve enteras, las edita (adjuntos .txt
//    incluidos), mueve sus instancias, las gira y las quita del tablero. Lo demás es del host.
//
// Como en instancias.rs, nada aquí cambia el estado: `registrar` devuelve el delta ya resuelto.
#![allow(dead_code)] // FUTURA RED: lo usarán los comandos que lleguen de otros jugadores

use serde::{Deserialize, Serialize};

use crate::tablero_general::cambios_entidad::CambioEntidad;
use crate::tablero_general::estado::{DeltaPartida, EstadoPartida};
use crate::tablero_general::modelos::*;

/// Qué le quita el host a los jugadores desde la ventana de la sala. Los dos niveles se excluyen: «Visual» incluye lo de «Señalar».
/// Se guarda con la partida (`EstadoPartida.restriccion_jugadores`, delta `RestriccionJugadoresCambiada`). Lo mira `peticiones::permitida_con` y lo reciben los jugadores en su
/// vista para esconder lo que no pueden hacer.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestriccionJugadores {
    /// Pueden todo lo de siempre.
    #[default]
    Ninguna,
    /// Sin señalar: ni ping ni flecha.
    Senalar,
    /// Sin acciones visuales: ni mover, girar, espejar, quitar o poner fichas en el tablero, y tampoco señalar.
    Visual,
}

impl RestriccionJugadores {
    /// ¿Sin ping ni flecha?
    pub fn impide_senalar(self) -> bool {
        self != Self::Ninguna
    }
    /// ¿Sin mover, girar, espejar, quitar ni poner fichas?
    pub fn impide_visual(self) -> bool {
        self == Self::Visual
    }
}

pub const MAX_NOMBRE_JUGADOR: usize = 30;

/// Caracteres máximos de un texto (.txt adjunto) que mande un jugador por red: el mismo tope que para todos (`archivos`).
pub const MAX_TEXTO_JUGADOR: usize = crate::tablero_general::archivos::MAX_CARACTERES_TEXTO;

/// Extensiones de adjunto que un jugador puede crear o subir. Solo texto: un .txt se muestra siempre como
/// texto y no puede ejecutar nada. Los PDF están prohibidos a propósito (pueden llevar JavaScript, acciones
/// que lanzan programas y exploits contra el lector) y no se depende de ningún visor.
pub const ADJUNTOS_DE_JUGADOR: [&str; 1] = ["txt"];
/// Imágenes que puede tener adjuntas en una ficha: las que sube él (rasterizadas, comprobadas por su contenido y casi siempre
/// convertidas a WebP por el host; nunca SVG, que puede llevar scripts). Solo llegan por `AdjuntarImagen`.
pub const IMAGENES_DE_JUGADOR: [&str; 6] = ["webp", "png", "jpg", "jpeg", "gif", "bmp"];

/// Jugadores que puede tener una partida (cada alta es para siempre: sin tope, quien tenga el enlace podría
/// registrar miles).
pub const MAX_JUGADORES: usize = 32;

/// Nombres que nadie puede usar: el chat llama «rollmaster» al host.
const NOMBRES_RESERVADOS: [&str; 6] = ["rollmaster", "host", "master", "máster", "gm", "dm"];

/// Caracteres invisibles o que cambian la dirección del texto (U+202E da la vuelta a lo que sigue): con ellos un
/// nombre puede parecer otro. También los de control.
pub fn caracter_enganoso(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{00AD}')
}

/// Forma de comparar nombres: sin mayúsculas y con los espacios juntos («Ana  » = «ana»).
fn clave_nombre(nombre: &str) -> String {
    nombre.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// El jugador YA registrado que se llama así (se limpia y compara el nombre igual que en `registrar`: sin mayúsculas, sin
/// espacios de más ni caracteres invisibles). Sirve para dejar entrar con él a quien llega desde otro dispositivo.
pub fn existente(est: &EstadoPartida, nombre: &str) -> Option<Jugador> {
    let limpio: String = nombre.chars().filter(|c| !caracter_enganoso(*c)).collect();
    let clave = clave_nombre(&limpio);
    if clave.is_empty() {
        return None;
    }
    est.jugadores.iter().find(|j| clave_nombre(&j.nombre) == clave).cloned()
}

/// Da de alta a un jugador nuevo con el siguiente id libre (el 0 es del host).
pub fn registrar(est: &EstadoPartida, nombre: &str) -> Result<DeltaPartida, String> {
    let limpio: String = nombre.chars().filter(|c| !caracter_enganoso(*c)).collect();
    let nombre = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    if nombre.is_empty() {
        return Err("El jugador necesita un nombre".into());
    }
    if nombre.chars().count() > MAX_NOMBRE_JUGADOR {
        return Err(format!("El nombre del jugador no puede pasar de {MAX_NOMBRE_JUGADOR} caracteres"));
    }
    let clave = clave_nombre(&nombre);
    if NOMBRES_RESERVADOS.contains(&clave.as_str()) {
        return Err("Ese nombre está reservado: elige otro".into());
    }
    if est.jugadores.iter().any(|j| clave_nombre(&j.nombre) == clave) {
        return Err("Ya hay un jugador con ese nombre: elige otro".into());
    }
    if est.jugadores.len() >= MAX_JUGADORES {
        return Err("La partida ya tiene el máximo de jugadores".into());
    }
    let id = est
        .jugadores
        .iter()
        .map(|j| j.id)
        .max()
        .unwrap_or(ID_HOST)
        .checked_add(1)
        .ok_or("No caben más jugadores")?;
    Ok(DeltaPartida::JugadorRegistrado(Jugador { id, nombre: nombre.to_string() }))
}

/// El host, o un jugador que está entre los propietarios.
pub fn es_propietario(jugador: IdJugador, entidad: &Entidad) -> bool {
    jugador == ID_HOST || entidad.propietarios.contains(&jugador)
}

/// Puede editar la ficha del banco `id_entidad`.
pub fn controla_entidad(est: &EstadoPartida, jugador: IdJugador, id_entidad: u16) -> bool {
    jugador == ID_HOST || est.banco_entidades.iter().any(|e| e.id == id_entidad && es_propietario(jugador, e))
}

/// Puede mover la instancia, girarla y quitarla del tablero. Una instancia oculta no es de nadie más que del host
/// (el jugador ni sabe que existe).
pub fn controla_instancia(est: &EstadoPartida, jugador: IdJugador, id_instancia: u16) -> bool {
    jugador == ID_HOST
        || est
            .instancias_activas
            .iter()
            .any(|i| i.id_instancia == id_instancia && !i.oculto && es_propietario(jugador, &i.base))
}

/// Qué cambios de su ficha puede hacer: el host todos; un propietario todos salvo los que organizan la
/// partida (de quién es y en qué zona está). Si es única sí lo decide él: la ficha es suya.
pub fn cambio_permitido(jugador: IdJugador, cambio: &CambioEntidad) -> bool {
    jugador == ID_HOST || !matches!(cambio, CambioEntidad::Propietarios(_) | CambioEntidad::Zona(_))
}

/// Un jugador solo puede adjuntar archivos de texto (ver `ADJUNTOS_DE_JUGADOR`) e imágenes (`IMAGENES_DE_JUGADOR`).
pub fn adjunto_permitido_a_jugador(ruta: &str) -> bool {
    texto_permitido_a_jugador(ruta) || imagen_permitida_a_jugador(ruta)
}

/// Un adjunto de texto (el único que se lee o se escribe como texto).
pub fn texto_permitido_a_jugador(ruta: &str) -> bool {
    extension_en(ruta, &ADJUNTOS_DE_JUGADOR)
}

/// Un adjunto que es una imagen de las que puede tener un jugador.
pub fn imagen_permitida_a_jugador(ruta: &str) -> bool {
    extension_en(ruta, &IMAGENES_DE_JUGADOR)
}

fn extension_en(ruta: &str, lista: &[&str]) -> bool {
    std::path::Path::new(ruta)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| lista.contains(&e.to_lowercase().as_str()))
}

/// Comprueba la lista de propietarios de una ficha: sin repetidos, sin el host (que no hace falta) y solo
/// jugadores registrados.
pub fn validar_propietarios(est: &EstadoPartida, propietarios: &[IdJugador]) -> Result<(), String> {
    for (i, id) in propietarios.iter().enumerate() {
        if *id == ID_HOST {
            return Err("El host no hace falta en los propietarios: ya lo controla todo".into());
        }
        if propietarios[..i].contains(id) {
            return Err("Un propietario está repetido".into());
        }
        if !est.jugadores.iter().any(|j| j.id == *id) {
            return Err(format!("El jugador {id} no existe"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_restriccion_de_los_jugadores_se_guarda_con_la_partida_y_una_vieja_no_la_trae() {
        let mut e = EstadoPartida::default();
        assert_eq!(e.restriccion_jugadores, RestriccionJugadores::Ninguna);
        e.aplicar_delta(&DeltaPartida::RestriccionJugadoresCambiada(RestriccionJugadores::Visual));
        // Pasa por el snapshot: al volver a abrir la partida sigue igual
        let vuelta: EstadoPartida = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(vuelta.restriccion_jugadores, RestriccionJugadores::Visual);
        // Una partida guardada antes de existir no la trae: nadie pierde nada
        let mut json: serde_json::Value = serde_json::to_value(&e).unwrap();
        json.as_object_mut().unwrap().remove("restriccion_jugadores");
        let vieja: EstadoPartida = serde_json::from_value(json).unwrap();
        assert_eq!(vieja.restriccion_jugadores, RestriccionJugadores::Ninguna);
    }

    fn ficha(id: u16, propietarios: Vec<IdJugador>) -> Entidad {
        Entidad {
            id,
            nombre: format!("F{id}"),
            tipo: TipoEntidad::Jugador,
            parametros: vec![],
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

    #[test]
    fn se_encuentra_al_jugador_ya_registrado_por_su_nombre() {
        let mut e = estado();
        e.jugadores.push(Jugador { id: 3, nombre: "Marta López".into() });
        for escrito in ["Marta López", "  marta   LÓPEZ ", "Mar\u{202E}ta\u{200B} López"] {
            assert_eq!(existente(&e, escrito).map(|j| j.id), Some(3), "{escrito:?}");
        }
        assert_eq!(existente(&e, "Marta").map(|j| j.id), None, "solo si es el mismo nombre");
        assert!(existente(&e, "").is_none() && existente(&e, "   ").is_none() && existente(&e, "\u{200B}").is_none());
        assert!(existente(&e, "Otra").is_none());
    }

    #[test]
    fn un_nombre_no_puede_suplantar_a_nadie() {
        let e = estado();
        let nombre = |n: &str| match registrar(&e, n) {
            Ok(DeltaPartida::JugadorRegistrado(j)) => Ok(j.nombre),
            Ok(_) => unreachable!(),
            Err(m) => Err(m),
        };
        assert_eq!(nombre("  Marta   López "), Ok("Marta López".into()));
        assert_eq!(nombre("Mar\u{202E}ta\u{200B}"), Ok("Marta".into()), "sin invisibles ni cambios de dirección");
        for malo in ["ana", " ANA ", "Rollmaster", "máster", "\u{202E}", "   "] {
            assert!(nombre(malo).is_err(), "{malo:?}");
        }
        let mut lleno = estado();
        lleno.jugadores = (1..=MAX_JUGADORES as u16).map(|id| Jugador { id, nombre: format!("J{id}") }).collect();
        assert!(registrar(&lleno, "Otro").is_err(), "tope de jugadores");
    }

    fn estado() -> EstadoPartida {
        let mut e = EstadoPartida::default();
        e.jugadores = vec![Jugador { id: 1, nombre: "Ana".into() }, Jugador { id: 2, nombre: "Luis".into() }];
        e.banco_entidades = vec![ficha(10, vec![1]), ficha(11, vec![])];
        e.instancias_activas = vec![Instancia {
            id_instancia: 5,
            id_mapa: None,
            base: ficha(10, vec![1]),
            valores_actuales: vec![],
            coordenadas: Coordenada::NoPuesto,
            activo: true,
            rotacion: 0,
            espejo: false,
            orden: 0,
            capa: 0,
            oculto: false,
            atenuada: false, luz: 0,
        }];
        e
    }

    #[test]
    fn los_ids_son_secuenciales_y_el_cero_es_del_host() {
        let mut e = EstadoPartida::default();
        for (esperado, nombre) in [(1, "Ana"), (2, " Luis "), (3, "Eva")] {
            let d = registrar(&e, nombre).unwrap();
            let DeltaPartida::JugadorRegistrado(j) = &d else { panic!("{d:?}") };
            assert_eq!(j.id, esperado);
            assert_eq!(j.nombre, nombre.trim());
            e.aplicar_delta(&d);
        }
        assert_eq!(e.jugadores.len(), 3);
        assert!(registrar(&e, "   ").is_err());
        assert!(registrar(&e, &"x".repeat(31)).is_err());
    }

    #[test]
    fn el_host_lo_controla_todo_y_un_jugador_solo_lo_suyo() {
        let e = estado();
        assert!(controla_entidad(&e, ID_HOST, 11));
        assert!(controla_entidad(&e, 1, 10));
        assert!(!controla_entidad(&e, 1, 11), "ficha solo del host");
        assert!(!controla_entidad(&e, 2, 10), "ficha de otro jugador");
        assert!(!controla_entidad(&e, 1, 99), "no existe");

        assert!(controla_instancia(&e, ID_HOST, 5));
        assert!(controla_instancia(&e, 1, 5));
        assert!(!controla_instancia(&e, 2, 5));
    }

    #[test]
    fn un_propietario_no_cambia_de_quien_es_ni_donde_esta_su_ficha_pero_si_si_es_unica() {
        assert!(cambio_permitido(1, &CambioEntidad::Nombre("X".into())));
        assert!(cambio_permitido(1, &CambioEntidad::Adjuntos(vec![])));
        assert!(cambio_permitido(1, &CambioEntidad::Unico(true)));
        for c in [CambioEntidad::Propietarios(vec![1, 2]), CambioEntidad::Zona(3)] {
            assert!(!cambio_permitido(1, &c), "{c:?}");
            assert!(cambio_permitido(ID_HOST, &c));
        }
    }

    #[test]
    fn un_jugador_solo_puede_adjuntar_texto_e_imagenes() {
        assert!(adjunto_permitido_a_jugador("archivos/entidad_1/notas.txt"));
        assert!(adjunto_permitido_a_jugador("archivos/entidad_1/NOTAS.TXT"));
        assert!(adjunto_permitido_a_jugador("archivos/entidad_1/mapa.webp"));
        assert!(adjunto_permitido_a_jugador("archivos/entidad_1/foto.PNG"));
        // Se leen y escriben como texto solo los .txt; una imagen no
        assert!(texto_permitido_a_jugador("a.txt") && !texto_permitido_a_jugador("a.webp"));
        assert!(imagen_permitida_a_jugador("a.webp") && !imagen_permitida_a_jugador("a.txt") && !imagen_permitida_a_jugador("a.svg"));
        for malo in ["a.pdf", "a.PDF", "a.exe", "a.svg", "a.html", "a.txt.js", "sin_extension"] {
            assert!(!adjunto_permitido_a_jugador(malo), "{malo}");
        }
    }

    #[test]
    fn los_propietarios_deben_ser_jugadores_registrados_sin_repetir_y_sin_el_host() {
        let e = estado();
        assert!(validar_propietarios(&e, &[]).is_ok());
        assert!(validar_propietarios(&e, &[1, 2]).is_ok());
        assert!(validar_propietarios(&e, &[ID_HOST]).is_err());
        assert!(validar_propietarios(&e, &[1, 1]).is_err());
        assert!(validar_propietarios(&e, &[7]).is_err());
    }
}
