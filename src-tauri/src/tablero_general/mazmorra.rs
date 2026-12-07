// src-tauri/src/tablero_general/mazmorra.rs
//
// La MAZMORRA de un mapa: lo que el host dibuja sobre la rejilla en el modo creador (el lápiz de la barra de la rejilla).
// Son CAPAS por casilla (suelo de la mazmorra con su color, oscuridad, zona visible al inicio, explorado) más MUROS y
// PUERTAS en los bordes de las casillas y FUENTES DE LUZ. Todo en coordenadas de casilla, como el resto del tablero.
//
// Las capas se guardan en TRAMOS por fila (`[y, x0, x1, valor]`): pintar habitaciones da tramos largos y la mazmorra
// ocupa poco en el log y en la red.
//
// Los muros que rodean el suelo se ponen SOLOS al pintarlo (`automatico`), pero son datos normales: se pueden quitar,
// cambiar de estilo o añadir otros a mano. Al pintar o borrar suelo, solo se tocan los muros automáticos.
//
// La edición que pide el front (`EdicionMazmorra`) se RESUELVE aquí en una lista explícita de cambios
// (`CambiosMazmorra`), que es lo que va en el delta: aplicarla no depende de cómo se calculen los muros automáticos.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::tablero_general::modelos::{Casilla, Mapa};
use crate::tablero_general::tablero::Rejilla;

/// Casillas como mucho que puede tener un mapa con mazmorra (columnas × filas).
pub const MAX_CASILLAS_MAPA: u32 = 250_000;
/// Muros (y puertas) como mucho en una mazmorra.
pub const MAX_MUROS: usize = 20_000;
/// Fuentes de luz como mucho en una mazmorra.
pub const MAX_LUCES: usize = 200;
/// Casillas como mucho en una edición.
pub const MAX_CASILLAS_EDICION: usize = 250_000;
/// Bordes como mucho en una edición.
pub const MAX_BORDES_EDICION: usize = 20_000;
/// Radio máximo de una luz, en metros (una casilla = un metro).
pub const MAX_RADIO_LUZ: u16 = 1000;
/// Grosor máximo de un muro (px de la imagen del mapa).
pub const MAX_GROSOR_MURO: u8 = 20;

// ========================================================
// CAPAS EN TRAMOS
// ========================================================

/// Las casillas `x0..=x1` de la fila `y`, todas con el valor `v`. En JSON: `[y, x0, x1, v]`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(from = "(u16, u16, u16, u32)", into = "(u16, u16, u16, u32)")]
pub struct Tramo {
    pub y: u16,
    pub x0: u16,
    pub x1: u16,
    pub v: u32,
}

impl From<(u16, u16, u16, u32)> for Tramo {
    fn from((y, x0, x1, v): (u16, u16, u16, u32)) -> Self {
        Tramo { y, x0, x1, v }
    }
}

impl From<Tramo> for (u16, u16, u16, u32) {
    fn from(t: Tramo) -> Self {
        (t.y, t.x0, t.x1, t.v)
    }
}

/// Una capa de casillas en tramos por fila.
pub type Capa = Vec<Tramo>;

/// Una capa como mapa `(y, x) → valor` (ordenado por fila y columna, así vuelve a tramos sin ordenar).
pub type CapaDensa = BTreeMap<(u16, u16), u32>;

/// Cuántas casillas tiene una capa (sin expandirla).
pub fn contar(capa: &[Tramo]) -> usize {
    capa.iter().filter(|t| t.x1 >= t.x0).map(|t| usize::from(t.x1 - t.x0) + 1).fold(0, usize::saturating_add)
}

pub fn densa(capa: &[Tramo]) -> CapaDensa {
    let mut d = CapaDensa::new();
    for t in capa.iter().filter(|t| t.x1 >= t.x0) {
        for x in t.x0..=t.x1 {
            d.insert((t.y, x), t.v);
        }
    }
    d
}

/// Vuelve a tramos: casillas seguidas de la misma fila con el mismo valor van en un tramo.
pub fn de_densa(d: &CapaDensa) -> Capa {
    let mut capa: Capa = Vec::new();
    for (&(y, x), &v) in d {
        match capa.last_mut() {
            Some(t) if t.y == y && t.v == v && u32::from(t.x1) + 1 == u32::from(x) => t.x1 = x,
            _ => capa.push(Tramo { y, x0: x, x1: x, v }),
        }
    }
    capa
}

/// Las casillas `(x, y)` de una capa.
pub fn casillas_de(capa: &[Tramo]) -> impl Iterator<Item = (u16, u16)> + '_ {
    capa.iter().filter(|t| t.x1 >= t.x0).flat_map(|t| (t.x0..=t.x1).map(move |x| (x, t.y)))
}

fn aplicar_capa(capa: &mut Capa, poner: &[Tramo], quitar: &[Tramo]) {
    if poner.is_empty() && quitar.is_empty() {
        return;
    }
    let mut d = densa(capa);
    for (x, y) in casillas_de(quitar) {
        d.remove(&(y, x));
    }
    for t in poner.iter().filter(|t| t.x1 >= t.x0) {
        for x in t.x0..=t.x1 {
            d.insert((t.y, x), t.v);
        }
    }
    *capa = de_densa(&d);
}

/// Color RGBA en un `u32` (el valor de un tramo del suelo).
pub fn empaquetar(c: [u8; 4]) -> u32 {
    u32::from_be_bytes(c)
}

pub fn desempaquetar(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

// ========================================================
// MODELO
// ========================================================

/// Un borde de casilla: el de ARRIBA de `(x, y)` (horizontal) o el de su IZQUIERDA (`vertical`). El borde de abajo de la
/// última fila es `y = filas`; el de la derecha de la última columna, `x = columnas`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Borde {
    pub x: u16,
    pub y: u16,
    #[serde(default)]
    pub vertical: bool,
}

/// Un muro en un borde. Una puerta es un muro con `puerta: Some(abierta)`; varias puertas seguidas y en línea son UNA
/// puerta (`grupo_puerta`): se abren y se cierran juntas.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Muro {
    pub borde: Borde,
    /// RGBA. Los muros son siempre opacos: la A es 255 (la transparencia es solo del suelo).
    pub color: [u8; 4],
    pub grosor: u8,
    /// Lo puso el suelo al pintarse (está en su contorno): pintar o borrar suelo puede quitarlo. Uno puesto a mano no.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatico: bool,
    /// `Some(abierta)` si es una puerta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub puerta: Option<bool>,
    /// La puerta se puso sobre un muro que ya había: al quitarla (clic derecho con Puertas) vuelve a ser ese muro; si no, desaparece.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sobre_muro: bool,
    /// Solo de una puerta cerrada: su hoja se dibuja en el lado de arriba / izquierda de la línea (si no, abajo / derecha). Es el lado
    /// donde estaba el ratón al ponerla.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub atras: bool,
    /// Solo de una puerta: tiene candado. Con candado está CERRADA y ningún jugador la abre; el host la desbloquea pulsándola (y entonces es una
    /// puerta normal). Todos los bordes de una puerta (`grupo_puerta`) lo comparten.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub candado: bool,
}

/// Una fuente de luz en una casilla: ilumina las casillas oscuras a `radio` metros = casillas (si las ve).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Luz {
    pub x: u16,
    pub y: u16,
    pub radio: u16,
}

/// La mazmorra (y la luz) de un mapa. `Mapa.mazmorra` es `None` mientras no tenga nada. Una casilla mide un metro: la visión
/// nocturna de las fichas y el radio de las luces (en metros) son casillas. (Las partidas de antes guardaban `metros_casilla`;
/// serde lo ignora al leerlas.)
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Mazmorra {
    /// Casillas que son mazmorra; el valor es su color RGBA (`empaquetar`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suelo: Capa,
    /// Casillas oscuras (valor 1). Lo demás es claro.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub oscuro: Capa,
    /// Casillas que los jugadores ven desde el principio (valor 1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inicial: Capa,
    /// Casillas de la mazmorra que ya vio alguna ficha de un jugador (valor 1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub explorado: Capa,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub muros: Vec<Muro>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub luces: Vec<Luz>,
    /// Lo que no es mazmorra se ve negro, como si no existiera (dentro, el suelo con transparencia deja ver el fondo).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ocultar_fuera: bool,
    /// SOLO en lo que recibe un jugador (derivado, nunca se guarda; ver `vision::vista_mazmorra`): las casillas que ven ahora
    /// las fichas de los jugadores.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visible: Capa,
    /// SOLO en lo que recibe un jugador (derivado): el suelo aún sin descubrir, que se pinta negro. Vacío con `ocultar_fuera`
    /// (ahí todo lo no recibido ya es negro, y así no se revela la silueta).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub niebla: Capa,
    /// SOLO en lo que recibe un jugador (derivado): lo visible que toca algo que no se ve por estar A OSCURAS (no por un muro),
    /// que se pinta a media luz para que el borde de la oscuridad no sea un corte seco.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub penumbra: Capa,
    /// SOLO en lo que recibe un jugador (derivado): las casillas que se ven EN PARTE (el borde del cono que dejan las esquinas),
    /// con `v` = el porcentaje visto (1..=99), para pintarlas con una claridad proporcional.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parcial: Capa,
}

