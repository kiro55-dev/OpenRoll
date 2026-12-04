// src-tauri/src/red/vista.rs
//
// Lo que ve cada jugador de la partida, y qué ha cambiado desde lo último que se le envió. Es la única
// puerta de salida de datos hacia los jugadores: todo pasa por los filtros de visibilidad.rs.
//
// El jugador usa la MISMA app que el host (zonas, mapas, banco, «Fichas activas», tablero): su `invoke`
// contesta con esta vista (src/lib/red/replica.ts) en vez de con Rust. Por eso la vista tiene las mismas
// piezas que lee la app: zonas, mapas, banco, instancias y definiciones, pero solo lo que puede ver.
//
// En vez de traducir cada delta a un mensaje para cada jugador, se calcula su vista entera tras cada cambio
// y se le envía la diferencia por id. Así es imposible que algo se filtre o se quede viejo cuando cambia la
// visibilidad: un parámetro que pasa a privado, una ficha que cambia de dueño, un mapa que deja de compartirse...
use serde::{Deserialize, Serialize};

use crate::tablero_general::estado::EstadoPartida;
use crate::tablero_general::jugadores::RestriccionJugadores;
use crate::tablero_general::macros;
use crate::tablero_general::modelos::{
    AsociacionMacro, DefinicionParametro, DefinicionVariable, Entidad, GrupoVariables, IdJugador, Instancia, Macro, Mapa, Tiradas, Zona, ID_HOST,
};
use crate::tablero_general::visibilidad;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct VistaJugador {
    /// Solo las zonas con algún mapa compartido.
    pub zonas: Vec<Zona>,
    /// Los mapas compartidos (la casilla de cada mapa en la lista del host).
    pub mapas: Vec<Mapa>,
    /// Instancias que ve: las de sus fichas (enteras) y las demás de los mapas compartidos (filtradas).
    pub instancias: Vec<Instancia>,
    /// Sus fichas del banco, enteras.
    pub entidades: Vec<Entidad>,
    /// Solo las definiciones de los parámetros que ve: los nombres de los privados no salen.
    pub definiciones: Vec<DefinicionParametro>,
    /// Las variables de la partida (Fuerza «f»...), para la pestaña «Variables» de sus fichas. Solo las
    /// definiciones: los valores van en cada ficha, y solo en las suyas.
    #[serde(default)]
    pub definiciones_variables: Vec<DefinicionVariable>,
    /// Los grupos de esas variables (bases o derivadas): las secciones de la pestaña «Variables» de sus fichas.
    #[serde(default)]
    pub grupos_variables: Vec<GrupoVariables>,
    /// El chat de tiradas: es de todos (cada tirada lleva el nombre de quien la hizo), la más reciente primero.
    pub historial_tiradas: Vec<Tiradas>,
    /// El mapa que debe tener abierto: el del host si lo comparte (ver `visibilidad::mapa_visible`). El jugador no
    /// elige mapa. `None`: ninguno aún (abre el primero compartido).
    #[serde(default)]
    pub mapa_visible: Option<u16>,
    /// Sus macros (con código) y, de las demás, solo las asociadas a lo suyo (sin código). Ver `macros::macros_para`.
    #[serde(default)]
    pub macros: Vec<Macro>,
    /// Las macros asociadas a las fichas e instancias que controla.
    #[serde(default)]
    pub asociaciones_macro: Vec<AsociacionMacro>,
    /// La huella del conjunto de parámetros en uso (`conjuntos::huella`), calculada sobre lo completo: la plantilla que exporta
    /// el jugador la lleva para que al importar se sepa si es del mismo conjunto.
    #[serde(default)]
    pub huella_conjunto: String,
    /// Lo que el host les ha quitado (señalar o todo lo visual): la pantalla del jugador esconde esas acciones.
    #[serde(default)]
    pub restriccion: RestriccionJugadores,
}

