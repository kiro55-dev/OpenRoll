// src-tauri/src/tablero_general/estado.rs
//
// El estado de la partida y los cambios (deltas) que lo modifican. No depende de Tauri:
// solo de los modelos y del `Almacen`, así se puede probar con `cargo test`.
//
// Garantías de persistencia:
//  * Cada delta lleva un número de secuencia (`seq`) creciente y sin saltos.
//  * El snapshot guarda `ultimo_seq`: al cargar solo se reproducen los deltas con
//    `seq > ultimo_seq`. Así, aunque la app se cierre justo entre escribir el snapshot y
//    vaciar el log, ningún delta se aplica dos veces.
//  * El orden en disco = el orden de aplicación, porque `registrar` escribe mientras quien
//    llama tiene cogido el lock del estado.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

use crate::tablero_general::almacen::Almacen;
use crate::tablero_general::cambios_entidad::{self, CambioEntidad};
use crate::tablero_general::modelos::*;
use crate::tablero_general::papelera::{self, Borrado, GrupoPapelera};
use crate::tablero_general::tablero;
use crate::tablero_general::batalla;
use crate::tablero_general::variables::{self, normalizar_variables};

// ========================================================
// 1. DELTAS (eventos de la partida)
// ========================================================
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum DeltaPartida {
    TiradaRealizada(Tiradas),
    /// Comando `clean` (o `c`) en el chat: se vacía el historial de tiradas de la partida.
    HistorialTiradasLimpiado,
    /// Cambia el valor actual (p. ej. la vida) de un parámetro con máximo en una instancia.
    ValorActualModificado { id_instancia: u16, id_definicion: u16, delta: i16 },
    ZonaCreada(Zona),
    ZonaEliminada(Zona),
    ZonaModificada(Zona),
    MapaCreado(Zona, Mapa),
    MapaModificado(Mapa),
    MapaBorrado(Mapa),
    EntidadCreada(Entidad),
    EntidadBorrada(Entidad),
    /// La ficha entera. Solo queda para reproducir logs antiguos: los cambios nuevos van en `EntidadCambiada`.
    EntidadModificada(Entidad),
    /// Cambios de la ficha `id`, solo los campos que cambiaron (ver cambios_entidad.rs). Llegan también a
    /// la copia de la ficha de cada instancia suya.
    EntidadCambiada { id: u16, cambios: Vec<CambioEntidad> },
    /// La ficha `id` tiene una miniatura propia nueva (o `None`: vuelve a la automática de su foto).
    /// El archivo ya está escrito en `miniaturas/ficha/`; la anterior se libera sola (recursos.rs).
    MiniaturaFichaCambiada { id: u16, ruta: Option<String> },
    /// Define un parámetro nuevo (o reemplaza el de ese id). Las fichas lo reciben con su valor por defecto.
    ParametroCreado(DefinicionParametro),
    /// Cambia la configuración de un parámetro existente (mismo id). Las fichas conservan sus valores.
    ParametroModificado(DefinicionParametro),
    /// Quita un parámetro de la partida y, con él, su valor en todas las fichas e instancias.
    ParametroBorrado(u16),
    /// Nuevo orden de los parámetros (ids). Las fichas lo siguen.
    ParametrosReordenados(Vec<u16>),
    /// Define una variable nueva (o reemplaza la de ese id). Las fichas la reciben con su valor neutro.
    VariableCreada(DefinicionVariable),
    /// Cambia el nombre, la abreviatura, el neutro o la escala de una variable. Las fichas conservan sus valores.
    VariableModificada(DefinicionVariable),
    /// Quita una variable de la partida y su valor de todas las fichas.
    /// Quita una variable de la partida y su valor de todas las fichas, EN CASCADA: sale de las bases y opcionales de las
    /// derivadas, y las que se quedan sin bases también se borran (`variables::aplicar_borrado`).
    VariableBorrada(u16),
    /// Un grupo de variables nuevo (o reemplaza el de ese id).
    GrupoVariablesCreado(GrupoVariables),
    /// Otro nombre para un grupo de variables.
    GrupoVariablesRenombrado { id: u16, nombre: String },
    /// Se borra un grupo con todas sus variables (en cascada, como `VariableBorrada`).
    GrupoVariablesBorrado(u16),
    /// La partida guarda un conjunto de parámetros más (importado o copia de uno de serie), con su contenido entero.
    ConjuntoAnadido(ConjuntoGuardado),
    /// Pasa a usarse ese conjunto: el que se deja guarda lo editado, se cargan las definiciones del elegido y las fichas
    /// empiezan de cero (ver `conjuntos.rs`).
    ConjuntoActivado(u16),
    /// Otro nombre para un conjunto.
    ConjuntoRenombrado { id: u16, nombre: String },
    /// Se borra un conjunto guardado (nunca el activo).
    ConjuntoBorrado(u16),
    /// El host cambia lo que pueden hacer los jugadores (señalar, o todo lo visual): ver `jugadores::RestriccionJugadores`.
    RestriccionJugadoresCambiada(crate::tablero_general::jugadores::RestriccionJugadores),
    /// Nuevo orden de las variables (ids). Las fichas lo siguen.
    VariablesReordenadas(Vec<u16>),
    /// Se crea o cambia una lista de rangos (ya validada): las variables que la usan reciben sus opciones.
    ListaRangosGuardada(ListaRangos),
    /// Se borra una lista de rangos: las variables que la usaban se quedan sin rangos.
    ListaRangosBorrada(u16),
    /// La escala de resultados del conjunto activo (o ninguna). Ya validada.
    EscalaResultadoCambiada(Option<EscalaResultado>),
    /// Los archivos de texto por defecto del conjunto activo (la lista entera, ya validada y con sus ids).
    ArchivosTextoDefectoCambiados(Vec<ArchivoTextoDefecto>),
    /// Instancia nueva (o reemplaza la de ese id). Las reglas para construirla están en `instancias.rs`.
    InstanciaCreada(Instancia),
    /// Instancia cambiada entera: movida, quitada del tablero o una ficha única reutilizada.
    InstanciaModificada(Instancia),
    /// Deja de estar activa (desaparece).
    InstanciaBorrada(u16),
    /// Nuevo orden de «Fichas activas» (ids de arriba abajo): cada una recibe su posición en `orden`.
    InstanciasReordenadas(Vec<u16>),
    /// Borrado de fichas, un mapa o una zona: lo quitado se guarda en la papelera (ver papelera.rs).
    /// Sustituye a `EntidadBorrada`/`MapaBorrado`/`ZonaEliminada`, que solo quedan para logs antiguos.
    EnviadoAPapelera(GrupoPapelera),
    /// Ctrl+Z: el grupo con ese id sale de la papelera y vuelve a la partida.
    RestauradoDePapelera(u64),
    /// Se vacía la papelera (al cerrar la aplicación o cambiar de partida); sus archivos se liberan.
    PapeleraVaciada,
    /// Alta de un jugador en la partida (o reemplazo del de ese id). Ver jugadores.rs.
    JugadorRegistrado(Jugador),
    /// El jugador sale del registro de la partida y deja de ser propietario de nada (sus fichas pasan a ser solo
    /// del host, también las que estén en la papelera). Ver `comandos::eliminar_jugador`.
    JugadorEliminado(IdJugador),
    /// Solo para reproducir logs antiguos (había un único mapa público): deja compartido ese y ningún otro.
    MapaPublicoCambiado(Option<u16>),
    /// La casilla de un mapa: lo ven (o dejan de ver) los jugadores de la sala.
    MapaCompartido { id: u16, compartido: bool },
    /// Cambia la mazmorra del mapa (modo creador), con los cambios ya resueltos: ver `mazmorra.rs`.
    MazmorraCambiada { id_mapa: u16, cambios: crate::tablero_general::mazmorra::CambiosMazmorra },
    /// Una imagen entra en el banco de decoraciones (modo creador, herramienta Decorado). Ver `decoraciones.rs`.
    DecoracionAnadida(crate::tablero_general::decoraciones::Decoracion),
    DecoracionRenombrada { id: u16, nombre: String },
    /// Sale del banco (los decorados ya puestos con esa imagen siguen).
    DecoracionBorrada(u16),
    /// Se abre o se cierra una puerta (todos sus bordes, ya resueltos).
    PuertaAlternada { id_mapa: u16, bordes: Vec<crate::tablero_general::mazmorra::Borde>, abierta: bool },
    /// Empieza la batalla del mapa (ya resuelta: grupos, turno y vuelta 1). Ver `batalla.rs`.
    BatallaIniciada { id_mapa: u16, batalla: Batalla },
    /// Termina la batalla del mapa (todos sus grupos).
    BatallaTerminada { id_mapa: u16 },
    /// Pasa el turno de un grupo (ya resuelto: la instancia que lo tiene ahora y la vuelta en la que va).
    TurnoPasado { id_mapa: u16, id_grupo: u16, turno: u16, ronda: u32 },
    /// Los grupos de la batalla del mapa cambian (ya resueltos): una ficha que pasa a otro grupo, un grupo nuevo o fusionado...
    GruposBatallaCambiados { id_mapa: u16, grupos: Vec<GrupoBatalla>, siguiente_id: u16 },
    /// Una macro nueva o editada (entera, ya validada; ver macros/).
    MacroGuardada(Macro),
    /// Se borra una macro, y con ella todas sus asociaciones.
    MacroBorrada(u16),
    /// Una macro pasa a estar asociada a una ficha o a una instancia.
    MacroAsociada(AsociacionMacro),
    /// Se quita una asociación (a mano o con `QUIT`).
    MacroDesasociada(u32),
}

/// Línea de deltas.jsonl al LEER.
#[derive(Deserialize)]
struct LineaDelta {
    seq: u64,
    delta: DeltaPartida,
}

/// Línea de deltas.jsonl al ESCRIBIR (mismo formato, pero sin clonar el delta).
#[derive(Serialize)]
struct LineaDeltaRef<'a> {
    seq: u64,
    delta: &'a DeltaPartida,
}

// ========================================================
// 2. ESTADO GENERAL
// ========================================================
/// Versión del FORMATO de la partida en disco (snapshot y log). SUBIRLA cuando un cambio ya no lo entienden las versiones
/// anteriores del programa (un delta o una variante de enum nuevos, un campo que no se puede perder...). Una versión que
/// encuentra una partida de formato MAYOR no la abre ni la compacta: si lo hiciera, descartaría lo que no entiende y lo
/// borraría al guardar. Las partidas de antes de este campo cuentan como 0.
/// 2: mazmorras (`Mapa.mazmorra`, deltas `MazmorraCambiada` y `PuertaAlternada`).
/// 3: la luz que emite una instancia (`Instancia.luz`, dentro de `InstanciaModificada`).
/// 4: el candado de las puertas (`Muro.candado`, dentro de `MazmorraCambiada`).
/// 5: los decorados (`Mazmorra.decorados`) y el banco de decoraciones (`decoraciones`, deltas `Decoracion*`).
pub const VERSION_FORMATO: u32 = 5;