impl Mazmorra {
    /// No tiene nada que guardar: el mapa vuelve a `mazmorra: None`.
    pub fn vacia(&self) -> bool {
        *self == Mazmorra::default()
    }
}

/// Color y grosor de un muro.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct EstiloMuro {
    pub color: [u8; 4],
    pub grosor: u8,
}

/// Lo que cambia de estilo en lo seleccionado (`None` = se deja como está).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct CambioEstilo {
    #[serde(default)]
    pub color: Option<[u8; 3]>,
    #[serde(default)]
    pub opacidad: Option<u8>,
    #[serde(default)]
    pub grosor: Option<u8>,
    #[serde(default)]
    pub radio: Option<u16>,
}

/// Lo que pide el front desde el modo creador. Rust la valida y la resuelve (`resolver`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum EdicionMazmorra {
    /// Pinta suelo de ese color (`None`: lo quita). `muro` es el estilo de los muros automáticos que salgan.
    Suelo { casillas: Capa, color: Option<[u8; 4]>, muro: EstiloMuro },
    /// Pone muros con ese estilo (`None`: los quita).
    Muros { bordes: Vec<Borde>, estilo: Option<EstiloMuro> },
    /// Hace puertas de esos bordes (crea el muro si no lo hay) o, con `puerta: false`, las deja como muros.
    /// `atras`: los bordes cuya hoja va en el lado de arriba / izquierda (el del ratón al ponerla).
    Puertas { bordes: Vec<Borde>, estilo: EstiloMuro, puerta: bool, #[serde(default)] atras: Vec<Borde> },
    /// Pone o quita el candado de las puertas de esos bordes (de la puerta entera: los bordes seguidos y en línea). Al ponerlo la puerta se
    /// cierra. Los bordes que no son puerta se ignoran.
    Candado { bordes: Vec<Borde>, candado: bool },
    Oscuridad { casillas: Capa, oscuro: bool },
    Inicial { casillas: Capa, visible: bool },
    /// Pone una luz con ese radio en cada casilla (`None`: quita las luces de esas casillas).
    Luces { casillas: Vec<Casilla>, radio: Option<u16> },
    /// Cambia el estilo de lo seleccionado: el suelo de esas casillas, los muros de esos bordes y las luces de esas casillas.
    Estilo { casillas: Capa, bordes: Vec<Borde>, luces: Vec<Casilla>, cambio: CambioEstilo },
    /// Borra lo seleccionado: el suelo (con sus muros automáticos, que salen con `muro`), las casillas oscuras, los muros y las luces.
    Borrar { casillas: Capa, #[serde(default)] oscuras: Capa, bordes: Vec<Borde>, luces: Vec<Casilla>, muro: EstiloMuro },
    /// Mueve lo seleccionado `dx`, `dy` casillas (con su color, grosor, radio…). Los muros automáticos del suelo se recalculan
    /// (con `muro`); si algo cayera fuera del mapa es un error.
    Mover { casillas: Capa, oscuras: Capa, bordes: Vec<Borde>, luces: Vec<Casilla>, dx: i32, dy: i32, muro: EstiloMuro },
    /// Lo que no es mazmorra se ve negro (o vuelve a verse).
    OcultarFuera(bool),
    /// Los jugadores olvidan lo explorado (vuelven a ver solo la zona inicial y lo que ven ahora).
    OlvidarExplorado,
}

/// Los cambios ya resueltos de una edición: lo que va en el delta `MazmorraCambiada`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CambiosMazmorra {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocultar_fuera: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suelo_poner: Capa,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suelo_quitar: Capa,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub oscuro_poner: Capa,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub oscuro_quitar: Capa,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inicial_poner: Capa,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inicial_quitar: Capa,
    /// Lo que descubren las fichas de los jugadores (`vision`), o lo que se olvida.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub explorado_poner: Capa,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub explorado_quitar: Capa,
    /// Muros nuevos o que cambian (sustituyen al del mismo borde).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub muros_poner: Vec<Muro>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub muros_quitar: Vec<Borde>,
    /// Luces nuevas o que cambian (sustituyen a la de la misma casilla).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub luces_poner: Vec<Luz>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub luces_quitar: Vec<Casilla>,
}

impl CambiosMazmorra {
    pub fn vacio(&self) -> bool {
        *self == CambiosMazmorra::default()
    }
}

// ========================================================
// APLICAR (deltas)
// ========================================================

/// Aplica unos cambios ya resueltos al mapa (`MazmorraCambiada`).
pub fn aplicar(mapa: &mut Mapa, c: &CambiosMazmorra) {
    let mut m = mapa.mazmorra.take().unwrap_or_default();
    if let Some(ocultar) = c.ocultar_fuera {
        m.ocultar_fuera = ocultar;
    }
    aplicar_capa(&mut m.suelo, &c.suelo_poner, &c.suelo_quitar);
    aplicar_capa(&mut m.oscuro, &c.oscuro_poner, &c.oscuro_quitar);
    aplicar_capa(&mut m.inicial, &c.inicial_poner, &c.inicial_quitar);
    aplicar_capa(&mut m.explorado, &c.explorado_poner, &c.explorado_quitar);
    if !c.muros_poner.is_empty() || !c.muros_quitar.is_empty() {
        let fuera: HashSet<Borde> = c.muros_quitar.iter().copied().chain(c.muros_poner.iter().map(|w| w.borde)).collect();
        m.muros.retain(|w| !fuera.contains(&w.borde));
        m.muros.extend(c.muros_poner.iter().cloned());
        m.muros.sort_by_key(|w| w.borde);
    }
    if !c.luces_poner.is_empty() || !c.luces_quitar.is_empty() {
        let fuera: HashSet<(u16, u16)> =
            c.luces_quitar.iter().map(|l| (l.x, l.y)).chain(c.luces_poner.iter().map(|l| (l.x, l.y))).collect();
        m.luces.retain(|l| !fuera.contains(&(l.x, l.y)));
        m.luces.extend(c.luces_poner.iter().copied());
        m.luces.sort_by_key(|l| (l.y, l.x));
    }
    mapa.mazmorra = (!m.vacia()).then_some(m);
}

/// Los cambios que deshacen a `c` sobre `mapa` (tal como está ANTES de aplicarlos): cada casilla, muro o luz que `c` toca vuelve a
/// como estaba, o se quita si no existía.
pub fn inverso(mapa: &Mapa, c: &CambiosMazmorra) -> CambiosMazmorra {
    let antes = mapa.mazmorra.clone().unwrap_or_default();
    let mut i = CambiosMazmorra::default();
    if c.ocultar_fuera.is_some() {
        i.ocultar_fuera = Some(antes.ocultar_fuera);
    }
    let capa = |actual: &[Tramo], poner: &[Tramo], quitar: &[Tramo]| -> (Capa, Capa) {
        let d = densa(actual);
        let tocadas: HashSet<(u16, u16)> =
            casillas_de(poner).chain(casillas_de(quitar)).map(|(x, y)| (y, x)).collect();
        let (mut poner_i, mut quitar_i) = (CapaDensa::new(), CapaDensa::new());
        for k in tocadas {
            match d.get(&k) {
                Some(&v) => poner_i.insert(k, v),
                None => quitar_i.insert(k, 0),
            };
        }
        (de_densa(&poner_i), de_densa(&quitar_i))
    };
    (i.suelo_poner, i.suelo_quitar) = capa(&antes.suelo, &c.suelo_poner, &c.suelo_quitar);
    (i.oscuro_poner, i.oscuro_quitar) = capa(&antes.oscuro, &c.oscuro_poner, &c.oscuro_quitar);
    (i.inicial_poner, i.inicial_quitar) = capa(&antes.inicial, &c.inicial_poner, &c.inicial_quitar);
    (i.explorado_poner, i.explorado_quitar) = capa(&antes.explorado, &c.explorado_poner, &c.explorado_quitar);
    let bordes: HashSet<Borde> = c.muros_quitar.iter().copied().chain(c.muros_poner.iter().map(|w| w.borde)).collect();
    for b in bordes {
        match antes.muros.iter().find(|w| w.borde == b) {
            Some(w) => i.muros_poner.push(w.clone()),
            None => i.muros_quitar.push(b),
        }
    }
    let luces: HashSet<(u16, u16)> =
        c.luces_quitar.iter().map(|l| (l.x, l.y)).chain(c.luces_poner.iter().map(|l| (l.x, l.y))).collect();
    for (x, y) in luces {
        match antes.luces.iter().find(|l| l.x == x && l.y == y) {
            Some(l) => i.luces_poner.push(*l),
            None => i.luces_quitar.push(Casilla { x, y }),
        }
    }
    i
}