/// Lo que cambió en la vista de un jugador. Lo que no aparece, sigue igual.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Cambios {
    /// Nuevas o cambiadas (se sustituyen enteras por id).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zonas: Vec<Zona>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zonas_quitadas: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mapas: Vec<Mapa>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mapas_quitados: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instancias: Vec<Instancia>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instancias_quitadas: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entidades: Vec<Entidad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entidades_quitadas: Vec<u16>,
    /// La lista entera cuando cambia (es corta).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definiciones: Option<Vec<DefinicionParametro>>,
    /// La lista entera cuando cambia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definiciones_variables: Option<Vec<DefinicionVariable>>,
    /// La lista entera cuando cambia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grupos_variables: Option<Vec<GrupoVariables>>,
    /// El chat entero cuando cambia (son 20 tiradas como mucho).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub historial_tiradas: Option<Vec<Tiradas>>,
    /// Cambió el mapa que debe ver (puede pasar a ninguno, por eso va aparte del valor).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mapa_visible_cambiado: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapa_visible: Option<u16>,
    /// Las listas enteras cuando cambian (son cortas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macros: Option<Vec<Macro>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asociaciones_macro: Option<Vec<AsociacionMacro>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub huella_conjunto: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restriccion: Option<RestriccionJugadores>,
}

impl Cambios {
    pub fn esta_vacio(&self) -> bool {
        *self == Cambios::default()
    }
}

/// La vista de `jugador` con la partida tal como está.
pub fn vista_para(jugador: IdJugador, est: &EstadoPartida) -> VistaJugador {
    let mapas = visibilidad::mapas_para(jugador, &est.mapas, &est.instancias_activas);
    let zonas = visibilidad::zonas_para(jugador, &est.zonas, &est.mapas);
    let compartidos: Vec<u16> = mapas.iter().map(|m| m.id).collect();
    let instancias = visibilidad::instancias_para(jugador, &est.instancias_activas, &compartidos, &est.definiciones_parametros);
    let entidades = visibilidad::entidades_para(jugador, &est.banco_entidades);
    let usadas: Vec<u16> = instancias
        .iter()
        .map(|i| &i.base)
        .chain(&entidades)
        .flat_map(|e| e.parametros.iter().map(|p| p.id_definicion))
        .collect();
    let definiciones = est.definiciones_parametros.iter().filter(|d| usadas.contains(&d.id)).cloned().collect();
    VistaJugador {
        zonas, mapas, instancias, entidades, definiciones,
        definiciones_variables: est.definiciones_variables.clone(),
        grupos_variables: est.grupos_variables.clone(),
        // Una tirada privada solo la ven el host y quien la hizo (un EXECUTEP de una macro)
        historial_tiradas: est.historial_tiradas.iter().filter(|t| t.publica || jugador == ID_HOST || t.jugador == jugador).cloned().collect(),
        mapa_visible: visibilidad::mapa_visible(est),
        macros: macros::macros_para(jugador, est),
        asociaciones_macro: macros::asociaciones_para(jugador, est),
        huella_conjunto: crate::tablero_general::conjuntos::huella(est),
        restriccion: est.restriccion_jugadores,
    }
}

/// Qué hay que enviar para pasar de `antes` a `despues`. `None` si no cambió nada.
pub fn diferencias(antes: &VistaJugador, despues: &VistaJugador) -> Option<Cambios> {
    let mut c = Cambios::default();
    (c.zonas, c.zonas_quitadas) = por_id(&antes.zonas, &despues.zonas, |z| z.id);
    (c.mapas, c.mapas_quitados) = por_id(&antes.mapas, &despues.mapas, |m| m.id);
    (c.instancias, c.instancias_quitadas) = por_id(&antes.instancias, &despues.instancias, |i| i.id_instancia);
    (c.entidades, c.entidades_quitadas) = por_id(&antes.entidades, &despues.entidades, |e| e.id);
    if antes.definiciones != despues.definiciones {
        c.definiciones = Some(despues.definiciones.clone());
    }
    if antes.definiciones_variables != despues.definiciones_variables {
        c.definiciones_variables = Some(despues.definiciones_variables.clone());
    }
    if antes.grupos_variables != despues.grupos_variables {
        c.grupos_variables = Some(despues.grupos_variables.clone());
    }
    if antes.historial_tiradas != despues.historial_tiradas {
        c.historial_tiradas = Some(despues.historial_tiradas.clone());
    }
    if antes.macros != despues.macros {
        c.macros = Some(despues.macros.clone());
    }
    if antes.asociaciones_macro != despues.asociaciones_macro {
        c.asociaciones_macro = Some(despues.asociaciones_macro.clone());
    }
    if antes.huella_conjunto != despues.huella_conjunto {
        c.huella_conjunto = Some(despues.huella_conjunto.clone());
    }
    if antes.restriccion != despues.restriccion {
        c.restriccion = Some(despues.restriccion);
    }
    if antes.mapa_visible != despues.mapa_visible {
        c.mapa_visible_cambiado = true;
        c.mapa_visible = despues.mapa_visible;
    }
    (!c.esta_vacio()).then_some(c)
}