/// Solo la versión de formato, para leerla aunque el resto del snapshot no se pueda interpretar.
#[derive(Deserialize)]
struct CabeceraFormato {
    #[serde(default)]
    version_formato: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct EstadoPartida {
    /// Versión del formato con que se guardó (ver `VERSION_FORMATO`). `cargar` la deja en la del programa.
    #[serde(default)]
    pub version_formato: u32,
    /// Número del último delta ya incluido en este estado.
    #[serde(default)]
    pub ultimo_seq: u64,
    /// Parámetros comunes a todas las fichas. Las partidas anteriores a ellos arrancan con los de serie.
    #[serde(default = "parametros_por_defecto")]
    pub definiciones_parametros: Vec<DefinicionParametro>,
    /// Variables de las fichas (Fuerza «f»...), usables en el chat de dados. Ver variables.rs.
    #[serde(default)]
    pub definiciones_variables: Vec<DefinicionVariable>,
    /// Los grupos de esas variables (bases o derivadas), en su orden. Las partidas anteriores nacen con el de serie.
    #[serde(default = "grupos_por_defecto")]
    pub grupos_variables: Vec<GrupoVariables>,
    /// Las listas de rangos de las variables derivadas (ver rangos.rs). Son las «vivas» del conjunto activo, como las definiciones.
    #[serde(default)]
    pub listas_rangos: Vec<ListaRangos>,
    /// Cómo se nombra el resultado de una comparación del chat (ver escalas.rs). Es la «viva» del conjunto activo, como las
    /// definiciones de arriba. `None` = solo «Éxito» o «Fallo».
    #[serde(default)]
    pub escala_resultado: Option<EscalaResultado>,
    /// Los .txt con los que nace una ficha nueva (ver archivos_defecto.rs). Es la «viva» del conjunto activo, como las definiciones.
    #[serde(default)]
    pub archivos_texto_defecto: Vec<ArchivoTextoDefecto>,
    /// Los conjuntos de parámetros que guarda la partida (ver conjuntos.rs). Las definiciones de arriba son las del ACTIVO.
    /// Las partidas anteriores a los conjuntos lo reciben al cargar (`conjuntos::asegurar`).
    #[serde(default)]
    pub conjuntos_parametros: Vec<ConjuntoGuardado>,
    /// El conjunto que se está usando (`ConjuntoGuardado.id`).
    #[serde(default)]
    pub conjunto_activo: u16,
    #[serde(default)]
    pub zonas: Vec<Zona>,
    #[serde(default)]
    pub mapas: Vec<Mapa>,
    #[serde(default)]
    pub banco_entidades: Vec<Entidad>,
    #[serde(default)]
    pub instancias_activas: Vec<Instancia>,
    #[serde(default)]
    pub historial_tiradas: Vec<Tiradas>,
    /// Lo borrado que aún se puede restaurar con Ctrl+Z, del más antiguo al más reciente.
    #[serde(default)]
    pub papelera: Vec<GrupoPapelera>,
    /// Imágenes de fondo que un mapa tuvo y ya no tiene (se le puso otra). Siguen en el disco hasta que se vacía la papelera
    /// (al cerrar la aplicación o cambiar de partida): en Windows el webview mantiene abierto el archivo que enseñaba, así
    /// que no se puede borrar en el momento. Cuentan como referenciadas (`recursos::referencias`).
    #[serde(default)]
    pub imagenes_sustituidas: Vec<String>,
    /// El banco de decoraciones: las imágenes que el host puede poner como decorado en los mapas (solo el host lo ve).
    #[serde(default)]
    pub decoraciones: Vec<crate::tablero_general::decoraciones::Decoracion>,
    /// Jugadores registrados (sin el host). Sus ids son los de `Entidad.propietarios`.
    #[serde(default)]
    pub jugadores: Vec<Jugador>,
    /// Las macros de la partida (las del host y las de los jugadores). Ver macros/.
    #[serde(default)]
    pub macros: Vec<Macro>,
    /// A qué fichas e instancias está asociada cada macro.
    #[serde(default)]
    pub asociaciones_macro: Vec<AsociacionMacro>,
    /// Qué mapa tiene abierto el host (lo ven los jugadores). Efímero: no se guarda ni va al log, como el foco.
    #[serde(skip)]
    pub mapa_del_host: MapaDelHost,
    /// Lo que el host ha quitado a los jugadores (señalar, o todo lo visual). Se guarda con la partida: al volver a abrirla sigue igual.
    #[serde(default)]
    pub restriccion_jugadores: crate::tablero_general::jugadores::RestriccionJugadores,
    /// Hay una macro ejecutándose: lo que ella cambia no vuelve a disparar las de turno (ver `partida::registrar`). Efímero.
    #[serde(skip)]
    pub macros_en_curso: bool,
    /// Lo que deshace cada edición de mazmorra hecha en esta sesión (mapa, cambios inversos), la última al final. Efímero: Ctrl+Z en el modo creador.
    #[serde(skip)]
    pub deshacer_mazmorra: Vec<(u16, crate::tablero_general::mazmorra::CambiosMazmorra)>,
    /// Lo mismo para rehacer lo que se acaba de deshacer (Ctrl+Mayús+Z). Una edición nueva lo vacía. Efímero.
    #[serde(skip)]
    pub rehacer_mazmorra: Vec<(u16, crate::tablero_general::mazmorra::CambiosMazmorra)>,
    /// Lo que ven ahora las fichas de los jugadores en cada mapa con mazmorra (ver vision.rs). Efímero: se calcula al cargar
    /// y tras cada cambio que la afecte (`partida::registrar`).
    #[serde(skip)]
    pub vision: std::collections::HashMap<u16, crate::tablero_general::vision::VisionMapa>,
}

/// El mapa que el host tiene abierto y el último COMPARTIDO que abrió: el jugador sigue al host, pero si este entra
/// en un mapa que no se comparte, el jugador se queda en el último que sí. Ver `visibilidad::mapa_visible`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapaDelHost {
    pub abierto: Option<u16>,
    pub ultimo_publico: Option<u16>,
}

impl EstadoPartida {
    /// Quita las asociaciones de macro cuya ficha o instancia ya no existe (tras vaciar la papelera: mientras algo está en ella
    /// se conserva lo suyo, porque puede volver con Ctrl+Z y sus ids están reservados).
    fn podar_asociaciones_macro(&mut self) {
        let fichas: Vec<u16> = self.banco_entidades.iter().map(|e| e.id).collect();
        let instancias: Vec<u16> = self.instancias_activas.iter().map(|i| i.id_instancia).collect();
        // Las macros de un personaje que ya no existe se van con él
        let huerfanas: Vec<u16> = self.macros.iter().filter(|m| m.propietaria.is_some_and(|p| !fichas.contains(&p))).map(|m| m.id).collect();
        self.macros.retain(|m| !huerfanas.contains(&m.id));
        self.asociaciones_macro.retain(|a| !huerfanas.contains(&a.id_macro));
        self.asociaciones_macro.retain(|a| match a.destino {
            DestinoMacro::Ficha(id) => fichas.contains(&id),
            DestinoMacro::Instancia(id) => instancias.contains(&id),
        });
    }

    /// Quita `jugador` de los propietarios de todas las fichas: el banco, las instancias y la papelera.
    fn quitar_propietario(&mut self, jugador: IdJugador) {
        let limpiar = |e: &mut Entidad| e.propietarios.retain(|p| *p != jugador);
        self.banco_entidades.iter_mut().for_each(limpiar);
        self.instancias_activas.iter_mut().for_each(|i| limpiar(&mut i.base));
        for grupo in self.papelera.iter_mut() {
            for borrado in grupo.borrados.iter_mut() {
                match borrado {
                    Borrado::Entidad { entidad, instancias } => {
                        limpiar(entidad);
                        instancias.iter_mut().for_each(|i| limpiar(&mut i.base));
                    }
                    Borrado::Mapa { instancias, retiradas, .. } => {
                        instancias.iter_mut().chain(retiradas.iter_mut()).for_each(|i| limpiar(&mut i.base));
                    }
                    Borrado::Zona { entidades, instancias, retiradas, .. } => {
                        entidades.iter_mut().for_each(limpiar);
                        instancias.iter_mut().chain(retiradas.iter_mut()).for_each(|i| limpiar(&mut i.base));
                    }
                }
            }
        }
    }
}

// A mano y no con derive: una partida nueva también nace con los parámetros de serie.
impl Default for EstadoPartida {
    fn default() -> Self {
        Self {
            version_formato: VERSION_FORMATO,
            ultimo_seq: 0,
            definiciones_parametros: parametros_por_defecto(),
            definiciones_variables: Vec::new(),
            grupos_variables: grupos_por_defecto(),
            listas_rangos: Vec::new(),
            escala_resultado: None,
            archivos_texto_defecto: Vec::new(),
            conjuntos_parametros: crate::tablero_general::conjuntos::conjuntos_iniciales(),
            conjunto_activo: 1,
            zonas: Vec::new(),
            mapas: Vec::new(),
            banco_entidades: Vec::new(),
            instancias_activas: Vec::new(),
            historial_tiradas: Vec::new(),
            papelera: Vec::new(),
            imagenes_sustituidas: Vec::new(),
            decoraciones: Vec::new(),
            jugadores: Vec::new(),
            macros: Vec::new(),
            asociaciones_macro: Vec::new(),
            mapa_del_host: MapaDelHost::default(),
            restriccion_jugadores: Default::default(),
            macros_en_curso: false,
            deshacer_mazmorra: Vec::new(),
            rehacer_mazmorra: Vec::new(),
            vision: Default::default(),
        }
    }
}

/// Qué pasó al cargar la partida (para mostrarlo en el log y en los tests).
#[derive(Debug, Default)]
pub struct InformeCarga {
    pub deltas_aplicados: usize,
    pub deltas_ya_incluidos: usize,
    pub lineas_invalidas: usize,
    pub partida_corrupta_respaldada_en: Option<PathBuf>,
    /// No había `partida.json` (partida recién creada) o era ilegible: se empieza con el estado de serie.
    pub partida_nueva: bool,
}

impl InformeCarga {
    /// Si hay deltas por consolidar, líneas basura o la partida es nueva (así sus parámetros de serie
    /// quedan escritos en su `partida.json` desde el principio) conviene reescribir el snapshot.
    pub fn conviene_compactar(&self) -> bool {
        self.deltas_aplicados > 0 || self.deltas_ya_incluidos > 0 || self.lineas_invalidas > 0 || self.partida_nueva
    }
}