/// Abre o cierra las puertas de esos bordes (`PuertaAlternada`).
pub fn poner_puertas(mapa: &mut Mapa, bordes: &[Borde], abierta: bool) {
    let Some(m) = mapa.mazmorra.as_mut() else { return };
    let bordes: HashSet<&Borde> = bordes.iter().collect();
    for w in m.muros.iter_mut().filter(|w| w.puerta.is_some() && bordes.contains(&w.borde)) {
        w.puerta = Some(abierta);
    }
}

// ========================================================
// GEOMETRÍA DE BORDES
// ========================================================

/// Los cuatro bordes de una casilla: arriba, abajo, izquierda, derecha.
pub fn bordes_de_casilla(x: u16, y: u16) -> [Borde; 4] {
    [
        Borde { x, y, vertical: false },
        Borde { x, y: y + 1, vertical: false },
        Borde { x, y, vertical: true },
        Borde { x: x + 1, y, vertical: true },
    ]
}

/// Las dos casillas que separa un borde (`None` si ese lado cae fuera del mapa).
pub fn lados_de_borde(r: Rejilla, b: Borde) -> [Option<(u16, u16)>; 2] {
    let dentro = |x: u16, y: u16| (x < r.columnas && y < r.filas).then_some((x, y));
    if b.vertical {
        [b.x.checked_sub(1).and_then(|x| dentro(x, b.y)), dentro(b.x, b.y)]
    } else {
        [b.y.checked_sub(1).and_then(|y| dentro(b.x, y)), dentro(b.x, b.y)]
    }
}

pub fn borde_valido(r: Rejilla, b: Borde) -> bool {
    if b.vertical {
        b.x <= r.columnas && b.y < r.filas
    } else {
        b.x < r.columnas && b.y <= r.filas
    }
}

/// Los bordes de puerta seguidos y en línea con `b` (él incluido): una sola puerta. Vacío si `b` no es una puerta.
pub fn grupo_puerta(m: &Mazmorra, b: Borde) -> Vec<Borde> {
    let puertas: HashSet<Borde> = m.muros.iter().filter(|w| w.puerta.is_some()).map(|w| w.borde).collect();
    if !puertas.contains(&b) {
        return vec![];
    }
    let mut grupo = BTreeSet::from([b]);
    let mut pendientes = vec![b];
    while let Some(a) = pendientes.pop() {
        let vecinos = if a.vertical {
            [a.y.checked_sub(1).map(|y| Borde { y, ..a }), a.y.checked_add(1).map(|y| Borde { y, ..a })]
        } else {
            [a.x.checked_sub(1).map(|x| Borde { x, ..a }), a.x.checked_add(1).map(|x| Borde { x, ..a })]
        };
        for v in vecinos.into_iter().flatten() {
            if puertas.contains(&v) && grupo.insert(v) {
                pendientes.push(v);
            }
        }
    }
    grupo.into_iter().collect()
}

// ========================================================
// RESOLVER (ediciones del front)
// ========================================================

fn rejilla_de(mapa: &Mapa) -> Result<Rejilla, String> {
    let r = Rejilla::de(mapa);
    if u32::from(r.columnas) * u32::from(r.filas) > MAX_CASILLAS_MAPA {
        return Err(format!(
            "El mapa tiene demasiadas casillas para una mazmorra ({}×{}; como mucho {MAX_CASILLAS_MAPA}): agranda la rejilla",
            r.columnas, r.filas
        ));
    }
    Ok(r)
}

fn validar_casillas(r: Rejilla, capa: &[Tramo]) -> Result<(), String> {
    if capa.len() > MAX_CASILLAS_EDICION || contar(capa) > MAX_CASILLAS_EDICION {
        return Err("Demasiadas casillas en una sola edición".into());
    }
    if capa.iter().any(|t| t.x0 > t.x1 || t.x1 >= r.columnas || t.y >= r.filas) {
        return Err("Hay casillas fuera del mapa".into());
    }
    Ok(())
}

fn validar_bordes(r: Rejilla, bordes: &[Borde]) -> Result<(), String> {
    if bordes.len() > MAX_BORDES_EDICION {
        return Err("Demasiados bordes en una sola edición".into());
    }
    if bordes.iter().any(|b| !borde_valido(r, *b)) {
        return Err("Hay bordes fuera del mapa".into());
    }
    Ok(())
}

fn validar_puntos(r: Rejilla, casillas: &[Casilla]) -> Result<(), String> {
    if casillas.len() > MAX_LUCES * 10 {
        return Err("Demasiadas luces en una sola edición".into());
    }
    if casillas.iter().any(|c| c.x >= r.columnas || c.y >= r.filas) {
        return Err("Hay casillas fuera del mapa".into());
    }
    Ok(())
}

fn validar_estilo_muro(e: &EstiloMuro) -> Result<(), String> {
    if e.grosor == 0 || e.grosor > MAX_GROSOR_MURO {
        return Err(format!("El grosor de un muro va de 1 a {MAX_GROSOR_MURO}"));
    }
    Ok(())
}

fn validar_radio(radio: u16) -> Result<(), String> {
    if radio == 0 || radio > MAX_RADIO_LUZ {
        return Err(format!("El radio de una luz va de 1 a {MAX_RADIO_LUZ} m"));
    }
    Ok(())
}

/// Pone (`Some(v)`) o quita (`None`) esas casillas de una capa: solo las que cambian.
fn cambiar_capa(actual: &[Tramo], casillas: &[Tramo], valor: Option<u32>) -> (Capa, Capa) {
    let d = densa(actual);
    let (mut poner, mut quitar) = (CapaDensa::new(), CapaDensa::new());
    for (x, y) in casillas_de(casillas) {
        let hay = d.get(&(y, x)).copied();
        match valor {
            Some(v) if hay != Some(v) => {
                poner.insert((y, x), v);
            }
            None if hay.is_some() => {
                quitar.insert((y, x), 1);
            }
            _ => {}
        }
    }
    (de_densa(&poner), de_densa(&quitar))
}

/// Pinta (`Some(color)`) o borra (`None`) suelo y pone o quita los muros automáticos de su contorno.
fn resolver_suelo(r: Rejilla, m: &Mazmorra, casillas: &[Tramo], color: Option<[u8; 4]>, muro: &EstiloMuro, c: &mut CambiosMazmorra) {
    let suelo = densa(&m.suelo);
    let mut nuevo = suelo.clone();
    let (mut poner, mut quitar) = (CapaDensa::new(), CapaDensa::new());
    // Las casillas que entran en la mazmorra o salen de ella (no las que solo cambian de color): sus bordes se revisan
    let mut cambiadas: Vec<(u16, u16)> = vec![];
    for (x, y) in casillas_de(casillas) {
        let hay = suelo.get(&(y, x)).copied();
        match color.map(empaquetar) {
            Some(v) if hay != Some(v) => {
                poner.insert((y, x), v);
                nuevo.insert((y, x), v);
                if hay.is_none() {
                    cambiadas.push((x, y));
                }
            }
            None if hay.is_some() => {
                quitar.insert((y, x), 1);
                nuevo.remove(&(y, x));
                cambiadas.push((x, y));
            }
            _ => {}
        }
    }
    c.suelo_poner = de_densa(&poner);
    c.suelo_quitar = de_densa(&quitar);
    // La zona inicial solo existe sobre el suelo: lo que deja de ser mazmorra sale de ella
    let inicial = densa(&m.inicial);
    let fuera: CapaDensa = quitar.keys().filter(|k| inicial.contains_key(k)).map(|&k| (k, 1)).collect();
    c.inicial_quitar = de_densa(&fuera);
    // Lo explorado también es solo suelo
    let explorado = densa(&m.explorado);
    let fuera: CapaDensa = quitar.keys().filter(|k| explorado.contains_key(k)).map(|&k| (k, 1)).collect();
    c.explorado_quitar = de_densa(&fuera);

    let muros: HashMap<Borde, &Muro> = m.muros.iter().map(|w| (w.borde, w)).collect();
    let es_suelo = |l: Option<(u16, u16)>| l.is_some_and(|(x, y)| nuevo.contains_key(&(y, x)));
    let (mut muros_poner, mut muros_quitar) = (BTreeMap::new(), BTreeSet::new());
    for (x, y) in cambiadas {
        for b in bordes_de_casilla(x, y) {
            let [a, z] = lados_de_borde(r, b);
            let contorno = es_suelo(a) != es_suelo(z);
            match muros.get(&b) {
                None if contorno => {
                    muros_poner.insert(b, Muro { borde: b, color: opaco(muro.color), grosor: muro.grosor, automatico: true, puerta: None, sobre_muro: false, atras: false, candado: false });
                }
                Some(w) if !contorno && w.automatico => {
                    muros_quitar.insert(b);
                }
                _ => {}
            }
        }
    }
    c.muros_poner = muros_poner.into_values().collect();
    c.muros_quitar = muros_quitar.into_iter().collect();
}