/// Las nuevas o cambiadas de `despues`, y los ids de `antes` que ya no están.
fn por_id<T: Clone + PartialEq>(antes: &[T], despues: &[T], id: impl Fn(&T) -> u16) -> (Vec<T>, Vec<u16>) {
    let puestas = despues
        .iter()
        .filter(|d| antes.iter().find(|a| id(a) == id(d)) != Some(*d))
        .cloned()
        .collect();
    let quitadas = antes.iter().map(&id).filter(|i| !despues.iter().any(|d| id(d) == *i)).collect();
    (puestas, quitadas)
}

/// Aplica `cambios` a una vista (lo mismo que hace el navegador del jugador, src/lib/red/replica.ts). Para
/// los tests: aplicar las diferencias a la vista vieja debe dar la nueva.
#[cfg(test)]
pub fn aplicar(vista: &mut VistaJugador, cambios: &Cambios) {
    fn poner<T: Clone>(lista: &mut Vec<T>, nuevas: &[T], quitadas: &[u16], id: impl Fn(&T) -> u16) {
        lista.retain(|x| !quitadas.contains(&id(x)));
        for n in nuevas {
            match lista.iter().position(|x| id(x) == id(n)) {
                Some(p) => lista[p] = n.clone(),
                None => lista.push(n.clone()),
            }
        }
    }
    poner(&mut vista.zonas, &cambios.zonas, &cambios.zonas_quitadas, |z| z.id);
    poner(&mut vista.mapas, &cambios.mapas, &cambios.mapas_quitados, |m| m.id);
    poner(&mut vista.instancias, &cambios.instancias, &cambios.instancias_quitadas, |i| i.id_instancia);
    poner(&mut vista.entidades, &cambios.entidades, &cambios.entidades_quitadas, |e| e.id);
    if let Some(d) = &cambios.definiciones {
        vista.definiciones = d.clone();
    }
    if let Some(d) = &cambios.definiciones_variables {
        vista.definiciones_variables = d.clone();
    }
    if let Some(g) = &cambios.grupos_variables {
        vista.grupos_variables = g.clone();
    }
    if let Some(h) = &cambios.historial_tiradas {
        vista.historial_tiradas = h.clone();
    }
    if cambios.mapa_visible_cambiado {
        vista.mapa_visible = cambios.mapa_visible;
    }
    if let Some(m) = &cambios.macros {
        vista.macros = m.clone();
    }
    if let Some(a) = &cambios.asociaciones_macro {
        vista.asociaciones_macro = a.clone();
    }
    if let Some(h) = &cambios.huella_conjunto {
        vista.huella_conjunto = h.clone();
    }
    if let Some(r) = cambios.restriccion {
        vista.restriccion = r;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablero_general::estado::DeltaPartida;
    use crate::tablero_general::modelos::*;
    use crate::tablero_general::papelera;

    fn mapa(id: u16, zona: u16, compartido: bool) -> Mapa {
        Mapa {
            id, id_zona: zona, nombre: format!("M{id}"), url_imagen_fondo: Some(format!("imagenes/m{id}.png")), ancho: 1000,
            alto: 1000, rejilla: 50, color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido, batalla: None, mazmorra: None,
        }
    }

    fn ficha(id: u16, propietarios: Vec<IdJugador>) -> Entidad {
        let p = |id_definicion, n, publico| Parametro { id_definicion, valor: ValorParametro::Numero(n), publico };
        Entidad {
            id, nombre: format!("F{id}"), tipo: TipoEntidad::Enemigo,
            parametros: vec![p(ID_VIDA, 20, false), p(ID_ARMADURA, 12, true), p(ID_VELOCIDAD, 6, true), p(ID_RANGO_ARMA, 1, true)],
            variables: vec![], pasos_valor: vec![], cuerpo: Cuerpo::Pequenio, zona_id: 1, foto_url: None, miniatura_url: None, foto_encuadre: Default::default(),
            archivos_adjuntos: vec![Some(format!("archivos/entidad_{id}/notas.txt"))], es_unico: false, vision: 0, plantilla_id: None, actuales: vec![], propietarios,
        }
    }

    fn instancia(id: u16, base: Entidad, id_mapa: Option<u16>) -> Instancia {
        Instancia {
            id_instancia: id, id_mapa, base,
            valores_actuales: vec![ValorActual { id_definicion: ID_VIDA, valor: 15 }],
            coordenadas: if id_mapa.is_some() { Coordenada::Casilla(Casilla { x: 1, y: 1 }) } else { Coordenada::NoPuesto },
            activo: true, rotacion: 0, espejo: false, orden: id, capa: 0, oculto: false, atenuada: false,
        }
    }

    /// Zonas 1 y 2 (y la 3, vacía). Mapas 1 (zona 1, compartido), 2 (zona 1, no) y 3 (zona 2, no). Ficha 10
    /// del jugador 1 (colocada en el 2), 11 solo del host en el 1, 12 solo del host sin instanciar.
    fn estado() -> EstadoPartida {
        let mut e = EstadoPartida::default();
        e.zonas = (1..=3).map(|id| Zona { id, nombre: format!("Z{id}"), orden: 0 }).collect();
        e.jugadores = vec![Jugador { id: 1, nombre: "Ana".into() }];
        e.mapas = vec![mapa(1, 1, true), mapa(2, 1, false), mapa(3, 2, false)];
        e.banco_entidades = vec![ficha(10, vec![1]), ficha(11, vec![]), ficha(12, vec![])];
        e.instancias_activas = vec![instancia(1, ficha(10, vec![1]), Some(2)), instancia(2, ficha(11, vec![]), Some(1))];
        e
    }

    fn ids<T>(lista: &[T], id: impl Fn(&T) -> u16) -> Vec<u16> {
        lista.iter().map(id).collect()
    }

    #[test]
    fn un_jugador_ve_los_mapas_compartidos_sus_zonas_sus_fichas_y_lo_publico_de_las_demas() {
        let v = vista_para(1, &estado());
        assert_eq!(ids(&v.mapas, |m| m.id), vec![1]);
        assert_eq!(ids(&v.zonas, |z| z.id), vec![1], "solo la zona con un mapa compartido");
        assert_eq!(ids(&v.entidades, |e| e.id), vec![10], "la 11 y la 12 son del host");

        let suya = v.instancias.iter().find(|i| i.id_instancia == 1).expect("la suya aunque esté en otro mapa");
        assert_eq!(suya.base.parametros.len(), 4);
        assert_eq!(suya.base.archivos_adjuntos.len(), 1);

        let ajena = v.instancias.iter().find(|i| i.id_instancia == 2).expect("la del mapa compartido");
        assert!(ajena.base.parametros.iter().all(|p| p.publico) && ajena.valores_actuales.is_empty());
        assert!(ajena.base.archivos_adjuntos.is_empty());

        // Otro jugador sin fichas: solo la del mapa compartido, filtrada; y ninguna definición privada
        let otro = vista_para(7, &estado());
        assert_eq!(ids(&otro.instancias, |i| i.id_instancia), vec![2]);
        assert!(otro.entidades.is_empty());
        assert!(otro.definiciones.iter().all(|d| d.id != ID_VIDA), "ni el nombre de la vida privada");
    }

    #[test]
    fn una_instancia_oculta_no_le_llega_a_ningun_jugador_ni_a_su_dueno_y_el_host_la_ve() {
        let mut e = estado();
        let antes = vista_para(1, &e);
        assert_eq!(ids(&antes.instancias, |i| i.id_instancia), vec![1, 2]);

        e.instancias_activas[0].oculto = true; // la de Ana
        e.instancias_activas[1].oculto = true; // la del mapa compartido
        let despues = vista_para(1, &e);
        assert!(despues.instancias.is_empty(), "ni la suya");
        assert!(vista_para(7, &e).instancias.is_empty());
        assert_eq!(ids(&vista_para(ID_HOST, &e).instancias, |i| i.id_instancia), vec![1, 2], "el host las ve");
        // Su ficha del banco sigue siendo suya, pero la foto de la oculta ya no se sirve por la instancia
        assert_eq!(ids(&despues.entidades, |e| e.id), vec![10]);

        // Al ocultarla, el jugador la recibe como quitada; al mostrarla, como nueva
        let c = diferencias(&antes, &despues).unwrap();
        assert_eq!(c.instancias_quitadas, vec![1, 2]);
        assert!(c.instancias.is_empty());
        e.instancias_activas[1].oculto = false;
        let c = diferencias(&despues, &vista_para(1, &e)).unwrap();
        assert_eq!(ids(&c.instancias, |i| i.id_instancia), vec![2]);
    }

    #[test]
    fn el_mapa_visible_llega_al_jugador_solo_cuando_cambia_de_verdad() {
        let mut e = estado(); // el mapa 1 está compartido; el 2, no
        let antes = vista_para(1, &e);
        assert_eq!(antes.mapa_visible, None);

        e.mapa_del_host.abierto = Some(1);
        e.mapa_del_host.ultimo_publico = Some(1);
        let con_mapa = vista_para(1, &e);
        let c = diferencias(&antes, &con_mapa).expect("el host abrió un mapa compartido");
        assert!(c.mapa_visible_cambiado && c.mapa_visible == Some(1));
        let mut replica = antes.clone();
        aplicar(&mut replica, &c);
        assert_eq!(replica, con_mapa);

        // El host entra en un mapa que no se comparte: el jugador no recibe nada
        e.mapa_del_host.abierto = Some(2);
        assert_eq!(diferencias(&con_mapa, &vista_para(1, &e)), None);
        // Y al volver al de antes, tampoco
        e.mapa_del_host.abierto = Some(1);
        assert_eq!(diferencias(&con_mapa, &vista_para(1, &e)), None);
    }

    #[test]
    fn sin_mapas_compartidos_solo_ve_sus_fichas() {
        let mut e = estado();
        e.aplicar_delta(&DeltaPartida::MapaCompartido { id: 1, compartido: false });
        let v = vista_para(1, &e);
        assert!(v.mapas.is_empty() && v.zonas.is_empty());
        assert_eq!(ids(&v.instancias, |i| i.id_instancia), vec![1]);
    }

    #[test]
    fn lo_que_esta_en_la_papelera_no_se_ve() {
        let mut e = estado();
        let d = papelera::borrar_mapa(&e, 1).unwrap();
        e.aplicar_delta(&d);
        let v = vista_para(7, &e);
        assert!(v.mapas.is_empty() && v.instancias.is_empty() && v.zonas.is_empty());
    }

    #[test]
    fn las_diferencias_llevan_solo_lo_cambiado_y_aplicadas_dan_la_vista_nueva() {
        let mut e = estado();
        let antes = vista_para(7, &e);
        assert_eq!(diferencias(&antes, &antes), None);

        // Se mueve la del host: solo viaja esa instancia
        let mut movida = e.instancias_activas[1].clone();
        movida.coordenadas = Coordenada::Casilla(Casilla { x: 5, y: 5 });
        e.aplicar_delta(&DeltaPartida::InstanciaModificada(movida));
        let despues = vista_para(7, &e);
        let c = diferencias(&antes, &despues).unwrap();
        assert_eq!(c.instancias.len(), 1);
        assert!(c.mapas.is_empty() && c.zonas.is_empty() && c.instancias_quitadas.is_empty() && c.definiciones.is_none());
        let mut aplicada = antes.clone();
        aplicar(&mut aplicada, &c);
        assert_eq!(aplicada, despues);

        // Se comparte el 3 (otra zona) y se deja de compartir el 1: cambian mapas, zonas e instancias
        e.aplicar_delta(&DeltaPartida::MapaCompartido { id: 3, compartido: true });
        e.aplicar_delta(&DeltaPartida::MapaCompartido { id: 1, compartido: false });
        let otra = vista_para(7, &e);
        let c = diferencias(&despues, &otra).unwrap();
        assert_eq!(ids(&c.mapas, |m| m.id), vec![3]);
        assert_eq!(c.mapas_quitados, vec![1]);
        assert_eq!(ids(&c.zonas, |z| z.id), vec![2]);
        assert_eq!(c.zonas_quitadas, vec![1]);
        assert_eq!(c.instancias_quitadas, vec![2]);
        let mut aplicada = despues.clone();
        aplicar(&mut aplicada, &c);
        assert_eq!(aplicada, otra);
    }

    #[test]
    fn un_parametro_que_pasa_a_privado_desaparece_del_jugador() {
        let mut e = estado();
        let antes = vista_para(7, &e);
        let mut sin_armadura = e.banco_entidades[1].clone();
        sin_armadura.parametros[1].publico = false; // la armadura de la 11
        let cambios = crate::tablero_general::cambios_entidad::entre(&e.banco_entidades[1], &sin_armadura);
        e.aplicar_delta(&DeltaPartida::EntidadCambiada { id: 11, cambios });

        let despues = vista_para(7, &e);
        let c = diferencias(&antes, &despues).unwrap();
        let inst = &c.instancias[0];
        assert!(inst.base.parametros.iter().all(|p| p.id_definicion != ID_ARMADURA), "ni su valor viejo");
        assert!(c.definiciones.unwrap().iter().all(|d| d.id != ID_ARMADURA), "ni su nombre");
    }

    #[test]
    fn el_chat_es_de_todos_con_el_nombre_de_quien_tira_y_llega_como_cambio() {
        let mut e = estado();
        let antes = vista_para(7, &e);
        assert!(antes.historial_tiradas.is_empty());

        let tirada = |jugador, autor: &str| Tiradas { total: 9, comando: "1d10 (9)".into(), hora: "10:00".into(), jugador, autor: autor.into(), publica: true, veredicto: String::new(), acierta: None, especial: false, informativa: false };
        e.aplicar_delta(&DeltaPartida::TiradaRealizada(tirada(1, "Ana")));
        let despues = vista_para(7, &e);
        assert_eq!(despues.historial_tiradas[0].autor, "Ana", "un jugador ve lo que tira otro");
        let c = diferencias(&antes, &despues).unwrap();
        assert_eq!(c.historial_tiradas.as_ref().map(|h| h.len()), Some(1));
        assert!(c.instancias.is_empty() && c.mapas.is_empty());
        let mut aplicada = antes.clone();
        aplicar(&mut aplicada, &c);
        assert_eq!(aplicada, despues);

        // Y el host tira (sin autor): llega igual; limpiar el chat también
        e.aplicar_delta(&DeltaPartida::TiradaRealizada(tirada(0, "")));
        assert_eq!(vista_para(1, &e).historial_tiradas.len(), 2);
        e.aplicar_delta(&DeltaPartida::HistorialTiradasLimpiado);
        assert!(diferencias(&despues, &vista_para(7, &e)).unwrap().historial_tiradas.unwrap().is_empty());
    }

    #[test]
    fn las_tiradas_privadas_del_host_no_llegan_a_los_jugadores() {
        let mut e = estado();
        let tirada = |publica| Tiradas { total: 9, comando: "1d10 (9)".into(), hora: "10:00".into(), jugador: 0, autor: String::new(), publica, veredicto: String::new(), acierta: None, especial: false, informativa: false };
        e.aplicar_delta(&DeltaPartida::TiradaRealizada(tirada(true)));
        let antes = vista_para(7, &e);
        e.aplicar_delta(&DeltaPartida::TiradaRealizada(tirada(false)));
        let despues = vista_para(7, &e);
        assert_eq!(despues.historial_tiradas.len(), 1, "solo la pública");
        assert_eq!(diferencias(&antes, &despues), None, "y ni se entera de la privada");
        assert_eq!(vista_para(ID_HOST, &e).historial_tiradas.len(), 2, "el host las ve todas");
    }

    #[test]
    fn al_recibir_una_ficha_le_llega_entera_y_al_perderla_se_le_quita() {
        let mut e = estado();
        let antes = vista_para(7, &e);
        e.jugadores.push(Jugador { id: 7, nombre: "Luis".into() });
        let cambios = vec![crate::tablero_general::cambios_entidad::CambioEntidad::Propietarios(vec![7])];
        e.aplicar_delta(&DeltaPartida::EntidadCambiada { id: 12, cambios });
        let despues = vista_para(7, &e);
        let c = diferencias(&antes, &despues).unwrap();
        assert_eq!(ids(&c.entidades, |x| x.id), vec![12]);
        assert_eq!(c.entidades[0].archivos_adjuntos.len(), 1);

        let cambios = vec![crate::tablero_general::cambios_entidad::CambioEntidad::Propietarios(vec![])];
        e.aplicar_delta(&DeltaPartida::EntidadCambiada { id: 12, cambios });
        let c = diferencias(&despues, &vista_para(7, &e)).unwrap();
        assert_eq!(c.entidades_quitadas, vec![12]);
    }
}