impl EstadoPartida {
    // Aplica un delta modificando el estado en memoria (lógica sin cambios respecto a tu versión)
    pub fn aplicar_delta(&mut self, delta: &DeltaPartida) {
        match delta {
            DeltaPartida::TiradaRealizada(tirada) => {
                self.historial_tiradas.insert(0, tirada.clone());
                if self.historial_tiradas.len() > 20 {
                    self.historial_tiradas.pop();
                }
            }
            DeltaPartida::HistorialTiradasLimpiado => self.historial_tiradas.clear(),
            DeltaPartida::ValorActualModificado { id_instancia, id_definicion, delta } => {
                let mut unica = None;
                if let Some(inst) = self.instancias_activas.iter_mut().find(|i| i.id_instancia == *id_instancia) {
                    if let Some(v) = inst.valores_actuales.iter_mut().find(|v| v.id_definicion == *id_definicion) {
                        v.valor = v.valor.saturating_add(*delta);
                        if inst.base.es_unico {
                            unica = Some((inst.base.id, v.valor));
                        }
                    }
                }
                // Una ficha ÚNICA recuerda su valor actual aunque se borre su instancia (la ficha y la copia de cada instancia suya)
                if let Some((id_ficha, valor)) = unica {
                    let bases = self.banco_entidades.iter_mut().chain(self.instancias_activas.iter_mut().map(|i| &mut i.base));
                    for base in bases.filter(|b| b.id == id_ficha) {
                        if let Some(a) = base.actuales.iter_mut().find(|a| a.id_definicion == *id_definicion) {
                            a.valor = valor;
                        }
                    }
                }
            }
            DeltaPartida::ZonaCreada(zona) => {
                if let Some(pos) = self.zonas.iter().position(|z| z.id == zona.id) {
                    self.zonas[pos] = zona.clone();
                } else {
                    self.zonas.push(zona.clone());
                }
            }
            DeltaPartida::ZonaEliminada(zona) => {
                // 1. Sacamos los IDs de los mapas que pertenecían a esta zona
                let mapas_eliminados: Vec<u16> = self
                    .mapas
                    .iter()
                    .filter(|m| m.id_zona == zona.id)
                    .map(|m| m.id)
                    .collect();

                // 2. Eliminamos la zona y sus mapas
                self.zonas.retain(|z| z.id != zona.id);
                self.mapas.retain(|m| m.id_zona != zona.id);

                // 3. Procesamos las instancias activas
                self.instancias_activas.retain_mut(|inst| {
                    let estaba_en_mapa_afectado = inst
                        .id_mapa
                        .map_or(false, |id_m| mapas_eliminados.contains(&id_m));
                    let pertenece_a_zona = inst.base.zona_id == zona.id;

                    if estaba_en_mapa_afectado || pertenece_a_zona {
                        if inst.base.es_unico {
                            // ÚNICA: se conserva, sin mapa y desactivada
                            if estaba_en_mapa_afectado {
                                inst.id_mapa = None;
                                inst.coordenadas = Coordenada::NoPuesto;
                            }
                            inst.activo = false;
                            true
                        } else {
                            false
                        }
                    } else {
                        true
                    }
                });

                // 4. En el banco de entidades, conservamos las únicas
                self.banco_entidades
                    .retain(|ent| ent.es_unico || ent.zona_id != zona.id);
            }
            DeltaPartida::ZonaModificada(zona) => {
                if let Some(pos) = self.zonas.iter().position(|z| z.id == zona.id) {
                    self.zonas[pos] = zona.clone();
                }
            }
            DeltaPartida::MapaCreado(zona, mapa) => {
                let mut nuevo_mapa = mapa.clone();
                nuevo_mapa.id_zona = zona.id;

                if let Some(pos) = self.mapas.iter().position(|m| m.id == nuevo_mapa.id) {
                    self.mapas[pos] = nuevo_mapa;
                } else {
                    self.mapas.push(nuevo_mapa);
                }
            }
            DeltaPartida::MapaModificado(mapa) => {
                if let Some(pos) = self.mapas.iter().position(|m| m.id == mapa.id) {
                    if let Some(vieja) = self.mapas[pos].url_imagen_fondo.clone().filter(|v| mapa.url_imagen_fondo.as_ref() != Some(v)) {
                        self.sustituir_imagen(vieja);
                    }
                    self.mapas[pos] = mapa.clone();

                    // Si la rejilla o el tamaño cambian, una ficha podría quedar fuera: vuelve al borde.
                    self.reencajar_instancias(|i| i.id_mapa == Some(mapa.id));
                }
            }
            DeltaPartida::MapaBorrado(mapa) => {
                self.mapas.retain(|m| m.id != mapa.id);

                self.instancias_activas.retain_mut(|inst| {
                    if inst.id_mapa == Some(mapa.id) {
                        if inst.base.es_unico {
                            inst.id_mapa = None;
                            inst.activo = false;
                            inst.coordenadas = Coordenada::NoPuesto;
                            true
                        } else {
                            false
                        }
                    } else {
                        true
                    }
                });
            }
            DeltaPartida::EntidadCreada(entidad) => {
                if let Some(pos) = self.banco_entidades.iter().position(|e| e.id == entidad.id) {
                    self.banco_entidades[pos] = entidad.clone();
                } else {
                    self.banco_entidades.push(entidad.clone());
                }
            }
            DeltaPartida::EntidadModificada(entidad) => {
                // 1. Actualizamos la plantilla base en el banco de entidades
                if let Some(pos) = self.banco_entidades.iter().position(|e| e.id == entidad.id) {
                    self.banco_entidades[pos] = entidad.clone();
                }

                // 2. Sincronizamos la información base en todas las instancias activas de esta entidad
                for inst in self.instancias_activas.iter_mut() {
                    if inst.base.id == entidad.id {
                        inst.base = entidad.clone();
                    }
                }

                // 3. Si el cuerpo creció, puede salirse del mapa: se reencaja
                self.reencajar_instancias(|i| i.base.id == entidad.id);
            }
            DeltaPartida::EntidadCambiada { id, cambios } => {
                // Plantilla del banco y copia de cada instancia activa de esa ficha
                let bases = self
                    .banco_entidades
                    .iter_mut()
                    .chain(self.instancias_activas.iter_mut().map(|i| &mut i.base));
                for base in bases.filter(|b| b.id == *id) {
                    cambios_entidad::aplicar(base, cambios);
                }
                // Los valores actuales de una ficha única que se escriben en la ficha llegan a su instancia
                if let Some(CambioEntidad::Actuales(nuevos)) = cambios.iter().rev().find(|c| matches!(c, CambioEntidad::Actuales(_))) {
                    for inst in self.instancias_activas.iter_mut().filter(|i| i.base.id == *id && i.base.es_unico) {
                        for n in nuevos {
                            if let Some(v) = inst.valores_actuales.iter_mut().find(|v| v.id_definicion == n.id_definicion) {
                                v.valor = n.valor;
                            }
                        }
                    }
                }
                // La luz de una ficha única que se escribe en la ficha llega a su instancia
                if let Some(CambioEntidad::Luz(l)) = cambios.iter().rev().find(|c| matches!(c, CambioEntidad::Luz(_))) {
                    for inst in self.instancias_activas.iter_mut().filter(|i| i.base.id == *id && i.base.es_unico) {
                        inst.luz = *l;
                    }
                }
                // Si el cuerpo creció, puede salirse del mapa: se reencaja
                if cambios.iter().any(|c| matches!(c, CambioEntidad::Cuerpo(_))) {
                    self.reencajar_instancias(|i| i.base.id == *id);
                }
            }
            DeltaPartida::MiniaturaFichaCambiada { id, ruta } => {
                // Plantilla del banco y copia de cada instancia activa de esa ficha
                let bases = self
                    .banco_entidades
                    .iter_mut()
                    .chain(self.instancias_activas.iter_mut().map(|i| &mut i.base));
                for base in bases.filter(|b| b.id == *id) {
                    base.miniatura_url = ruta.clone();
                }
            }
            DeltaPartida::EntidadBorrada(entidad) => {
                // 1. La eliminamos del banco de entidades
                self.banco_entidades.retain(|e| e.id != entidad.id);

                // 2. Se eliminan todas las instancias asociadas en el tablero/activas
                self.instancias_activas.retain(|inst| inst.base.id != entidad.id);
            }
            DeltaPartida::ParametroCreado(def) | DeltaPartida::ParametroModificado(def) => {
                match self.definiciones_parametros.iter().position(|d| d.id == def.id) {
                    Some(pos) => self.definiciones_parametros[pos] = def.clone(),
                    None => self.definiciones_parametros.push(def.clone()),
                }
                self.ajustar_a_definiciones();
            }
            DeltaPartida::ParametroBorrado(id) => {
                self.definiciones_parametros.retain(|d| d.id != *id);
                self.ajustar_a_definiciones();
            }
            DeltaPartida::InstanciaCreada(inst) | DeltaPartida::InstanciaModificada(inst) => {
                // ¿Ya estaba a la vista en este mismo mapa? Si no, al llegar puede entrar en una batalla (ver `batalla::al_llegar`)
                let antes_visible_aqui = self
                    .instancias_activas
                    .iter()
                    .find(|i| i.id_instancia == inst.id_instancia)
                    .is_some_and(|i| i.id_mapa == inst.id_mapa && !i.oculto);
                if let Some(pos) = self.instancias_activas.iter().position(|i| i.id_instancia == inst.id_instancia) {
                    self.instancias_activas[pos] = inst.clone();
                } else if matches!(delta, DeltaPartida::InstanciaCreada(_)) {
                    self.instancias_activas.push(inst.clone());
                }
                // Una ficha ÚNICA recuerda su luz aunque se borre su instancia (la ficha y la copia de cada instancia suya)
                if inst.base.es_unico {
                    let bases = self.banco_entidades.iter_mut().chain(self.instancias_activas.iter_mut().map(|i| &mut i.base));
                    for base in bases.filter(|b| b.id == inst.base.id) {
                        base.luz = inst.luz;
                    }
                }
                batalla::al_llegar(self, inst.id_instancia, antes_visible_aqui);
            }
            DeltaPartida::InstanciaBorrada(id) => {
                self.instancias_activas.retain(|i| i.id_instancia != *id);
                self.asociaciones_macro.retain(|a| a.destino != DestinoMacro::Instancia(*id));
                self.podar_valores_guardados(); // su id puede reutilizarse: la nueva no hereda lo de la vieja en otros conjuntos
            }
            DeltaPartida::InstanciasReordenadas(ids) => {
                for inst in self.instancias_activas.iter_mut() {
                    if let Some(pos) = ids.iter().position(|id| *id == inst.id_instancia) {
                        inst.orden = pos as u16;
                    }
                }
            }
            DeltaPartida::ParametrosReordenados(ids) => {
                // Los que no aparezcan en la lista (no debería pasar) se quedan al final, en su orden
                self.definiciones_parametros
                    .sort_by_key(|d| ids.iter().position(|i| *i == d.id).unwrap_or(usize::MAX));
                self.ajustar_a_definiciones();
            }
            DeltaPartida::VariableCreada(def) | DeltaPartida::VariableModificada(def) => {
                match self.definiciones_variables.iter().position(|d| d.id == def.id) {
                    Some(pos) => self.definiciones_variables[pos] = def.clone(),
                    None => self.definiciones_variables.push(def.clone()),
                }
                self.ajustar_a_definiciones();
            }
            DeltaPartida::VariableBorrada(id) => {
                variables::aplicar_borrado(&mut self.definiciones_variables, &[*id]);
                self.ajustar_a_definiciones();
            }
            DeltaPartida::GrupoVariablesCreado(grupo) => {
                match self.grupos_variables.iter().position(|g| g.id == grupo.id) {
                    Some(pos) => self.grupos_variables[pos] = grupo.clone(),
                    None => self.grupos_variables.push(grupo.clone()),
                }
            }
            DeltaPartida::GrupoVariablesRenombrado { id, nombre } => {
                if let Some(g) = self.grupos_variables.iter_mut().find(|g| g.id == *id) {
                    g.nombre = nombre.clone();
                }
            }
            DeltaPartida::GrupoVariablesBorrado(id) => {
                let suyas: Vec<u16> = self.definiciones_variables.iter().filter(|d| d.grupo == *id).map(|d| d.id).collect();
                variables::aplicar_borrado(&mut self.definiciones_variables, &suyas);
                self.grupos_variables.retain(|g| g.id != *id);
                self.ajustar_a_definiciones();
            }
            DeltaPartida::ConjuntoAnadido(c) => match self.conjuntos_parametros.iter().position(|g| g.id == c.id) {
                Some(pos) => self.conjuntos_parametros[pos] = c.clone(),
                None => self.conjuntos_parametros.push(c.clone()),
            },
            DeltaPartida::ConjuntoActivado(id) => self.activar_conjunto(*id),
            DeltaPartida::ConjuntoRenombrado { id, nombre } => {
                // El activo guarda sus definiciones vivas en otro sitio, pero el nombre sí está en su ficha
                if let Some(c) = self.conjuntos_parametros.iter_mut().find(|c| c.id == *id) {
                    c.contenido.nombre = nombre.clone();
                }
            }
            DeltaPartida::RestriccionJugadoresCambiada(r) => self.restriccion_jugadores = *r,
            DeltaPartida::ConjuntoBorrado(id) => {
                if *id != self.conjunto_activo {
                    self.conjuntos_parametros.retain(|c| c.id != *id);
                    // Sus macros (y lo que tenían asociado) se van con él
                    let suyas: Vec<u16> = self.macros.iter().filter(|m| m.conjunto == Some(*id)).map(|m| m.id).collect();
                    self.macros.retain(|m| m.conjunto != Some(*id));
                    self.asociaciones_macro.retain(|a| !suyas.contains(&a.id_macro));
                }
            }
            DeltaPartida::EscalaResultadoCambiada(escala) => self.escala_resultado = escala.clone(),
            DeltaPartida::ArchivosTextoDefectoCambiados(lista) => self.archivos_texto_defecto = lista.clone(),
            DeltaPartida::ListaRangosGuardada(lista) => {
                match self.listas_rangos.iter().position(|l| l.id == lista.id) {
                    Some(pos) => self.listas_rangos[pos] = lista.clone(),
                    None => self.listas_rangos.push(lista.clone()),
                }
                self.ajustar_a_definiciones();
            }
            DeltaPartida::ListaRangosBorrada(id) => {
                self.listas_rangos.retain(|l| l.id != *id);
                self.ajustar_a_definiciones();
            }
            DeltaPartida::VariablesReordenadas(ids) => {
                self.definiciones_variables
                    .sort_by_key(|d| ids.iter().position(|i| *i == d.id).unwrap_or(usize::MAX));
                self.ajustar_a_definiciones();
            }
            DeltaPartida::EnviadoAPapelera(grupo) => papelera::aplicar_envio(self, grupo),
            DeltaPartida::RestauradoDePapelera(id) => papelera::aplicar_restauracion(self, *id),
            DeltaPartida::PapeleraVaciada => {
                self.papelera.clear();
                self.imagenes_sustituidas.clear();
                self.podar_valores_guardados(); // las fichas y instancias que se iban a restaurar ya no existen
                self.podar_asociaciones_macro();
            }
            DeltaPartida::JugadorRegistrado(jugador) => match self.jugadores.iter().position(|j| j.id == jugador.id) {
                Some(pos) => self.jugadores[pos] = jugador.clone(),
                None => self.jugadores.push(jugador.clone()),
            },
            DeltaPartida::JugadorEliminado(id) => {
                self.jugadores.retain(|j| j.id != *id);
                self.quitar_propietario(*id);
                // Sus macros se van con él (y las asociaciones de esas macros)
                let suyas: Vec<u16> = self.macros.iter().filter(|m| m.autor == *id).map(|m| m.id).collect();
                self.macros.retain(|m| m.autor != *id);
                self.asociaciones_macro.retain(|a| !suyas.contains(&a.id_macro));
            }
            DeltaPartida::MacroGuardada(m) => match self.macros.iter().position(|x| x.id == m.id) {
                Some(pos) => self.macros[pos] = m.clone(),
                None => self.macros.push(m.clone()),
            },
            DeltaPartida::MacroBorrada(id) => {
                self.macros.retain(|m| m.id != *id);
                self.asociaciones_macro.retain(|a| a.id_macro != *id);
            }
            DeltaPartida::MacroAsociada(a) => {
                if self.macros.iter().any(|m| m.id == a.id_macro) && !self.asociaciones_macro.iter().any(|x| x.id == a.id) {
                    self.asociaciones_macro.push(a.clone());
                }
            }
            DeltaPartida::MacroDesasociada(id) => self.asociaciones_macro.retain(|a| a.id != *id),
            DeltaPartida::MapaPublicoCambiado(id) => {
                for m in self.mapas.iter_mut() {
                    m.compartido = Some(m.id) == *id;
                }
            }
            DeltaPartida::MapaCompartido { id, compartido } => {
                if let Some(m) = self.mapas.iter_mut().find(|m| m.id == *id) {
                    m.compartido = *compartido;
                }
            }
            DeltaPartida::MazmorraCambiada { id_mapa, cambios } => {
                if let Some(m) = self.mapas.iter_mut().find(|m| m.id == *id_mapa) {
                    // La imagen de un decorado que se quita espera a la papelera, como un fondo sustituido: el webview la puede
                    // tener abierta, y un Ctrl+Z del modo creador la vuelve a necesitar.
                    let antes: Vec<String> = if cambios.toca_decorados() {
                        crate::tablero_general::mazmorra::rutas_de_decorados(m).map(str::to_string).collect()
                    } else {
                        vec![]
                    };
                    crate::tablero_general::mazmorra::aplicar(m, cambios);
                    if !antes.is_empty() {
                        let quedan: HashSet<&str> = crate::tablero_general::mazmorra::rutas_de_decorados(m).collect();
                        let idas: Vec<String> = antes.into_iter().filter(|r| !quedan.contains(r.as_str())).collect();
                        for r in idas {
                            self.sustituir_imagen(r);
                        }
                    }
                }
            }
            DeltaPartida::DecoracionAnadida(d) => {
                if !self.decoraciones.iter().any(|x| x.id == d.id) {
                    self.decoraciones.push(d.clone());
                }
            }
            DeltaPartida::DecoracionRenombrada { id, nombre } => {
                if let Some(d) = self.decoraciones.iter_mut().find(|d| d.id == *id) {
                    d.nombre = nombre.clone();
                }
            }
            DeltaPartida::DecoracionBorrada(id) => {
                if let Some(pos) = self.decoraciones.iter().position(|d| d.id == *id) {
                    let d = self.decoraciones.remove(pos);
                    self.sustituir_imagen(d.ruta);
                }
            }
            DeltaPartida::PuertaAlternada { id_mapa, bordes, abierta } => {
                if let Some(m) = self.mapas.iter_mut().find(|m| m.id == *id_mapa) {
                    crate::tablero_general::mazmorra::poner_puertas(m, bordes, *abierta);
                }
            }
            DeltaPartida::BatallaIniciada { id_mapa, batalla } => {
                if let Some(m) = self.mapas.iter_mut().find(|m| m.id == *id_mapa) {
                    m.batalla = Some(batalla.clone());
                }
            }
            DeltaPartida::BatallaTerminada { id_mapa } => {
                if let Some(m) = self.mapas.iter_mut().find(|m| m.id == *id_mapa) {
                    m.batalla = None;
                }
            }
            DeltaPartida::GruposBatallaCambiados { id_mapa, grupos, siguiente_id } => {
                if let Some(b) = self.mapas.iter_mut().find(|m| m.id == *id_mapa).and_then(|m| m.batalla.as_mut()) {
                    b.grupos = grupos.clone();
                    b.siguiente_id = *siguiente_id;
                }
            }
            DeltaPartida::TurnoPasado { id_mapa, id_grupo, turno, ronda } => {
                let grupo = self
                    .mapas
                    .iter_mut()
                    .find(|m| m.id == *id_mapa)
                    .and_then(|m| m.batalla.as_mut())
                    .and_then(|b| b.grupos.iter_mut().find(|g| g.id == *id_grupo));
                if let Some(g) = grupo {
                    g.turno = Some(*turno);
                    g.ronda = *ronda;
                    // Si le toca a una instancia oculta, se activa (ver `batalla::sanear`)
                    batalla::activar(self, &[*turno]);
                }
            }
        }
        // Las batallas siguen a las instancias (quien sale del mapa o se oculta sale de ella)
        if self.mapas.iter().any(|m| m.batalla.is_some()) {
            batalla::sanear(self);
        }
    }