/// El color de un suelo tras un cambio de estilo (color y opacidad).
fn con_estilo(color: [u8; 4], cambio: &CambioEstilo) -> [u8; 4] {
    let [r, g, b, a] = color;
    let [r, g, b] = cambio.color.unwrap_or([r, g, b]);
    [r, g, b, cambio.opacidad.unwrap_or(a)]
}

/// Los muros no tienen transparencia: la opacidad es solo del suelo.
fn opaco([r, g, b, _]: [u8; 4]) -> [u8; 4] {
    [r, g, b, 255]
}

/// Valida una edición contra el mapa y la convierte en cambios explícitos. Sin cambios, `CambiosMazmorra` vacío.
pub fn resolver(mapa: &Mapa, edicion: &EdicionMazmorra) -> Result<CambiosMazmorra, String> {
    let r = rejilla_de(mapa)?;
    let m = mapa.mazmorra.clone().unwrap_or_default();
    let mut c = CambiosMazmorra::default();
    let muros: HashMap<Borde, &Muro> = m.muros.iter().map(|w| (w.borde, w)).collect();
    match edicion {
        EdicionMazmorra::Suelo { casillas, color, muro } => {
            validar_casillas(r, casillas)?;
            validar_estilo_muro(muro)?;
            resolver_suelo(r, &m, casillas, *color, muro, &mut c);
        }
        EdicionMazmorra::Muros { bordes, estilo } => {
            validar_bordes(r, bordes)?;
            let mut poner = BTreeMap::new();
            let mut quitar = BTreeSet::new();
            for b in bordes {
                match (estilo, muros.get(b)) {
                    (Some(e), hay) => {
                        validar_estilo_muro(e)?;
                        let nuevo = Muro { borde: *b, color: opaco(e.color), grosor: e.grosor, automatico: false, puerta: None, sobre_muro: false, atras: false, candado: false };
                        if hay.is_none_or(|w| **w != nuevo) {
                            poner.insert(*b, nuevo);
                        }
                    }
                    (None, Some(_)) => {
                        quitar.insert(*b);
                    }
                    (None, None) => {}
                }
            }
            c.muros_poner = poner.into_values().collect();
            c.muros_quitar = quitar.into_iter().collect();
        }
        EdicionMazmorra::Puertas { bordes, estilo, puerta, atras } => {
            validar_bordes(r, bordes)?;
            validar_estilo_muro(estilo)?;
            let mut poner = BTreeMap::new();
            let mut quitar = BTreeSet::new();
            for b in bordes {
                let nuevo = match (muros.get(b), puerta) {
                    (Some(w), true) if w.puerta.is_none() => Muro { color: opaco(estilo.color), grosor: estilo.grosor, automatico: false, puerta: Some(false), sobre_muro: true, atras: atras.contains(b), ..(*w).clone() },
                    (None, true) => Muro { borde: *b, color: opaco(estilo.color), grosor: estilo.grosor, automatico: false, puerta: Some(false), sobre_muro: false, atras: atras.contains(b), candado: false },
                    // Quitar la puerta: si estaba sobre un muro vuelve a ser ese muro; si se hizo directamente, desaparece
                    (Some(w), false) if w.puerta.is_some() && w.sobre_muro => Muro { color: opaco(estilo.color), grosor: estilo.grosor, automatico: false, puerta: None, sobre_muro: false, atras: false, candado: false, ..(*w).clone() },
                    (Some(w), false) if w.puerta.is_some() => {
                        quitar.insert(*b);
                        continue;
                    }
                    _ => continue,
                };
                poner.insert(*b, nuevo);
            }
            c.muros_poner = poner.into_values().collect();
            c.muros_quitar = quitar.into_iter().collect();
        }
        EdicionMazmorra::Candado { bordes, candado } => {
            validar_bordes(r, bordes)?;
            let mut poner = BTreeMap::new();
            for g in bordes.iter().flat_map(|b| grupo_puerta(&m, *b)) {
                let Some(w) = muros.get(&g) else { continue };
                if w.candado != *candado || (*candado && w.puerta != Some(false)) {
                    poner.insert(g, Muro { candado: *candado, puerta: if *candado { Some(false) } else { w.puerta }, ..(*w).clone() });
                }
            }
            c.muros_poner = poner.into_values().collect();
        }
        EdicionMazmorra::Oscuridad { casillas, oscuro } => {
            validar_casillas(r, casillas)?;
            (c.oscuro_poner, c.oscuro_quitar) = cambiar_capa(&m.oscuro, casillas, oscuro.then_some(1));
        }
        EdicionMazmorra::Inicial { casillas, visible } => {
            validar_casillas(r, casillas)?;
            if *visible {
                // Solo sobre la mazmorra: las casillas sin suelo no entran en la zona inicial
                let suelo = densa(&m.suelo);
                let dentro: CapaDensa = casillas_de(casillas).filter(|&(x, y)| suelo.contains_key(&(y, x))).map(|(x, y)| ((y, x), 1)).collect();
                c.inicial_poner = cambiar_capa(&m.inicial, &de_densa(&dentro), Some(1)).0;
            } else {
                c.inicial_quitar = cambiar_capa(&m.inicial, casillas, None).1;
            }
        }
        EdicionMazmorra::Luces { casillas, radio } => {
            validar_puntos(r, casillas)?;
            let hay: HashMap<(u16, u16), &Luz> = m.luces.iter().map(|l| ((l.x, l.y), l)).collect();
            let unicas: BTreeSet<(u16, u16)> = casillas.iter().map(|c| (c.x, c.y)).collect();
            for (x, y) in unicas {
                match radio {
                    Some(radio) => {
                        validar_radio(*radio)?;
                        let nueva = Luz { x, y, radio: *radio };
                        if hay.get(&(x, y)).is_none_or(|l| **l != nueva) {
                            c.luces_poner.push(nueva);
                        }
                    }
                    None if hay.contains_key(&(x, y)) => c.luces_quitar.push(Casilla { x, y }),
                    None => {}
                }
            }
        }
        EdicionMazmorra::Estilo { casillas, bordes, luces, cambio } => {
            validar_casillas(r, casillas)?;
            validar_bordes(r, bordes)?;
            validar_puntos(r, luces)?;
            if let Some(g) = cambio.grosor {
                validar_estilo_muro(&EstiloMuro { color: [0; 4], grosor: g })?;
            }
            if let Some(radio) = cambio.radio {
                validar_radio(radio)?;
            }
            let suelo = densa(&m.suelo);
            let mut poner = CapaDensa::new();
            for (x, y) in casillas_de(casillas) {
                if let Some(&v) = suelo.get(&(y, x)) {
                    let nuevo = empaquetar(con_estilo(desempaquetar(v), cambio));
                    if nuevo != v {
                        poner.insert((y, x), nuevo);
                    }
                }
            }
            c.suelo_poner = de_densa(&poner);
            let unicos: BTreeSet<Borde> = bordes.iter().copied().collect();
            for b in unicos {
                if let Some(w) = muros.get(&b) {
                    // A los muros solo les llega el color (la opacidad es del suelo) y el grosor
                    let nuevo = Muro { color: opaco(con_estilo(w.color, &CambioEstilo { opacidad: None, ..*cambio })), grosor: cambio.grosor.unwrap_or(w.grosor), ..(*w).clone() };
                    if nuevo != **w {
                        c.muros_poner.push(nuevo);
                    }
                }
            }
            if let Some(radio) = cambio.radio {
                let unicas: HashSet<(u16, u16)> = luces.iter().map(|c| (c.x, c.y)).collect();
                c.luces_poner = m.luces.iter().filter(|l| unicas.contains(&(l.x, l.y)) && l.radio != radio).map(|l| Luz { radio, ..*l }).collect();
            }
        }
        EdicionMazmorra::Borrar { casillas, oscuras, bordes, luces, muro } => {
            validar_casillas(r, casillas)?;
            validar_casillas(r, oscuras)?;
            validar_bordes(r, bordes)?;
            validar_puntos(r, luces)?;
            validar_estilo_muro(muro)?;
            resolver_suelo(r, &m, casillas, None, muro, &mut c);
            (_, c.oscuro_quitar) = cambiar_capa(&m.oscuro, oscuras, None);
            // Los muros elegidos se van aunque el borrado del suelo los hubiera puesto
            let elegidos: BTreeSet<Borde> = bordes.iter().copied().filter(|b| muros.contains_key(b)).collect();
            c.muros_poner.retain(|w| !bordes.contains(&w.borde));
            let mut quitar: BTreeSet<Borde> = c.muros_quitar.iter().copied().collect();
            quitar.extend(elegidos);
            c.muros_quitar = quitar.into_iter().collect();
            let unicas: BTreeSet<(u16, u16)> = luces.iter().map(|c| (c.x, c.y)).collect();
            c.luces_quitar = m.luces.iter().filter(|l| unicas.contains(&(l.x, l.y))).map(|l| Casilla { x: l.x, y: l.y }).collect();
        }
        EdicionMazmorra::Mover { casillas, oscuras, bordes, luces, dx, dy, muro } => {
            validar_casillas(r, casillas)?;
            validar_casillas(r, oscuras)?;
            validar_bordes(r, bordes)?;
            validar_puntos(r, luces)?;
            validar_estilo_muro(muro)?;
            c = resolver_mover(mapa, r, casillas, oscuras, bordes, luces, (*dx, *dy), muro)?;
        }
        EdicionMazmorra::OcultarFuera(ocultar) => {
            if *ocultar != m.ocultar_fuera {
                c.ocultar_fuera = Some(*ocultar);
            }
        }
        EdicionMazmorra::OlvidarExplorado => c.explorado_quitar = m.explorado.clone(),
    }
    // Los topes se miran sobre el resultado
    if !c.vacio() {
        let mut prueba = mapa.clone();
        aplicar(&mut prueba, &c);
        let m = prueba.mazmorra.unwrap_or_default();
        if m.muros.len() > MAX_MUROS {
            return Err(format!("Una mazmorra puede tener como mucho {MAX_MUROS} muros"));
        }
        if m.luces.len() > MAX_LUCES {
            return Err(format!("Una mazmorra puede tener como mucho {MAX_LUCES} luces"));
        }
    }
    Ok(c)
}