    /// Deja las fichas e instancias acordes con las definiciones: un parámetro por definición y en su
    /// orden (rellena con el valor por defecto, quita los de definiciones que ya no existen) y solo
    /// lleva valor actual lo que sigue teniendo máximo.
    /// Mete dentro de su mapa las instancias colocadas que cumplan `filtro` (tras cambiar la rejilla,
    /// el tamaño del mapa o el cuerpo de la ficha).
    /// Una imagen que deja de usarse espera a la papelera (`imagenes_sustituidas`): ver `MapaModificado`.
    fn sustituir_imagen(&mut self, ruta: String) {
        if !self.imagenes_sustituidas.contains(&ruta) {
            self.imagenes_sustituidas.push(ruta);
        }
    }

    fn reencajar_instancias(&mut self, filtro: impl Fn(&Instancia) -> bool) {
        for inst in self.instancias_activas.iter_mut().filter(|i| filtro(i)) {
            let (Coordenada::Casilla(c), Some(id_mapa)) = (inst.coordenadas, inst.id_mapa) else { continue };
            let Some(mapa) = self.mapas.iter().find(|m| m.id == id_mapa) else { continue };
            let lados = tablero::lados_instancia(inst);
            inst.coordenadas = Coordenada::Casilla(tablero::encajar(tablero::Rejilla::de(mapa), c, lados));
        }
    }