/// Una mazmorra que llega de FUERA (la de un mapa exportado, ver `mapa_exportado.rs`): entrada NO fiable. La comprueba contra la
/// rejilla del mapa donde se va a poner y la devuelve limpia (capas sin repetidos, `inicial` y `explorado` solo sobre suelo, candado
/// solo en puertas cerradas, sin los campos derivados de los jugadores), o el motivo por el que no vale.
pub fn validar_importada(r: Rejilla, m: &Mazmorra) -> Result<Mazmorra, String> {
    if u32::from(r.columnas) * u32::from(r.filas) > MAX_CASILLAS_MAPA {
        return Err(format!("El mapa tiene demasiadas casillas para una mazmorra (como mucho {MAX_CASILLAS_MAPA})"));
    }
    let capa = |c: &[Tramo], valor_fijo: bool| -> Result<CapaDensa, String> {
        if c.len() > MAX_CASILLAS_MAPA as usize || contar(c) > MAX_CASILLAS_MAPA as usize {
            return Err("La mazmorra tiene demasiadas casillas".into());
        }
        if c.iter().any(|t| t.x0 > t.x1 || t.x1 >= r.columnas || t.y >= r.filas) {
            return Err("La mazmorra tiene casillas fuera del mapa".into());
        }
        let mut d = densa(c);
        if valor_fijo {
            d.values_mut().for_each(|v| *v = 1);
        }
        Ok(d)
    };
    let suelo = capa(&m.suelo, false)?;
    let oscuro = capa(&m.oscuro, true)?;
    let sobre_suelo = |d: CapaDensa| -> CapaDensa { d.into_iter().filter(|(k, _)| suelo.contains_key(k)).collect() };
    let inicial = sobre_suelo(capa(&m.inicial, true)?);
    let explorado = sobre_suelo(capa(&m.explorado, true)?);

    if m.muros.len() > MAX_MUROS {
        return Err(format!("Una mazmorra puede tener como mucho {MAX_MUROS} muros"));
    }
    let mut muros: BTreeMap<Borde, Muro> = BTreeMap::new();
    for w in &m.muros {
        if !borde_valido(r, w.borde) {
            return Err("La mazmorra tiene muros fuera del mapa".into());
        }
        if w.grosor == 0 || w.grosor > MAX_GROSOR_MURO {
            return Err(format!("El grosor de un muro va de 1 a {MAX_GROSOR_MURO}"));
        }
        let mut w = w.clone();
        w.color[3] = 255; // los muros son siempre opacos
        if w.puerta.is_none() {
            (w.candado, w.sobre_muro, w.atras) = (false, false, false);
        } else if w.candado {
            w.puerta = Some(false); // con candado, cerrada
        }
        if muros.insert(w.borde, w).is_some() {
            return Err("La mazmorra tiene dos muros en el mismo borde".into());
        }
    }

    if m.luces.len() > MAX_LUCES {
        return Err(format!("Una mazmorra puede tener como mucho {MAX_LUCES} luces"));
    }
    let mut luces: BTreeMap<(u16, u16), Luz> = BTreeMap::new();
    for l in &m.luces {
        if l.x >= r.columnas || l.y >= r.filas {
            return Err("La mazmorra tiene luces fuera del mapa".into());
        }
        validar_radio(l.radio)?;
        if luces.insert((l.y, l.x), *l).is_some() {
            return Err("La mazmorra tiene dos luces en la misma casilla".into());
        }
    }

    Ok(Mazmorra {
        suelo: de_densa(&suelo),
        oscuro: de_densa(&oscuro),
        inicial: de_densa(&inicial),
        explorado: de_densa(&explorado),
        muros: muros.into_values().collect(),
        luces: luces.into_values().collect(),
        ocultar_fuera: m.ocultar_fuera,
        ..Mazmorra::default()
    })
}

/// Lo que hay que cambiar para pasar de `antes` a `despues` (capas, muros y luces; no `ocultar_fuera`).
pub(crate) fn diferencia(antes: &Mazmorra, despues: &Mazmorra) -> CambiosMazmorra {
    let mut c = CambiosMazmorra::default();
    let capa = |a: &[Tramo], d: &[Tramo]| -> (Capa, Capa) {
        let (a, d) = (densa(a), densa(d));
        let poner: CapaDensa = d.iter().filter(|(k, v)| a.get(k) != Some(v)).map(|(k, v)| (*k, *v)).collect();
        let quitar: CapaDensa = a.keys().filter(|k| !d.contains_key(k)).map(|k| (*k, 1)).collect();
        (de_densa(&poner), de_densa(&quitar))
    };
    (c.suelo_poner, c.suelo_quitar) = capa(&antes.suelo, &despues.suelo);
    (c.oscuro_poner, c.oscuro_quitar) = capa(&antes.oscuro, &despues.oscuro);
    (c.inicial_poner, c.inicial_quitar) = capa(&antes.inicial, &despues.inicial);
    (c.explorado_poner, c.explorado_quitar) = capa(&antes.explorado, &despues.explorado);
    let viejos: HashMap<Borde, &Muro> = antes.muros.iter().map(|w| (w.borde, w)).collect();
    let nuevos: HashMap<Borde, &Muro> = despues.muros.iter().map(|w| (w.borde, w)).collect();
    c.muros_poner = despues.muros.iter().filter(|w| viejos.get(&w.borde) != Some(w)).cloned().collect();
    c.muros_quitar = antes.muros.iter().filter(|w| !nuevos.contains_key(&w.borde)).map(|w| w.borde).collect();
    let viejas: HashMap<(u16, u16), &Luz> = antes.luces.iter().map(|l| ((l.x, l.y), l)).collect();
    let nuevas: HashSet<(u16, u16)> = despues.luces.iter().map(|l| (l.x, l.y)).collect();
    c.luces_poner = despues.luces.iter().filter(|l| viejas.get(&(l.x, l.y)) != Some(l)).copied().collect();
    c.luces_quitar = antes.luces.iter().filter(|l| !nuevas.contains(&(l.x, l.y))).map(|l| Casilla { x: l.x, y: l.y }).collect();
    c
}