    pub fn ajustar_a_definiciones(&mut self) {
        // Las variables sin grupo (de antes de los grupos) pasan al primero de bases
        variables::asegurar_grupos(&mut self.grupos_variables, &mut self.definiciones_variables);
        // Cada variable con una lista de rangos lleva una copia de sus opciones (y una lista que ya no existe se quita)
        crate::tablero_general::rangos::normalizar_rangos(&mut self.listas_rangos, &mut self.definiciones_variables);
        // Una derivada pierde los parámetros que ya no valen de fuente (borrados, de texto, calculados) y desaparece si se queda sin ninguna
        variables::limpiar_parametros_fuente(&mut self.definiciones_variables, &self.definiciones_parametros);
        let vars = self.definiciones_variables.clone();
        // Un parámetro calculado no puede usar variables que ya no existen
        variables::limpiar_calculos(&mut self.definiciones_parametros, &vars);
        let defs = self.definiciones_parametros.clone();
        for e in self.banco_entidades.iter_mut() {
            normalizar_parametros(&defs, &mut e.parametros);
            normalizar_variables(&vars, &mut e.variables);
            variables::recalcular_parametros(&defs, &vars, e);
            normalizar_pasos(&defs, &mut e.pasos_valor);
            crate::tablero_general::instancias::normalizar_actuales(&defs, e, &[]);
        }
        for i in self.instancias_activas.iter_mut() {
            normalizar_parametros(&defs, &mut i.base.parametros);
            normalizar_variables(&vars, &mut i.base.variables);
            variables::recalcular_parametros(&defs, &vars, &mut i.base);
            normalizar_pasos(&defs, &mut i.base.pasos_valor);
            crate::tablero_general::instancias::normalizar_actuales(&defs, &mut i.base, &i.valores_actuales);
            // Un valor actual por cada parámetro con máximo, en el orden de las definiciones. Uno que
            // gana el máximo después de crearse la instancia empieza lleno (en el valor de la ficha).
            let antes = std::mem::take(&mut i.valores_actuales);
            i.valores_actuales = crate::tablero_general::instancias::valores_iniciales(&defs, &i.base)
                .into_iter()
                .map(|nuevo| antes.iter().find(|v| v.id_definicion == nuevo.id_definicion).cloned().unwrap_or(nuevo))
                .collect();
        }
    }

    /// Aplica el delta en memoria Y lo añade al log en disco, con el siguiente `seq`.
    /// Llamar siempre con el lock del estado cogido.
    pub fn registrar(&mut self, almacen: &Almacen, delta: DeltaPartida) -> Result<(), String> {
        let seq = self.ultimo_seq + 1;
        self.aplicar_delta(&delta);
        self.ultimo_seq = seq;

        // El cambio ya está en memoria aunque el disco falle; el error se devuelve para que se vea.
        let linea = serde_json::to_string(&LineaDeltaRef { seq, delta: &delta })
            .map_err(|e| format!("no se pudo serializar el delta {seq}: {e}"))?;
        almacen
            .anadir_delta(&linea)
            .map_err(|e| format!("no se pudo guardar el delta {seq}: {e}"))
    }
}

// ========================================================
// 3. CARGA Y COMPACTACIÓN
// ========================================================

/// Lee `partida.json` y reproduce encima los deltas pendientes.
/// Falla (y la app no debe arrancar) solo si el disco no se puede LEER: seguir adelante
/// con un estado vacío y guardarlo después destruiría una partida que quizá está bien.
/// Un JSON ilegible se aparta a `partida.corrupta-*.json` y se continúa.
pub fn cargar(almacen: &Almacen) -> Result<(EstadoPartida, InformeCarga), String> {
    let mut informe = InformeCarga::default();

    let mut estado = match almacen
        .leer_partida()
        .map_err(|e| format!("no se pudo leer partida.json: {e}"))?
    {
        None => {
            informe.partida_nueva = true;
            EstadoPartida::para_partida_nueva()
        }
        Some(json) => match {
            // Antes que nada: una partida guardada por una versión MÁS NUEVA no se abre (ni se aparta, ni se compacta)
            if let Ok(c) = serde_json::from_str::<CabeceraFormato>(&json) {
                if c.version_formato > VERSION_FORMATO {
                    return Err(format!(
                        "Esta partida se guardó con una versión más nueva de OpenRoll (formato {}; esta versión llega al {}). Actualiza la app para abrirla: no se ha modificado nada.",
                        c.version_formato, VERSION_FORMATO
                    ));
                }
            }
            serde_json::from_str::<EstadoPartida>(&json)
        } {
            Ok(mut e) => {
                // Una partida de antes de los conjuntos recibe uno con lo que ya tenía (antes de reproducir el log)
                crate::tablero_general::conjuntos::asegurar(&mut e);
                e
            }
            Err(err) => {
                eprintln!("[partida] partida.json ilegible ({err}); se aparta y se empieza vacío");
                informe.partida_corrupta_respaldada_en = almacen.respaldar_partida_corrupta();
                informe.partida_nueva = true;
                EstadoPartida::para_partida_nueva()
            }
        },
    };

    let lineas = almacen
        .leer_deltas()
        .map_err(|e| format!("no se pudo leer deltas.jsonl: {e}"))?;

    let mut ilegibles: Vec<String> = Vec::new();
    for linea in lineas.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if let Ok(l) = serde_json::from_str::<LineaDelta>(linea) {
            if l.seq <= estado.ultimo_seq {
                informe.deltas_ya_incluidos += 1; // ya estaba dentro del snapshot
                continue;
            }
            estado.aplicar_delta(&l.delta);
            estado.ultimo_seq = l.seq;
            informe.deltas_aplicados += 1;
        } else if let Ok(d) = serde_json::from_str::<DeltaPartida>(linea) {
            // Formato antiguo (sin seq), solo aparece una vez al migrar datos viejos.
            estado.aplicar_delta(&d);
            estado.ultimo_seq += 1;
            informe.deltas_aplicados += 1;
        } else {
            // Típicamente la última línea, cortada por un cierre brusco.
            informe.lineas_invalidas += 1;
            ilegibles.push(linea.to_string());
            eprintln!("[partida] línea de deltas ignorada: {linea:.80}");
        }
    }

    // Lo que no se ha podido leer no se tira: se aparta para que no se pierda al vaciar el log en la compactación
    if !ilegibles.is_empty() {
        almacen.apartar_deltas_ilegibles(&ilegibles);
    }
    estado.version_formato = VERSION_FORMATO;

    // Fichas de versiones anteriores (o anteriores a un cambio de definiciones): un parámetro
    // por definición, y la visibilidad fija aplicada. No es un delta: el resultado no cambia de
    // significado, y se queda guardado en la siguiente compactación.
    estado.ajustar_a_definiciones();

    // La visión de los jugadores no se guarda: se calcula al cargar
    crate::tablero_general::vision::recalcular_todo(&mut estado);
    Ok((estado, informe))
}