/// Mueve lo elegido `(dx, dy)` casillas: se aplica sobre una copia del mapa y se devuelve la diferencia, así lo que Rust guarda son
/// cambios explícitos como en cualquier otra edición (y se deshace con `inverso`).
#[allow(clippy::too_many_arguments)]
fn resolver_mover(
    mapa: &Mapa,
    r: Rejilla,
    casillas: &[Tramo],
    oscuras: &[Tramo],
    bordes: &[Borde],
    luces: &[Casilla],
    (dx, dy): (i32, i32),
    muro: &EstiloMuro,
) -> Result<CambiosMazmorra, String> {
    if dx == 0 && dy == 0 {
        return Ok(CambiosMazmorra::default());
    }
    let fuera = || "Eso se saldría del mapa".to_string();
    let mover = |x: u16, y: u16| -> Result<(u16, u16), String> {
        let (nx, ny) = (i32::from(x) + dx, i32::from(y) + dy);
        if nx < 0 || ny < 0 || nx >= i32::from(r.columnas) || ny >= i32::from(r.filas) {
            return Err(fuera());
        }
        Ok((nx as u16, ny as u16))
    };
    let mover_borde = |b: Borde| -> Result<Borde, String> {
        let (nx, ny) = (i32::from(b.x) + dx, i32::from(b.y) + dy);
        if nx < 0 || ny < 0 || nx > i32::from(u16::MAX) || ny > i32::from(u16::MAX) {
            return Err(fuera());
        }
        let n = Borde { x: nx as u16, y: ny as u16, vertical: b.vertical };
        if borde_valido(r, n) { Ok(n) } else { Err(fuera()) }
    };
    let antes = mapa.mazmorra.clone().unwrap_or_default();
    let mut p = mapa.clone();
    let aplicar_edicion = |p: &mut Mapa, e: EdicionMazmorra| -> Result<(), String> {
        let c = resolver(p, &e)?;
        aplicar(p, &c);
        Ok(())
    };

    // Lo que se lleva
    let suelo = densa(&antes.suelo);
    let inicial = densa(&antes.inicial);
    let mut con_color: BTreeMap<u32, CapaDensa> = BTreeMap::new();
    let mut viejas = CapaDensa::new();
    let mut iniciales_nuevas = CapaDensa::new();
    for (x, y) in casillas_de(casillas) {
        if let Some(&v) = suelo.get(&(y, x)) {
            let (nx, ny) = mover(x, y)?;
            viejas.insert((y, x), 0);
            con_color.entry(v).or_default().insert((ny, nx), 0);
            if inicial.contains_key(&(y, x)) {
                iniciales_nuevas.insert((ny, nx), 1);
            }
        }
    }
    let muros_movidos: Vec<Muro> = {
        let elegidos: HashSet<Borde> = bordes.iter().copied().collect();
        let mut v = Vec::new();
        for w in antes.muros.iter().filter(|w| elegidos.contains(&w.borde)) {
            v.push(Muro { borde: mover_borde(w.borde)?, automatico: false, ..w.clone() });
        }
        v
    };
    let oscuras_viejas: Vec<(u16, u16)> = casillas_de(oscuras).filter(|&(x, y)| antes.oscuro.iter().any(|t| t.y == y && t.x0 <= x && x <= t.x1)).collect();
    let mut oscuras_nuevas = Vec::new();
    for &(x, y) in &oscuras_viejas {
        oscuras_nuevas.push(mover(x, y)?);
    }
    let unicas: HashSet<(u16, u16)> = luces.iter().map(|c| (c.x, c.y)).collect();
    let luces_movidas: Vec<Luz> = {
        let mut v = Vec::new();
        for l in antes.luces.iter().filter(|l| unicas.contains(&(l.x, l.y))) {
            let (nx, ny) = mover(l.x, l.y)?;
            v.push(Luz { x: nx, y: ny, ..*l });
        }
        v
    };

    // 1. Los muros elegidos se van de su sitio; el suelo se quita (sus muros automáticos se ajustan) y se pone en el nuevo, color a color
    if !bordes.is_empty() {
        aplicar_edicion(&mut p, EdicionMazmorra::Muros { bordes: bordes.to_vec(), estilo: None })?;
    }
    if !viejas.is_empty() {
        aplicar_edicion(&mut p, EdicionMazmorra::Suelo { casillas: de_densa(&viejas), color: None, muro: muro.clone() })?;
        for (v, celdas) in &con_color {
            aplicar_edicion(&mut p, EdicionMazmorra::Suelo { casillas: de_densa(celdas), color: Some(desempaquetar(*v)), muro: muro.clone() })?;
        }
    }
    let mut m = p.mazmorra.take().unwrap_or_default();
    // La zona inicial acompaña al suelo
    aplicar_capa(&mut m.inicial, &de_densa(&iniciales_nuevas), &[]);
    // 2. Muros (y puertas) en su sitio nuevo: mandan sobre lo que hubiera
    let nuevos: HashSet<Borde> = muros_movidos.iter().map(|w| w.borde).collect();
    m.muros.retain(|w| !nuevos.contains(&w.borde));
    m.muros.extend(muros_movidos);
    m.muros.sort_by_key(|w| w.borde);
    // 3. Oscuridad y luces
    let quitar: CapaDensa = oscuras_viejas.iter().map(|&(x, y)| ((y, x), 1)).collect();
    let poner: CapaDensa = oscuras_nuevas.iter().map(|&(x, y)| ((y, x), 1)).collect();
    aplicar_capa(&mut m.oscuro, &de_densa(&poner), &de_densa(&quitar));
    m.luces.retain(|l| !unicas.contains(&(l.x, l.y)));
    let ocupadas: HashSet<(u16, u16)> = luces_movidas.iter().map(|l| (l.x, l.y)).collect();
    m.luces.retain(|l| !ocupadas.contains(&(l.x, l.y)));
    m.luces.extend(luces_movidas);
    m.luces.sort_by_key(|l| (l.y, l.x));
    Ok(diferencia(&antes, &m))
}

/// ¿Hay un candado en ese borde?
pub fn tiene_candado(mapa: &Mapa, borde: Borde) -> bool {
    mapa.mazmorra.as_ref().is_some_and(|m| m.muros.iter().any(|w| w.borde == borde && w.candado))
}