/// Escribe el snapshot de forma atómica y vacía el log.
/// Con el lock del estado cogido. Si se corta tras el snapshot y antes de vaciar el log,
/// `cargar` descarta esos deltas por su `seq`.
pub fn compactar(almacen: &Almacen, estado: &EstadoPartida) -> Result<(), String> {
    let json = serde_json::to_string_pretty(estado)
        .map_err(|e| format!("no se pudo serializar la partida: {e}"))?;
    almacen
        .escribir_partida(&json)
        .map_err(|e| format!("no se pudo escribir partida.json: {e}"))?;
    almacen
        .vaciar_deltas()
        .map_err(|e| format!("no se pudo vaciar deltas.jsonl: {e}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tablero_general::almacen::pruebas::dir_temporal;
    use std::fs::{self, OpenOptions};
    use std::io::Write;

    fn zona(id: u16) -> Zona {
        Zona { id, nombre: format!("Zona {id}"), orden: 0 }
    }

    pub(crate) fn mapa(id: u16, id_zona: u16) -> Mapa {
        Mapa {
            id,
            id_zona,
            nombre: id.to_string(),
            url_imagen_fondo: Some("imagenes/x.png".into()),
            ancho: 1000,
            alto: 1000,
            rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76],
            grosor: 1,
            orden: 0,
            compartido: false, batalla: None, mazmorra: None,
        }
    }

    pub(crate) fn instancia(id: u16, vida: i16) -> Instancia {
        Instancia {
            id_instancia: id,
            id_mapa: None,
            base: Entidad {
                id: 1,
                nombre: "Orco".into(),
                tipo: TipoEntidad::Enemigo,
                parametros: vec![Parametro { id_definicion: ID_VIDA, valor: ValorParametro::Numero(20), publico: true }],
                variables: vec![], pasos_valor: vec![], cuerpo: Cuerpo::Pequenio,
                zona_id: 1,
                foto_url: None,
                miniatura_url: None,
                foto_encuadre: Default::default(),
                archivos_adjuntos: vec![],
                es_unico: false, vision: 0, plantilla_id: None, actuales: vec![], luz: 0,
                propietarios: vec![],
            },
            valores_actuales: vec![ValorActual { id_definicion: ID_VIDA, valor: vida }],
            coordenadas: Coordenada::NoPuesto,
            activo: true,
            rotacion: 0,
            espejo: false,
            orden: id,
            capa: 0,
            oculto: false,
            atenuada: false, luz: 0,
        }
    }

    fn cordura() -> DefinicionParametro {
        DefinicionParametro {
            id: 5,
            clave: "Cordura".into(),
            valor_por_defecto: ValorParametro::Numero(8),
            tiene_maximo: true,
            representar_mapa: None,
            visibilidad: Visibilidad::Variable,
            unidad: None,
            atenuar_si_negativo: false,
            calculo: None,
        }
    }

    fn claves(e: &EstadoPartida) -> Vec<&str> {
        e.definiciones_parametros.iter().map(|d| d.clave.as_str()).collect()
    }

    #[test]
    fn crear_borrar_y_reordenar_parametros_llega_a_fichas_e_instancias() {
        let dir = dir_temporal("parametros_cambios");

        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            // Una partida con los parámetros genéricos ya guardada (sin `partida.json` nacería con D&D)
            compactar(&a, &e).unwrap();
            let mut inst = instancia(1, 10);
            inst.base.parametros = vec![];
            e.registrar(&a, DeltaPartida::EntidadCreada(inst.base.clone())).unwrap();
            e.instancias_activas.push(inst);
            e.ajustar_a_definiciones();

            e.registrar(&a, DeltaPartida::ParametroCreado(cordura())).unwrap();
            assert_eq!(e.banco_entidades[0].parametros.len(), 5);
            assert_eq!(e.banco_entidades[0].parametros[4].valor, ValorParametro::Numero(8));

            e.registrar(&a, DeltaPartida::ParametrosReordenados(vec![5, 1, 2, 3, 4])).unwrap();
            assert_eq!(claves(&e), ["Cordura", "Vida", "Armadura", "Velocidad", "Rango arma"]);
            let ids_fichas: Vec<u16> = e.banco_entidades[0].parametros.iter().map(|p| p.id_definicion).collect();
            assert_eq!(ids_fichas, [5, 1, 2, 3, 4], "la ficha sigue el orden de las definiciones");

            // La instancia tenía vida actual: al borrar la vida desaparece también su valor actual
            e.instancias_activas[0].valores_actuales.push(ValorActual { id_definicion: ID_VIDA, valor: 7 });
            e.registrar(&a, DeltaPartida::ParametroBorrado(ID_VIDA)).unwrap();
            assert_eq!(claves(&e), ["Cordura", "Armadura", "Velocidad", "Rango arma"]);
            assert!(e.banco_entidades[0].parametros.iter().all(|p| p.id_definicion != ID_VIDA));
            assert!(e.instancias_activas[0].base.parametros.iter().all(|p| p.id_definicion != ID_VIDA));
            // Solo queda el de Cordura, que también tiene máximo
            let ids: Vec<u16> = e.instancias_activas[0].valores_actuales.iter().map(|v| v.id_definicion).collect();
            assert_eq!(ids, [5]);
        }

        // Recargar desde el log reproduce lo mismo
        let (e, informe) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!(informe.deltas_aplicados, 4);
        assert_eq!(claves(&e), ["Cordura", "Armadura", "Velocidad", "Rango arma"]);
        assert_eq!(e.banco_entidades[0].parametros.len(), 4);
    }

    #[test]
    fn modificar_un_parametro_conserva_valores_y_ajusta_visibilidad_y_maximo() {
        let a = Almacen::abrir(dir_temporal("parametro_modificado")).unwrap();
        let mut e = EstadoPartida::default();
        let mut inst = instancia(1, 7);
        inst.base.parametros[0].valor = ValorParametro::Numero(20);
        e.registrar(&a, DeltaPartida::EntidadCreada(inst.base.clone())).unwrap();
        e.instancias_activas.push(inst);

        let mut vida = e.definiciones_parametros[0].clone();
        vida.clave = "Puntos de vida".into();
        vida.tiene_maximo = false; // ya no lleva valor actual aparte
        vida.visibilidad = Visibilidad::SiemprePublico;
        e.registrar(&a, DeltaPartida::ParametroModificado(vida)).unwrap();

        assert_eq!(claves(&e)[0], "Puntos de vida");
        let p = &e.banco_entidades[0].parametros[0];
        assert_eq!(p.valor, ValorParametro::Numero(20), "el valor de la ficha no cambia");
        assert!(p.publico, "la visibilidad fija se aplica");
        assert!(e.instancias_activas[0].valores_actuales.is_empty());
    }

    #[test]
    fn una_partida_recien_creada_conviene_compactarla_para_escribir_sus_parametros() {
        let a = Almacen::abrir(dir_temporal("recien_creada")).unwrap();
        let (e, informe) = cargar(&a).unwrap();
        assert!(informe.partida_nueva && informe.conviene_compactar());
        compactar(&a, &e).unwrap();

        let guardado = a.leer_partida().unwrap().expect("ahora existe partida.json");
        for clave in ["Puntos de golpe", "Clase de armadura", "Velocidad", "Rango arma"] {
            assert!(guardado.contains(clave), "falta {clave} en partida.json");
        }
        // La siguiente carga ya no es "nueva"
        assert!(!cargar(&a).unwrap().1.conviene_compactar());
    }

    fn vida(e: &EstadoPartida) -> i16 {
        e.instancias_activas[0].valores_actuales[0].valor
    }

    #[test]
    fn el_valor_actual_no_desborda_y_un_parametro_inexistente_no_hace_nada() {
        let mut e = EstadoPartida::default();
        e.instancias_activas.push(instancia(1, 10));
        e.aplicar_delta(&DeltaPartida::ValorActualModificado { id_instancia: 1, id_definicion: ID_VIDA, delta: i16::MIN });
        e.aplicar_delta(&DeltaPartida::ValorActualModificado { id_instancia: 1, id_definicion: ID_VIDA, delta: i16::MIN });
        assert_eq!(vida(&e), i16::MIN);
        e.aplicar_delta(&DeltaPartida::ValorActualModificado { id_instancia: 1, id_definicion: 99, delta: 5 });
        e.aplicar_delta(&DeltaPartida::ValorActualModificado { id_instancia: 9, id_definicion: ID_VIDA, delta: 5 });
        assert_eq!(vida(&e), i16::MIN);
    }

    #[test]
    fn una_partida_nueva_o_antigua_tiene_los_parametros_de_serie() {
        assert_eq!(EstadoPartida::default().definiciones_parametros.len(), 4);

        let a = Almacen::abrir(dir_temporal("sin_parametros")).unwrap();
        a.escribir_partida(r#"{"ultimo_seq":0,"zonas":[{"id":1,"nombre":"Z","orden":0}]}"#).unwrap();
        let (e, _) = cargar(&a).unwrap();
        let claves: Vec<_> = e.definiciones_parametros.iter().map(|d| d.clave.as_str()).collect();
        assert_eq!(claves, ["Vida", "Armadura", "Velocidad", "Rango arma"]);
    }

    #[test]
    fn una_ficha_antigua_en_el_log_se_carga_con_sus_valores() {
        let a = Almacen::abrir(dir_temporal("ficha_antigua")).unwrap();
        // Una partida antigua: con su `partida.json` de los parámetros genéricos (sin él nacería con D&D)
        compactar(&a, &EstadoPartida::default()).unwrap();
        a.anadir_delta(
            r#"{"seq":1,"delta":{"EntidadCreada":{"id":2,"nombre":"Lobo","tipo":"Enemigo","vida_max":9,
            "vida_es_publica":false,"armadura":1,"armadura_es_publica":true,"velocidad":12,"rango_arma":1,
            "cuerpo":"Pequenio","zona_id":1}}}"#
                .replace('\n', " ")
                .as_str(),
        )
        .unwrap();
        let (e, informe) = cargar(&a).unwrap();
        assert_eq!(informe.lineas_invalidas, 0);
        let lobo = &e.banco_entidades[0];
        assert_eq!(lobo.parametros.len(), 4);
        assert_eq!(lobo.parametros[0].valor, ValorParametro::Numero(9));
        assert!(lobo.parametros[1].publico, "la armadura era pública");
        assert_eq!(lobo.parametros[2].valor, ValorParametro::Numero(12));
        assert!(lobo.parametros[2].publico, "la velocidad es siempre pública");
    }

    #[test]
    fn registrar_y_recargar_reproduce_el_estado() {
        let dir = dir_temporal("recarga");
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            e.registrar(&a, DeltaPartida::ZonaCreada(zona(1))).unwrap();
            e.registrar(&a, DeltaPartida::MapaCreado(zona(1), mapa(1, 1))).unwrap();
            e.registrar(&a, DeltaPartida::MapaModificado(Mapa { rejilla: 70, ..mapa(1, 1) })).unwrap();
        }
        let a = Almacen::abrir(&dir).unwrap();
        let (e, informe) = cargar(&a).unwrap();
        assert_eq!(informe.deltas_aplicados, 3);
        assert_eq!(e.ultimo_seq, 3);
        assert_eq!(e.zonas.len(), 1);
        assert_eq!(e.mapas[0].rejilla, 70);
    }

    #[test]
    fn los_deltas_de_instancia_se_reproducen_desde_el_log() {
        let dir = dir_temporal("instancias_log");
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            e.registrar(&a, DeltaPartida::MapaCreado(zona(1), mapa(1, 1))).unwrap();
            let mut i = instancia(1, 20);
            e.registrar(&a, DeltaPartida::InstanciaCreada(i.clone())).unwrap();
            e.registrar(&a, DeltaPartida::InstanciaCreada(instancia(2, 20))).unwrap();
            i.id_mapa = Some(1);
            i.coordenadas = Coordenada::Casilla(Casilla { x: 3, y: 4 });
            e.registrar(&a, DeltaPartida::InstanciaModificada(i)).unwrap();
            e.registrar(&a, DeltaPartida::InstanciaBorrada(2)).unwrap();
        }
        let (e, informe) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!(informe.deltas_aplicados, 5);
        assert_eq!(e.instancias_activas.len(), 1);
        assert_eq!(e.instancias_activas[0].coordenadas, Coordenada::Casilla(Casilla { x: 3, y: 4 }));

        // Modificar una que no existe no la crea
        let mut e = e;
        e.aplicar_delta(&DeltaPartida::InstanciaModificada(instancia(9, 1)));
        assert_eq!(e.instancias_activas.len(), 1);
    }

    #[test]
    fn la_miniatura_propia_llega_al_banco_y_a_las_instancias_y_se_reproduce_desde_el_log() {
        let dir = dir_temporal("miniatura_ficha_log");
        let ruta = "miniaturas/ficha/entidad_1_5.webp".to_string();
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            let inst = instancia(1, 20);
            e.registrar(&a, DeltaPartida::EntidadCreada(inst.base.clone())).unwrap();
            e.registrar(&a, DeltaPartida::InstanciaCreada(inst)).unwrap();
            e.registrar(&a, DeltaPartida::MiniaturaFichaCambiada { id: 1, ruta: Some(ruta.clone()) }).unwrap();
            // De otra ficha: no le afecta
            e.registrar(&a, DeltaPartida::MiniaturaFichaCambiada { id: 2, ruta: Some("miniaturas/ficha/otra.webp".into()) }).unwrap();
            assert_eq!(e.banco_entidades[0].miniatura_url.as_deref(), Some(ruta.as_str()));
            assert_eq!(e.instancias_activas[0].base.miniatura_url.as_deref(), Some(ruta.as_str()));
        }
        let (e, _) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!(e.banco_entidades[0].miniatura_url.as_deref(), Some(ruta.as_str()));
        assert_eq!(e.instancias_activas[0].base.miniatura_url.as_deref(), Some(ruta.as_str()));

        // Quitarla: vuelve a la automática
        let mut e = e;
        e.aplicar_delta(&DeltaPartida::MiniaturaFichaCambiada { id: 1, ruta: None });
        assert_eq!(e.banco_entidades[0].miniatura_url, None);
    }

    #[test]
    fn si_crece_el_cuerpo_de_la_ficha_sus_instancias_se_reencajan() {
        let mut e = EstadoPartida::default();
        e.aplicar_delta(&DeltaPartida::MapaCreado(zona(1), mapa(1, 1))); // 20×20
        let mut i = instancia(1, 5);
        i.id_mapa = Some(1);
        i.coordenadas = Coordenada::Casilla(Casilla { x: 19, y: 0 });
        e.instancias_activas.push(i.clone());

        let mut grande = i.base.clone();
        grande.cuerpo = Cuerpo::Grande(vec![3, 3]);
        e.aplicar_delta(&DeltaPartida::EntidadModificada(grande));
        assert_eq!(e.instancias_activas[0].coordenadas, Coordenada::Casilla(Casilla { x: 18, y: 1 }));

        // Igual con el delta parcial
        e.instancias_activas[0].coordenadas = Coordenada::Casilla(Casilla { x: 19, y: 0 });
        e.instancias_activas[0].base.cuerpo = Cuerpo::Pequenio;
        e.aplicar_delta(&DeltaPartida::EntidadCambiada { id: 1, cambios: vec![CambioEntidad::Cuerpo(Cuerpo::Grande(vec![3, 3]))] });
        assert_eq!(e.instancias_activas[0].coordenadas, Coordenada::Casilla(Casilla { x: 18, y: 1 }));
    }

    #[test]
    fn un_cambio_parcial_llega_al_banco_y_a_las_instancias_y_se_reproduce_desde_el_log() {
        let dir = dir_temporal("entidad_cambiada");
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            let inst = instancia(1, 20);
            e.registrar(&a, DeltaPartida::EntidadCreada(inst.base.clone())).unwrap();
            e.registrar(&a, DeltaPartida::InstanciaCreada(inst)).unwrap();
            let cambios = vec![
                CambioEntidad::Nombre("Orco jefe".into()),
                CambioEntidad::Parametro(Parametro { id_definicion: ID_VIDA, valor: ValorParametro::Numero(30), publico: false }),
            ];
            e.registrar(&a, DeltaPartida::EntidadCambiada { id: 1, cambios }).unwrap();
            // De otra ficha: no le afecta
            e.registrar(&a, DeltaPartida::EntidadCambiada { id: 2, cambios: vec![CambioEntidad::Nombre("Otra".into())] }).unwrap();

            // En el log solo va lo cambiado, no la ficha entera
            let linea = a.leer_deltas().unwrap()[2].clone();
            assert!(linea.contains("EntidadCambiada") && !linea.contains("archivos_adjuntos"), "{linea}");
        }
        let (e, _) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        for base in [&e.banco_entidades[0], &e.instancias_activas[0].base] {
            assert_eq!(base.nombre, "Orco jefe");
            assert_eq!(base.parametros[0], Parametro { id_definicion: ID_VIDA, valor: ValorParametro::Numero(30), publico: false });
            assert_eq!(base.tipo, TipoEntidad::Enemigo, "lo que no cambia se conserva");
        }
        assert_eq!(e.instancias_activas[0].valores_actuales[0].valor, 20, "la vida actual no se toca");
    }

    #[test]
    fn un_log_antiguo_con_la_ficha_entera_sigue_cargando() {
        let dir = dir_temporal("entidad_modificada_antigua");
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            let base = instancia(1, 20).base;
            e.registrar(&a, DeltaPartida::EntidadCreada(base.clone())).unwrap();
            e.registrar(&a, DeltaPartida::EntidadModificada(Entidad { nombre: "Renombrado".into(), ..base })).unwrap();
        }
        let (e, informe) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!(informe.deltas_aplicados, 2);
        assert_eq!(e.banco_entidades[0].nombre, "Renombrado");
    }

    fn compartidos(e: &EstadoPartida) -> Vec<u16> {
        e.mapas.iter().filter(|m| m.compartido).map(|m| m.id).collect()
    }

    #[test]
    fn cada_mapa_se_comparte_por_su_cuenta_y_se_reproduce_desde_el_log() {
        let dir = dir_temporal("mapas_compartidos");
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            e.registrar(&a, DeltaPartida::ZonaCreada(zona(1))).unwrap();
            for id in 1..=3 {
                e.registrar(&a, DeltaPartida::MapaCreado(zona(1), mapa(id, 1))).unwrap();
            }
            e.registrar(&a, DeltaPartida::MapaCompartido { id: 1, compartido: true }).unwrap();
            e.registrar(&a, DeltaPartida::MapaCompartido { id: 3, compartido: true }).unwrap();
            e.registrar(&a, DeltaPartida::MapaCompartido { id: 1, compartido: false }).unwrap();
            assert_eq!(compartidos(&e), [3]);
        }
        let (mut e, _) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!(compartidos(&e), [3]);

        // Un MapaModificado (renombrar, rejilla...) no lo cambia: lleva lo que tenía el mapa
        let mut renombrado = e.mapas[2].clone();
        renombrado.nombre = "Otro".into();
        e.aplicar_delta(&DeltaPartida::MapaModificado(renombrado));
        assert_eq!(compartidos(&e), [3]);

        // Un mapa de un partida.json antiguo no está compartido
        let viejo: Mapa = serde_json::from_str(
            r#"{"id":1,"id_zona":1,"ancho":10,"alto":10,"rejilla":5,"color_opacidad":[0,0,0,0],"grosor":1}"#,
        )
        .unwrap();
        assert!(!viejo.compartido);
    }

    #[test]
    fn el_delta_antiguo_de_mapa_publico_deja_compartido_solo_ese() {
        let mut e = EstadoPartida::default();
        for id in 1..=3 {
            e.aplicar_delta(&DeltaPartida::MapaCreado(zona(1), mapa(id, 1)));
        }
        e.aplicar_delta(&DeltaPartida::MapaCompartido { id: 1, compartido: true });
        e.aplicar_delta(&DeltaPartida::MapaPublicoCambiado(Some(2)));
        assert_eq!(compartidos(&e), [2]);
        e.aplicar_delta(&DeltaPartida::MapaPublicoCambiado(None));
        assert!(compartidos(&e).is_empty());

        // Un partida.json guardado con el campo viejo sigue cargando
        let antigua: EstadoPartida = serde_json::from_str(r#"{"ultimo_seq":3,"mapa_publico":2}"#).unwrap();
        assert_eq!(antigua.ultimo_seq, 3);
    }

    #[test]
    fn los_jugadores_registrados_se_guardan_y_las_partidas_antiguas_no_tienen() {
        let dir = dir_temporal("jugadores");
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            e.registrar(&a, DeltaPartida::JugadorRegistrado(Jugador { id: 1, nombre: "Ana".into() })).unwrap();
            e.registrar(&a, DeltaPartida::JugadorRegistrado(Jugador { id: 2, nombre: "Luis".into() })).unwrap();
            // El mismo id lo reemplaza
            e.registrar(&a, DeltaPartida::JugadorRegistrado(Jugador { id: 1, nombre: "Ana María".into() })).unwrap();
        }
        let (e, _) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!(
            e.jugadores,
            vec![Jugador { id: 1, nombre: "Ana María".into() }, Jugador { id: 2, nombre: "Luis".into() }]
        );

        let antigua: EstadoPartida = serde_json::from_str(r#"{"ultimo_seq":3}"#).unwrap();
        assert!(antigua.jugadores.is_empty());
    }

    #[test]
    fn eliminar_un_jugador_lo_quita_del_registro_y_de_los_propietarios_hasta_en_la_papelera() {
        let dir = dir_temporal("jugador_eliminado");
        let con_dueno = |id: u16, duenos: &[IdJugador]| Entidad { propietarios: duenos.to_vec(), ..instancia(id, 5).base };
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            for (id, n) in [(1, "Ana"), (2, "Luis")] {
                e.registrar(&a, DeltaPartida::JugadorRegistrado(Jugador { id, nombre: n.into() })).unwrap();
            }
            e.banco_entidades = vec![con_dueno(1, &[1, 2]), con_dueno(2, &[1]), con_dueno(3, &[])];
            e.instancias_activas = vec![Instancia { base: con_dueno(1, &[1, 2]), ..instancia(1, 5) }];
            e.papelera = vec![GrupoPapelera {
                id: 1,
                borrados: vec![
                    Borrado::Entidad { entidad: con_dueno(9, &[1, 2]), instancias: vec![Instancia { base: con_dueno(9, &[1]), ..instancia(9, 5) }] },
                    Borrado::Zona { zona: Zona { id: 1, nombre: "Z".into(), orden: 0 }, mapas: vec![], entidades: vec![con_dueno(8, &[1])], instancias: vec![], retiradas: vec![] },
                ],
            }];
            e.registrar(&a, DeltaPartida::JugadorEliminado(1)).unwrap();
            assert_eq!(e.jugadores, vec![Jugador { id: 2, nombre: "Luis".into() }]);
            let duenos = |e: &Entidad| e.propietarios.clone();
            assert_eq!(e.banco_entidades.iter().map(duenos).collect::<Vec<_>>(), vec![vec![2], vec![], vec![]]);
            assert_eq!(e.instancias_activas[0].base.propietarios, vec![2]);
            let Borrado::Entidad { entidad, instancias } = &e.papelera[0].borrados[0] else { panic!() };
            assert_eq!((duenos(entidad), duenos(&instancias[0].base)), (vec![2], vec![]));
            let Borrado::Zona { entidades, .. } = &e.papelera[0].borrados[1] else { panic!() };
            assert!(entidades[0].propietarios.is_empty());
            // Eliminar a uno que no existe no rompe nada
            e.registrar(&a, DeltaPartida::JugadorEliminado(77)).unwrap();
        }
        // Y al reproducir el log queda igual
        let (e, _) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!(e.jugadores.len(), 1);
        assert!(e.banco_entidades.iter().all(|f| !f.propietarios.contains(&1)));
    }

    #[test]
    fn cada_instancia_tiene_un_valor_actual_por_parametro_con_maximo() {
        let mut e = EstadoPartida::default();
        let mut i = instancia(1, 4); // vida 4 de 20
        i.base.parametros.push(Parametro { id_definicion: 5, valor: ValorParametro::Numero(8), publico: false });
        e.instancias_activas.push(i);

        // Un parámetro con máximo creado después: la instancia lo recibe lleno; la vida no se toca
        e.aplicar_delta(&DeltaPartida::ParametroCreado(cordura()));
        let valores = &e.instancias_activas[0].valores_actuales;
        assert_eq!(valores.iter().map(|v| (v.id_definicion, v.valor)).collect::<Vec<_>>(), vec![(ID_VIDA, 4), (5, 8)]);

        // Y al borrarlo, desaparece
        e.aplicar_delta(&DeltaPartida::ParametroBorrado(5));
        assert_eq!(e.instancias_activas[0].valores_actuales.len(), 1);
    }

    #[test]
    fn las_fichas_siguen_a_las_variables_definidas() {
        use crate::tablero_general::variables::pruebas::var;
        let mut e = EstadoPartida::default();
        e.instancias_activas.push(instancia(1, 4));
        e.banco_entidades.push(instancia(1, 4).base);

        // Una variable nueva: todas la reciben con su valor neutro
        e.aplicar_delta(&DeltaPartida::VariableCreada(var(1, "Fuerza", "f", 10, 2)));
        e.aplicar_delta(&DeltaPartida::VariableCreada(var(2, "Cordura", "cor", 7, 3)));
        let valores = |e: &EstadoPartida| e.instancias_activas[0].base.variables.iter().map(|v| (v.id_definicion, v.valor)).collect::<Vec<_>>();
        assert_eq!(valores(&e), vec![(1, 10), (2, 7)]);
        assert_eq!(e.banco_entidades[0].variables.len(), 2);

        // Modificarla no toca los valores; reordenar los reordena; borrarla la quita de todas
        e.instancias_activas[0].base.variables[0].valor = 14;
        e.aplicar_delta(&DeltaPartida::VariableModificada(var(1, "Fuerza", "fu", 10, 3)));
        assert_eq!(e.definiciones_variables[0].abreviatura, "fu");
        assert_eq!(valores(&e), vec![(1, 14), (2, 7)]);
        e.aplicar_delta(&DeltaPartida::VariablesReordenadas(vec![2, 1]));
        assert_eq!(valores(&e), vec![(2, 7), (1, 14)]);
        e.aplicar_delta(&DeltaPartida::VariableBorrada(2));
        assert_eq!(valores(&e), vec![(1, 14)]);
        assert_eq!(e.banco_entidades[0].variables.len(), 1);

        // Una partida guardada antes de las variables carga sin ninguna, con el grupo de serie
        let vieja: EstadoPartida = serde_json::from_str("{}").unwrap();
        assert!(vieja.definiciones_variables.is_empty());
        assert_eq!(vieja.grupos_variables, grupos_por_defecto());
    }

    #[test]
    fn grupos_de_variables_y_borrado_en_cascada() {
        use crate::tablero_general::variables::pruebas::{derivada, grupos, var};
        let mut e = EstadoPartida::default();
        e.banco_entidades.push(instancia(1, 4).base);
        e.aplicar_delta(&DeltaPartida::GrupoVariablesCreado(grupos()[1].clone())); // «Habilidades», derivadas
        e.aplicar_delta(&DeltaPartida::VariableCreada(var(1, "Destreza", "des", 10, 2)));
        e.aplicar_delta(&DeltaPartida::VariableCreada(var(2, "Fuerza", "fue", 10, 2)));
        e.aplicar_delta(&DeltaPartida::VariableCreada(var(3, "Competencia", "com", 0, 1)));
        e.aplicar_delta(&DeltaPartida::VariableCreada(derivada(4, "Acrobacias", "acro", &[1], &[3])));
        e.aplicar_delta(&DeltaPartida::VariableCreada(derivada(5, "Atletismo", "atl", &[2, 1], &[3])));
        e.aplicar_delta(&DeltaPartida::GrupoVariablesRenombrado { id: 2, nombre: "Pericias".into() });
        assert_eq!(e.grupos_variables[1].nombre, "Pericias");

        // La ficha marca la competencia en Acrobacias; normalizar la conserva
        e.banco_entidades[0].variables[3].opcionales = vec![3];
        e.ajustar_a_definiciones();
        assert_eq!(e.banco_entidades[0].variables[3].opcionales, vec![3]);

        // Borrar Destreza: Acrobacias se queda sin bases y se va; Atletismo solo la pierde
        e.aplicar_delta(&DeltaPartida::VariableBorrada(1));
        let ids = |e: &EstadoPartida| e.definiciones_variables.iter().map(|d| d.id).collect::<Vec<_>>();
        assert_eq!(ids(&e), vec![2, 3, 5]);
        assert_eq!(e.definiciones_variables[2].bases, vec![2]);
        assert_eq!(e.banco_entidades[0].variables.len(), 3, "la ficha sigue a las definiciones");

        // Borrar el grupo de bases borra sus variables y, en cascada, la derivada que dependía de ellas
        e.aplicar_delta(&DeltaPartida::GrupoVariablesBorrado(1));
        assert!(e.definiciones_variables.is_empty());
        assert_eq!(e.grupos_variables.iter().map(|g| g.id).collect::<Vec<_>>(), vec![2]);
        assert!(e.banco_entidades[0].variables.is_empty());
    }

    #[test]
    fn al_agrandar_la_rejilla_una_ficha_que_queda_fuera_vuelve_al_borde() {
        let mut e = EstadoPartida::default();
        e.aplicar_delta(&DeltaPartida::MapaCreado(zona(1), mapa(1, 1))); // 1000 px / 50 = 20×20
        let mut grande = instancia(1, 5);
        grande.id_mapa = Some(1);
        grande.base.cuerpo = Cuerpo::Grande(vec![3, 3]);
        grande.coordenadas = Coordenada::Casilla(Casilla { x: 18, y: 10 });
        let mut otra = instancia(2, 5); // en otro mapa: no se toca
        otra.id_mapa = Some(2);
        otra.coordenadas = Coordenada::Casilla(Casilla { x: 18, y: 18 });
        e.instancias_activas = vec![grande, otra];

        // 1000 / 100 = 10×10: el 3×3 en x=18 se sale y pasa a x=8 (ocupa 7..9)
        e.aplicar_delta(&DeltaPartida::MapaModificado(Mapa { rejilla: 100, ..mapa(1, 1) }));
        assert_eq!(e.instancias_activas[0].coordenadas, Coordenada::Casilla(Casilla { x: 8, y: 8 }));
        assert_eq!(e.instancias_activas[1].coordenadas, Coordenada::Casilla(Casilla { x: 18, y: 18 }));
    }

    #[test]
    fn un_corte_entre_snapshot_y_vaciado_no_duplica_deltas() {
        let a = Almacen::abrir(dir_temporal("corte")).unwrap();
        let mut e = EstadoPartida::default();
        e.instancias_activas.push(instancia(1, 10));
        e.registrar(&a, DeltaPartida::ValorActualModificado { id_instancia: 1, id_definicion: ID_VIDA, delta: -3 })
            .unwrap();
        assert_eq!(vida(&e), 7);

        // Simula el corte: el snapshot se escribe, pero deltas.jsonl NO llega a vaciarse.
        a.escribir_partida(&serde_json::to_string(&e).unwrap()).unwrap();

        let (e2, informe) = cargar(&a).unwrap();
        assert_eq!(vida(&e2), 7, "la vida no debe bajar dos veces");
        assert_eq!(informe.deltas_ya_incluidos, 1);
        assert_eq!(informe.deltas_aplicados, 0);
    }

    #[test]
    fn un_snapshot_ilegible_se_aparta_y_no_se_pierde() {
        let a = Almacen::abrir(dir_temporal("corrupto")).unwrap();
        a.escribir_partida("{ esto no es json").unwrap();

        let (e, informe) = cargar(&a).unwrap();
        assert_eq!(e.zonas.len(), 1, "una partida nueva nace con su zona");
        let respaldo = informe.partida_corrupta_respaldada_en.expect("debe haberse respaldado");
        assert_eq!(fs::read_to_string(respaldo).unwrap(), "{ esto no es json");
        assert!(a.leer_partida().unwrap().is_none(), "partida.json ya no debe estar en medio");
    }

    #[test]
    fn una_linea_cortada_se_ignora_y_la_siguiente_no_se_pega_a_ella() {
        let dir = dir_temporal("cortada");
        {
            let a = Almacen::abrir(&dir).unwrap();
            let mut e = EstadoPartida::default();
            e.registrar(&a, DeltaPartida::ZonaCreada(zona(1))).unwrap();
            e.registrar(&a, DeltaPartida::ZonaCreada(zona(2))).unwrap();
        }
        // Cierre brusco: media línea sin salto de línea final.
        let mut f = OpenOptions::new().append(true).open(dir.join("deltas.jsonl")).unwrap();
        f.write_all(br#"{"seq":3,"delta":{"ZonaCre"#).unwrap();
        drop(f);

        // Arranque siguiente: se ignora la línea rota y se sigue escribiendo bien.
        let a = Almacen::abrir(&dir).unwrap();
        let (mut e, informe) = cargar(&a).unwrap();
        assert_eq!((informe.deltas_aplicados, informe.lineas_invalidas), (2, 1));
        e.registrar(&a, DeltaPartida::ZonaCreada(zona(3))).unwrap();

        let a = Almacen::abrir(&dir).unwrap();
        let (e, informe) = cargar(&a).unwrap();
        assert_eq!(e.zonas.len(), 3, "el delta nuevo no debe haberse pegado a la línea rota");
        assert_eq!(informe.lineas_invalidas, 1);
    }

    #[test]
    fn acepta_el_formato_antiguo_sin_seq() {
        let a = Almacen::abrir(dir_temporal("antiguo")).unwrap();
        a.anadir_delta(r#"{"ZonaCreada":{"id":1,"nombre":"Vieja","orden":0}}"#).unwrap();
        let (e, informe) = cargar(&a).unwrap();
        assert_eq!(e.zonas[0].nombre, "Vieja");
        assert_eq!(e.ultimo_seq, 1);
        assert!(informe.conviene_compactar());
    }

    #[test]
    fn compactar_vacia_el_log_y_la_secuencia_continua() {
        let dir = dir_temporal("compactar");
        let a = Almacen::abrir(&dir).unwrap();
        let mut e = EstadoPartida::default();
        e.registrar(&a, DeltaPartida::ZonaCreada(zona(1))).unwrap();
        e.registrar(&a, DeltaPartida::ZonaCreada(zona(2))).unwrap();
        compactar(&a, &e).unwrap();
        assert!(a.leer_deltas().unwrap().is_empty());

        // Se puede seguir escribiendo en el mismo Almacen tras vaciar (el handle se reabre).
        e.registrar(&a, DeltaPartida::ZonaCreada(zona(3))).unwrap();
        let lineas = a.leer_deltas().unwrap();
        assert_eq!(lineas.len(), 1);
        assert!(lineas[0].starts_with(r#"{"seq":3,"#), "la secuencia no se reinicia: {}", lineas[0]);

        let (e2, informe) = cargar(&Almacen::abrir(&dir).unwrap()).unwrap();
        assert_eq!((e2.zonas.len(), e2.ultimo_seq, informe.deltas_aplicados), (3, 3, 1));
    }

    #[test]
    fn una_partida_de_formato_mas_nuevo_no_se_abre_ni_se_toca() {
        let dir = dir_temporal("formato_nuevo");
        let a = Almacen::abrir(&dir).unwrap();
        // Con una variante que esta versión no conoce: sin la guarda se apartaría como corrupta y se empezaría vacío
        let snapshot = format!(r#"{{"version_formato":{},"ultimo_seq":4,"cosa_nueva":{{"Variante":1}}}}"#, VERSION_FORMATO + 1);
        a.escribir_partida(&snapshot).unwrap();
        let log = r#"{"seq":5,"delta":{"DeltaDeTheFuture":1}}"#;
        a.anadir_delta(log).unwrap();

        let err = cargar(&a).unwrap_err();
        assert!(err.contains("más nueva"), "{err}");
        assert_eq!(a.leer_partida().unwrap().unwrap(), snapshot, "el snapshot no se toca");
        assert_eq!(a.leer_deltas().unwrap(), vec![log.to_string()], "el log no se toca");
        let hay_corrupta = fs::read_dir(&dir).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().starts_with("partida.corrupta"));
        assert!(!hay_corrupta);
    }

    #[test]
    fn las_lineas_ilegibles_se_apartan_y_no_se_pierden_al_compactar() {
        let dir = dir_temporal("lineas_apartadas");
        let a = Almacen::abrir(&dir).unwrap();
        let mut e = EstadoPartida::default();
        e.registrar(&a, DeltaPartida::ZonaCreada(zona(1))).unwrap();
        let rara = r#"{"seq":2,"delta":{"VarianteQueNoExiste":{"x":1}}}"#;
        a.anadir_delta(rara).unwrap();

        let (cargado, informe) = cargar(&a).unwrap();
        assert_eq!((cargado.zonas.len(), informe.lineas_invalidas), (1, 1));
        assert!(informe.conviene_compactar());
        compactar(&a, &cargado).unwrap();
        assert!(a.leer_deltas().unwrap().is_empty());
        let apartadas = fs::read_to_string(dir.join("deltas.descartados.jsonl")).unwrap();
        assert_eq!(apartadas.trim(), rara);
        // La partida compactada lleva la versión de formato del programa
        assert_eq!(cargar(&a).unwrap().0.version_formato, VERSION_FORMATO);
    }
}