/// La puerta que hay en ese borde (con las que van seguidas a ella) y si queda abierta tras alternarla.
pub fn resolver_puerta(mapa: &Mapa, borde: Borde) -> Result<(Vec<Borde>, bool), String> {
    let m = mapa.mazmorra.as_ref().ok_or("Ese mapa no tiene puertas")?;
    let abierta = m.muros.iter().find(|w| w.borde == borde).and_then(|w| w.puerta).ok_or("Ahí no hay ninguna puerta")?;
    let grupo = grupo_puerta(m, borde);
    if m.muros.iter().any(|w| w.candado && grupo.contains(&w.borde)) {
        return Err("La puerta tiene candado".into());
    }
    Ok((grupo, !abierta))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mapa de 10×8 casillas (rejilla de 50 px).
    fn mapa() -> Mapa {
        Mapa {
            id: 1, id_zona: 1, nombre: "1".into(), url_imagen_fondo: None, ancho: 500, alto: 400, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: false, batalla: None, mazmorra: None,
        }
    }

    const GRIS: [u8; 4] = [120, 120, 120, 255];
    const MURO: EstiloMuro = EstiloMuro { color: [0, 0, 0, 255], grosor: 3 };

    fn rect(x0: u16, y0: u16, x1: u16, y1: u16) -> Capa {
        (y0..=y1).map(|y| Tramo { y, x0, x1, v: 1 }).collect()
    }

    fn editar(m: &mut Mapa, e: EdicionMazmorra) -> CambiosMazmorra {
        let c = resolver(m, &e).unwrap();
        aplicar(m, &c);
        c
    }

    fn muro_en(m: &Mapa, b: Borde) -> Option<&Muro> {
        m.mazmorra.as_ref()?.muros.iter().find(|w| w.borde == b)
    }

    #[test]
    fn los_tramos_van_y_vuelven_y_se_juntan() {
        let mut d = CapaDensa::new();
        for x in [2, 3, 4, 7] {
            d.insert((1, x), 5);
        }
        d.insert((2, 0), 6);
        let capa = de_densa(&d);
        assert_eq!(capa, vec![Tramo { y: 1, x0: 2, x1: 4, v: 5 }, Tramo { y: 1, x0: 7, x1: 7, v: 5 }, Tramo { y: 2, x0: 0, x1: 0, v: 6 }]);
        assert_eq!(densa(&capa), d);
        assert_eq!(contar(&capa), 5);
        assert_eq!(serde_json::to_string(&capa[0]).unwrap(), "[1,2,4,5]");
    }

    #[test]
    fn pintar_una_habitacion_pone_su_contorno_de_muros() {
        let mut m = mapa();
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(1, 1, 3, 2), color: Some(GRIS), muro: MURO });
        let maz = m.mazmorra.as_ref().unwrap();
        assert_eq!(contar(&maz.suelo), 6);
        // 3×2: perímetro de 2·(3+2) = 10 bordes, todos automáticos
        assert_eq!(maz.muros.len(), 10);
        assert!(maz.muros.iter().all(|w| w.automatico));
        assert!(muro_en(&m, Borde { x: 1, y: 1, vertical: false }).is_some(), "arriba de (1,1)");
        assert!(muro_en(&m, Borde { x: 4, y: 2, vertical: true }).is_some(), "derecha de (3,2)");
        assert!(muro_en(&m, Borde { x: 2, y: 2, vertical: false }).is_none(), "entre (2,1) y (2,2) no: es dentro");

        // Ampliarla a la derecha quita el muro que queda dentro y rodea lo nuevo
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(4, 1, 4, 1), color: Some(GRIS), muro: MURO });
        assert!(muro_en(&m, Borde { x: 4, y: 1, vertical: true }).is_none());
        assert!(muro_en(&m, Borde { x: 4, y: 2, vertical: true }).is_some(), "(3,2)-(4,2): (4,2) no es suelo");
        assert!(muro_en(&m, Borde { x: 5, y: 1, vertical: true }).is_some());
    }

    #[test]
    fn borrar_suelo_rodea_el_hueco_y_respeta_los_muros_a_mano() {
        let mut m = mapa();
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 2, 0), color: Some(GRIS), muro: MURO });
        // Un muro a mano entre (0,0) y (1,0)
        let manual = Borde { x: 1, y: 0, vertical: true };
        editar(&mut m, EdicionMazmorra::Muros { bordes: vec![manual], estilo: Some(MURO) });
        // Se borra (1,0): su borde con (2,0) pasa a contorno; el manual (con (0,0)) sigue y no es automático
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(1, 0, 1, 0), color: None, muro: MURO });
        assert!(muro_en(&m, Borde { x: 2, y: 0, vertical: true }).is_some_and(|w| w.automatico));
        assert!(muro_en(&m, manual).is_some_and(|w| !w.automatico));
        // Lo de arriba/abajo de (1,0) ya no es contorno
        assert!(muro_en(&m, Borde { x: 1, y: 1, vertical: false }).is_none());
        // Borrarlo todo deja solo el muro a mano
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 2, 0), color: None, muro: MURO });
        assert_eq!(m.mazmorra.as_ref().unwrap().muros.len(), 1);
        editar(&mut m, EdicionMazmorra::Muros { bordes: vec![manual], estilo: None });
        assert!(m.mazmorra.is_none(), "sin nada vuelve a None");
    }

    #[test]
    fn cambiar_solo_el_color_no_toca_los_muros() {
        let mut m = mapa();
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 1, 1), color: Some(GRIS), muro: MURO });
        let c = editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 1, 1), color: Some([200, 0, 0, 128]), muro: MURO });
        assert!(c.muros_poner.is_empty() && c.muros_quitar.is_empty());
        assert_eq!(contar(&c.suelo_poner), 4);
        // Repetirlo no cambia nada
        assert!(resolver(&m, &EdicionMazmorra::Suelo { casillas: rect(0, 0, 1, 1), color: Some([200, 0, 0, 128]), muro: MURO }).unwrap().vacio());
    }

    #[test]
    fn la_puerta_toma_su_propio_color_y_al_quitarla_el_del_muro() {
        let mut m = mapa();
        let b = Borde { x: 3, y: 6, vertical: true };
        let azul = EstiloMuro { color: [14, 165, 233, 255], grosor: 3 };
        editar(&mut m, EdicionMazmorra::Muros { bordes: vec![b], estilo: Some(MURO) });
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![b], estilo: azul, puerta: true, atras: vec![] });
        let w = muro_en(&m, b).unwrap();
        assert_eq!((w.color, w.grosor, w.puerta), ([14, 165, 233, 255], 3, Some(false)));
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![b], estilo: MURO, puerta: false, atras: vec![] });
        let w = muro_en(&m, b).unwrap();
        assert_eq!((w.color, w.puerta), (opaco(MURO.color), None), "estaba sobre un muro: vuelve a serlo");
    }

    #[test]
    fn la_hoja_de_la_puerta_va_en_el_lado_pedido() {
        let mut m = mapa();
        let (a, b) = (Borde { x: 3, y: 6, vertical: true }, Borde { x: 3, y: 7, vertical: true });
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![a, b], estilo: MURO, puerta: true, atras: vec![b] });
        assert!(!muro_en(&m, a).unwrap().atras && muro_en(&m, b).unwrap().atras);
    }

    #[test]
    fn quitar_una_puerta_la_deja_como_muro_solo_si_estaba_sobre_un_muro() {
        let mut m = mapa();
        let (sobre, directa) = (Borde { x: 3, y: 6, vertical: true }, Borde { x: 3, y: 7, vertical: true });
        editar(&mut m, EdicionMazmorra::Muros { bordes: vec![sobre], estilo: Some(MURO) });
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![sobre, directa], estilo: MURO, puerta: true, atras: vec![] });
        assert!(muro_en(&m, sobre).unwrap().sobre_muro && !muro_en(&m, directa).unwrap().sobre_muro);
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![sobre, directa], estilo: MURO, puerta: false, atras: vec![] });
        assert_eq!(muro_en(&m, sobre).unwrap().puerta, None, "vuelve a ser un muro");
        assert!(!muro_en(&m, sobre).unwrap().sobre_muro);
        assert!(muro_en(&m, directa).is_none(), "la creada directamente desaparece");
    }

    #[test]
    fn las_puertas_seguidas_son_una_y_se_abren_juntas() {
        let mut m = mapa();
        let tres: Vec<Borde> = (2..5).map(|y| Borde { x: 3, y, vertical: true }).collect();
        editar(&mut m, EdicionMazmorra::Puertas { bordes: tres.clone(), estilo: MURO, puerta: true, atras: vec![] });
        // Una suelta más allá, no seguida
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![Borde { x: 3, y: 6, vertical: true }], estilo: MURO, puerta: true, atras: vec![] });
        let maz = m.mazmorra.clone().unwrap();
        assert_eq!(grupo_puerta(&maz, tres[1]), tres);
        let (grupo, abierta) = resolver_puerta(&m, tres[0]).unwrap();
        assert!(abierta);
        poner_puertas(&mut m, &grupo, abierta);
        let maz = m.mazmorra.as_ref().unwrap();
        assert!(tres.iter().all(|b| maz.muros.iter().any(|w| w.borde == *b && w.puerta == Some(true))));
        assert!(maz.muros.iter().any(|w| w.borde.y == 6 && w.puerta == Some(false)));
        // Quitarla: se hizo directamente, así que el borde queda vacío
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![tres[0]], estilo: MURO, puerta: false, atras: vec![] });
        assert!(muro_en(&m, tres[0]).is_none());
        assert!(resolver_puerta(&m, Borde { x: 0, y: 0, vertical: false }).is_err());
    }

    #[test]
    fn estilo_y_borrar_lo_seleccionado() {
        let mut m = mapa();
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 1, 0), color: Some(GRIS), muro: MURO });
        editar(&mut m, EdicionMazmorra::Luces { casillas: vec![Casilla { x: 0, y: 0 }], radio: Some(6) });
        let arriba = Borde { x: 0, y: 0, vertical: false };
        let cambio = CambioEstilo { color: Some([255, 0, 0]), opacidad: None, grosor: Some(5), radio: Some(9) };
        editar(&mut m, EdicionMazmorra::Estilo { casillas: rect(0, 0, 0, 0), bordes: vec![arriba], luces: vec![Casilla { x: 0, y: 0 }], cambio });
        let maz = m.mazmorra.clone().unwrap();
        assert_eq!(densa(&maz.suelo)[&(0, 0)], empaquetar([255, 0, 0, 255]));
        assert_eq!(densa(&maz.suelo)[&(0, 1)], empaquetar(GRIS), "la otra no estaba seleccionada");
        let w = muro_en(&m, arriba).unwrap();
        assert_eq!((w.color, w.grosor, w.automatico), ([255, 0, 0, 255], 5, true));
        assert_eq!(maz.luces[0].radio, 9);

        editar(&mut m, EdicionMazmorra::Borrar { casillas: rect(0, 0, 0, 0), oscuras: vec![], bordes: vec![Borde { x: 1, y: 0, vertical: true }], luces: vec![Casilla { x: 0, y: 0 }], muro: MURO });
        let maz = m.mazmorra.clone().unwrap();
        assert_eq!(contar(&maz.suelo), 1);
        assert!(maz.luces.is_empty());
        assert!(muro_en(&m, Borde { x: 1, y: 0, vertical: true }).is_none(), "el elegido se va aunque sea contorno nuevo");
    }

    #[test]
    fn mover_lo_elegido_lleva_suelo_muros_luces_y_oscuridad() {
        let mut m = mapa();
        let rojo = [200, 0, 0, 255];
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 1, 0), color: Some(rojo), muro: MURO });
        editar(&mut m, EdicionMazmorra::Oscuridad { casillas: rect(0, 0, 0, 0), oscuro: true });
        editar(&mut m, EdicionMazmorra::Luces { casillas: vec![Casilla { x: 1, y: 0 }], radio: Some(7) });
        let suelto = Borde { x: 5, y: 5, vertical: true };
        editar(&mut m, EdicionMazmorra::Muros { bordes: vec![suelto], estilo: Some(MURO) });
        editar(
            &mut m,
            EdicionMazmorra::Mover {
                casillas: rect(0, 0, 1, 0),
                oscuras: rect(0, 0, 0, 0),
                bordes: vec![suelto],
                luces: vec![Casilla { x: 1, y: 0 }],
                dx: 3,
                dy: 2,
                muro: MURO,
            },
        );
        let maz = m.mazmorra.clone().unwrap();
        assert_eq!(casillas_de(&maz.suelo).collect::<Vec<_>>(), vec![(3, 2), (4, 2)]);
        assert_eq!(densa(&maz.suelo)[&(2, 3)], empaquetar(rojo), "con su color");
        assert_eq!(casillas_de(&maz.oscuro).collect::<Vec<_>>(), vec![(3, 2)]);
        assert_eq!((maz.luces.len(), maz.luces[0].x, maz.luces[0].y, maz.luces[0].radio), (1, 4, 2, 7));
        assert!(muro_en(&m, suelto).is_none() && muro_en(&m, Borde { x: 8, y: 7, vertical: true }).is_some());
        // El contorno automático del suelo se fue con él y se rehízo en el sitio nuevo
        assert!(muro_en(&m, Borde { x: 0, y: 0, vertical: false }).is_none());
        assert!(muro_en(&m, Borde { x: 3, y: 2, vertical: false }).is_some_and(|w| w.automatico));
        // Se sale del mapa: error
        assert!(resolver(&m, &EdicionMazmorra::Mover { casillas: rect(3, 2, 4, 2), oscuras: vec![], bordes: vec![], luces: vec![], dx: 20, dy: 0, muro: MURO }).is_err());
    }

    #[test]
    fn borrar_tambien_quita_las_casillas_oscuras_elegidas() {
        let mut m = mapa();
        editar(&mut m, EdicionMazmorra::Oscuridad { casillas: rect(0, 0, 2, 0), oscuro: true });
        editar(&mut m, EdicionMazmorra::Borrar { casillas: vec![], oscuras: rect(1, 0, 1, 0), bordes: vec![], luces: vec![], muro: MURO });
        assert_eq!(casillas_de(&m.mazmorra.as_ref().unwrap().oscuro).collect::<Vec<_>>(), vec![(0, 0), (2, 0)]);
    }

    #[test]
    fn oscuridad_y_zona_inicial() {
        let mut m = mapa();
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 0, 1), color: Some(GRIS), muro: MURO });
        editar(&mut m, EdicionMazmorra::Oscuridad { casillas: rect(0, 0, 9, 7), oscuro: true });
        // La zona inicial solo cae sobre el suelo: de las 4 casillas, 2
        editar(&mut m, EdicionMazmorra::Inicial { casillas: rect(0, 0, 1, 1), visible: true });
        let maz = m.mazmorra.clone().unwrap();
        assert_eq!((contar(&maz.oscuro), maz.oscuro.len(), contar(&maz.inicial)), (80, 8, 2));
        assert!(resolver(&m, &EdicionMazmorra::Inicial { casillas: rect(5, 5, 6, 6), visible: true }).unwrap().vacio());
        editar(&mut m, EdicionMazmorra::Oscuridad { casillas: rect(0, 0, 4, 7), oscuro: false });
        assert_eq!(contar(&m.mazmorra.as_ref().unwrap().oscuro), 40);
        // Lo que deja de ser suelo sale de la zona inicial
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 1, 0, 1), color: None, muro: MURO });
        assert_eq!(casillas_de(&m.mazmorra.as_ref().unwrap().inicial).collect::<Vec<_>>(), vec![(0, 0)]);
    }

    #[test]
    fn los_muros_son_siempre_opacos() {
        let mut m = mapa();
        let translucido = EstiloMuro { color: [10, 20, 30, 90], grosor: 3 };
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 0, 0), color: Some([1, 2, 3, 100]), muro: translucido });
        let arriba = Borde { x: 0, y: 0, vertical: false };
        assert_eq!(muro_en(&m, arriba).unwrap().color, [10, 20, 30, 255], "automático");
        let suelto = Borde { x: 5, y: 5, vertical: true };
        editar(&mut m, EdicionMazmorra::Muros { bordes: vec![suelto], estilo: Some(translucido) });
        assert_eq!(muro_en(&m, suelto).unwrap().color[3], 255, "a mano");
        let puerta = Borde { x: 6, y: 5, vertical: true };
        editar(&mut m, EdicionMazmorra::Puertas { bordes: vec![puerta], estilo: translucido, puerta: true, atras: vec![] });
        assert_eq!(muro_en(&m, puerta).unwrap().color[3], 255, "puerta");
        // La opacidad de una selección con suelo y muros solo cambia el suelo
        let cambio = CambioEstilo { color: Some([200, 0, 0]), opacidad: Some(40), ..Default::default() };
        editar(&mut m, EdicionMazmorra::Estilo { casillas: rect(0, 0, 0, 0), bordes: vec![arriba], luces: vec![], cambio });
        assert_eq!(densa(&m.mazmorra.as_ref().unwrap().suelo)[&(0, 0)], empaquetar([200, 0, 0, 40]));
        assert_eq!(muro_en(&m, arriba).unwrap().color, [200, 0, 0, 255]);
        // Solo opacidad: los muros no cambian
        let solo = CambioEstilo { opacidad: Some(255), ..Default::default() };
        let c = resolver(&m, &EdicionMazmorra::Estilo { casillas: vec![], bordes: vec![arriba], luces: vec![], cambio: solo }).unwrap();
        assert!(c.vacio());
    }

    #[test]
    fn negro_fuera_de_la_mazmorra_va_y_vuelve() {
        let mut m = mapa();
        editar(&mut m, EdicionMazmorra::Suelo { casillas: rect(0, 0, 0, 0), color: Some(GRIS), muro: MURO });
        assert!(resolver(&m, &EdicionMazmorra::OcultarFuera(false)).unwrap().vacio());
        editar(&mut m, EdicionMazmorra::OcultarFuera(true));
        assert!(m.mazmorra.as_ref().unwrap().ocultar_fuera);
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("ocultar_fuera"));
        editar(&mut m, EdicionMazmorra::OcultarFuera(false));
        assert!(!m.mazmorra.as_ref().unwrap().ocultar_fuera);
        assert!(!serde_json::to_string(&m).unwrap().contains("ocultar_fuera"));
    }

    #[test]
    fn lo_que_cae_fuera_o_se_pasa_de_los_topes_se_rechaza() {
        let m = mapa();
        assert!(resolver(&m, &EdicionMazmorra::Suelo { casillas: rect(9, 0, 10, 0), color: Some(GRIS), muro: MURO }).is_err());
        assert!(resolver(&m, &EdicionMazmorra::Muros { bordes: vec![Borde { x: 10, y: 8, vertical: false }], estilo: Some(MURO) }).is_err());
        assert!(resolver(&m, &EdicionMazmorra::Muros { bordes: vec![Borde { x: 10, y: 7, vertical: true }], estilo: Some(MURO) }).is_ok(), "borde derecho del mapa");
        assert!(resolver(&m, &EdicionMazmorra::Luces { casillas: vec![Casilla { x: 0, y: 0 }], radio: Some(0) }).is_err());
        assert!(resolver(&m, &EdicionMazmorra::Muros { bordes: vec![Borde { x: 0, y: 0, vertical: true }], estilo: Some(EstiloMuro { grosor: 0, ..MURO }) }).is_err());
        let enorme = Mapa { ancho: 16000, alto: 16000, rejilla: 5, ..mapa() };
        assert!(resolver(&enorme, &EdicionMazmorra::OcultarFuera(true)).is_err());
    }

    #[test]
    fn el_inverso_de_una_edicion_la_deshace() {
        let mut mapa = mapa();
        let ediciones = [
            EdicionMazmorra::Suelo { casillas: rect(1, 1, 4, 3), color: Some(GRIS), muro: MURO },
            EdicionMazmorra::Suelo { casillas: rect(2, 2, 3, 2), color: None, muro: MURO },
            EdicionMazmorra::Suelo { casillas: rect(0, 0, 1, 1), color: Some([9, 9, 9, 255]), muro: MURO },
            EdicionMazmorra::OcultarFuera(true),
        ];
        for e in &ediciones {
            let antes = mapa.clone();
            let c = resolver(&mapa, e).unwrap();
            let inv = inverso(&mapa, &c);
            aplicar(&mut mapa, &c);
            let mut vuelta = mapa.clone();
            aplicar(&mut vuelta, &inv);
            assert_eq!(vuelta.mazmorra, antes.mazmorra, "{e:?}");
        }
    }
}
