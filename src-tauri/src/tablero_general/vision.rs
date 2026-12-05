// src-tauri/src/tablero_general/vision.rs
//
// Qué ven los jugadores de un mapa con mazmorra (fase 2). Puro: ni Tauri ni disco, con tests.
//
//  * OBSERVADORES: las instancias puestas en el mapa, no ocultas, de fichas con algún dueño jugador. La visión es COMÚN:
//    lo que ve una ficha de un jugador lo ven todos los jugadores. Las fichas del host no ven nada.
//  * Claro = se ve hasta un muro; oscuro = solo dentro de la visión nocturna de la ficha (metros / `metros_casilla`) o si
//    lo ilumina una luz (que también la tapan los muros). Una puerta cerrada tapa; abierta, no.
//  * La línea de visión es un POLÍGONO: desde el punto de vista se lanzan rayos a cada esquina de los muros (y un poco a
//    cada lado), cada rayo avanza casilla a casilla por la rejilla hasta cruzar un borde con muro, y los puntos donde
//    paran, ordenados por ángulo, forman el polígono. Una casilla se ve si su centro cae dentro.
//  * Lo que los jugadores tienen A LA VISTA: lo que ven sus fichas y, fuera de la mazmorra, todo lo que no es oscuro
//    (fuera de la mazmorra solo se esconden las zonas oscuras que nadie observa).
//  * El suelo que se ve queda EXPLORADO (`Mazmorra.explorado`, se guarda): lo registra `partida::registrar` tras cada cambio
//    que pueda cambiar la visión (`afecta`), nunca al repetir el log. También lo que no es suelo pero toca un muro: así se
//    recuerda ese muro (un jugador solo recibe los muros que tocan algo visto, ver `vista_mazmorra`).
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::tablero_general::estado::{DeltaPartida, EstadoPartida};
use crate::tablero_general::mazmorra::{self, densa, de_densa, Borde, CambiosMazmorra, CapaDensa, Mazmorra};
use crate::tablero_general::modelos::{Coordenada, IdJugador, Instancia, Mapa};
use crate::tablero_general::tablero::{lados_instancia, rectangulo, Rejilla};

/// Una casilla `(x, y)`.
pub type Celda = (u16, u16);

/// Una ficha de jugador que mira: su punto de vista (centro del cuerpo, en casillas), su visión nocturna (en casillas),
/// las casillas que ocupa (las ve siempre) y de quién es.
#[derive(Clone, Debug, PartialEq)]
pub struct Observador {
    pub x: f64,
    pub y: f64,
    pub radio: f64,
    pub cuerpo: Vec<Celda>,
    pub jugadores: Vec<IdJugador>,
}

/// La visión de un mapa: lo que ven ahora las fichas de los jugadores y lo necesario para saber qué tienen a la vista.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisionMapa {
    pub rejilla: Option<Rejilla>,
    /// Las casillas que ven ahora las fichas de los jugadores (todas juntas).
    pub visibles: HashSet<Celda>,
    /// Las casillas de la mazmorra.
    pub suelo: HashSet<Celda>,
    /// Las casillas oscuras que ninguna luz ilumina.
    pub apagadas: HashSet<Celda>,
}

impl VisionMapa {
    /// ¿Tienen los jugadores esta casilla a la vista? Lo que ven sus fichas y, fuera de la mazmorra, lo que no está a oscuras.
    pub fn a_la_vista(&self, c: Celda) -> bool {
        self.visibles.contains(&c) || (!self.suelo.contains(&c) && !self.apagadas.contains(&c))
    }
}

// ------------------------------------------------------------------
// Observadores
// ------------------------------------------------------------------

/// Las casillas que ocupa una instancia puesta, recortadas al mapa.
pub fn cuerpo_de(inst: &Instancia, r: Rejilla) -> Vec<Celda> {
    let Coordenada::Casilla(c) = inst.coordenadas else { return vec![] };
    let (x0, y0, x1, y1) = rectangulo(c, lados_instancia(inst));
    let mut celdas = vec![];
    for y in y0.max(0)..=y1.min(i32::from(r.filas) - 1) {
        for x in x0.max(0)..=x1.min(i32::from(r.columnas) - 1) {
            celdas.push((x as u16, y as u16));
        }
    }
    celdas
}

/// Las fichas de jugador que miran en ese mapa.
pub fn observadores(mapa: &Mapa, instancias: &[Instancia]) -> Vec<Observador> {
    let r = Rejilla::de(mapa);
    let metros = mapa.mazmorra.as_ref().map_or(mazmorra::METROS_CASILLA_DEFECTO, |m| m.metros_casilla).max(0.01);
    instancias
        .iter()
        .filter(|i| i.id_mapa == Some(mapa.id) && !i.oculto && !i.base.propietarios.is_empty())
        .filter_map(|i| {
            let Coordenada::Casilla(c) = i.coordenadas else { return None };
            let (ancho, alto) = lados_instancia(i);
            let (x0, y0, _, _) = rectangulo(c, (ancho, alto));
            let cuerpo = cuerpo_de(i, r);
            if cuerpo.is_empty() {
                return None;
            }
            Some(Observador {
                x: f64::from(x0) + f64::from(ancho) / 2.0,
                y: f64::from(y0) + f64::from(alto) / 2.0,
                radio: f64::from(i.base.vision) / f64::from(metros),
                cuerpo,
                jugadores: i.base.propietarios.clone(),
            })
        })
        .collect()
}

// ------------------------------------------------------------------
// Rayos y polígono de visión
// ------------------------------------------------------------------

/// Los bordes que tapan la vista: los muros y las puertas cerradas.
pub fn bloqueos(m: &Mazmorra) -> HashSet<Borde> {
    m.muros.iter().filter(|w| w.puerta != Some(true)).map(|w| w.borde).collect()
}

const EPS: f64 = 1e-9;

/// Hasta dónde llega un rayo desde `(ox, oy)` en la dirección `(dx, dy)` antes de cruzar un borde que tapa o salir del
/// mapa: el punto donde para. Avanza casilla a casilla (DDA). Al pasar justo por una esquina de la rejilla para si los dos
/// caminos posibles (primero en x o primero en y) están tapados.
fn lanzar(r: Rejilla, tapa: &HashSet<Borde>, ox: f64, oy: f64, dx: f64, dy: f64) -> (f64, f64) {
    let (w, h) = (i32::from(r.columnas), i32::from(r.filas));
    let mut cx = (ox.floor() as i32).clamp(0, w - 1);
    let mut cy = (oy.floor() as i32).clamp(0, h - 1);
    let paso_x = if dx > 0.0 { 1 } else { -1 };
    let paso_y = if dy > 0.0 { 1 } else { -1 };
    let inf = f64::INFINITY;
    let t_dx = if dx.abs() < EPS { inf } else { 1.0 / dx.abs() };
    let t_dy = if dy.abs() < EPS { inf } else { 1.0 / dy.abs() };
    let mut t_x = if dx.abs() < EPS { inf } else if dx > 0.0 { (f64::from(cx + 1) - ox) / dx } else { (ox - f64::from(cx)) / -dx };
    let mut t_y = if dy.abs() < EPS { inf } else if dy > 0.0 { (f64::from(cy + 1) - oy) / dy } else { (oy - f64::from(cy)) / -dy };
    // Borde vertical en la línea x = lx, fila fy (o fuera del mapa: tapa); igual el horizontal
    let vertical = |lx: i32, fy: i32| lx <= 0 || lx >= w || fy < 0 || fy >= h || tapa.contains(&Borde { x: lx as u16, y: fy as u16, vertical: true });
    let horizontal = |fx: i32, ly: i32| ly <= 0 || ly >= h || fx < 0 || fx >= w || tapa.contains(&Borde { x: fx as u16, y: ly as u16, vertical: false });
    for _ in 0..(2 * (w + h) + 4) {
        let lx = if paso_x > 0 { cx + 1 } else { cx };
        let ly = if paso_y > 0 { cy + 1 } else { cy };
        if (t_x - t_y).abs() < EPS {
            // Justo por una esquina
            let por_x = vertical(lx, cy) || horizontal(cx + paso_x, ly);
            let por_y = horizontal(cx, ly) || vertical(lx, cy + paso_y);
            if por_x && por_y {
                return (ox + dx * t_x, oy + dy * t_x);
            }
            cx += paso_x;
            cy += paso_y;
            t_x += t_dx;
            t_y += t_dy;
        } else if t_x < t_y {
            if vertical(lx, cy) {
                return (ox + dx * t_x, oy + dy * t_x);
            }
            cx += paso_x;
            t_x += t_dx;
        } else {
            if horizontal(cx, ly) {
                return (ox + dx * t_y, oy + dy * t_y);
            }
            cy += paso_y;
            t_y += t_dy;
        }
    }
    (ox, oy)
}

/// Las esquinas de la rejilla donde termina o tuerce un muro (las de dentro de un muro recto no hacen falta) y las del mapa.
fn esquinas(r: Rejilla, tapa: &HashSet<Borde>) -> Vec<(i32, i32)> {
    // Por vértice: cuántos bordes horizontales y verticales llegan a él
    let mut llegan: HashMap<(i32, i32), (u8, u8)> = HashMap::new();
    for b in tapa {
        let (x, y) = (i32::from(b.x), i32::from(b.y));
        let extremos = if b.vertical { [(x, y), (x, y + 1)] } else { [(x, y), (x + 1, y)] };
        for v in extremos {
            let e = llegan.entry(v).or_default();
            if b.vertical {
                e.1 += 1;
            } else {
                e.0 += 1;
            }
        }
    }
    let (w, h) = (i32::from(r.columnas), i32::from(r.filas));
    let mut vertices: Vec<(i32, i32)> = llegan
        .into_iter()
        .filter(|&(_, (hz, vt))| !((hz == 2 && vt == 0) || (hz == 0 && vt == 2)))
        .map(|(v, _)| v)
        .collect();
    vertices.extend([(0, 0), (w, 0), (0, h), (w, h)]);
    vertices
}

/// El polígono de lo que se ve desde `(ox, oy)`: puntos ordenados por ángulo.
pub struct Poligono {
    ox: f64,
    oy: f64,
    puntos: Vec<(f64, f64, f64)>, // (ángulo, x, y)
}

pub fn poligono(r: Rejilla, tapa: &HashSet<Borde>, ox: f64, oy: f64) -> Poligono {
    const DESVIO: f64 = 1e-4;
    let mut puntos: Vec<(f64, f64, f64)> = vec![];
    for (vx, vy) in esquinas(r, tapa) {
        let a = (f64::from(vy) - oy).atan2(f64::from(vx) - ox);
        for ang in [a - DESVIO, a, a + DESVIO] {
            let (px, py) = lanzar(r, tapa, ox, oy, ang.cos(), ang.sin());
            puntos.push(((py - oy).atan2(px - ox), px, py));
        }
    }
    puntos.sort_by(|a, b| a.0.total_cmp(&b.0));
    Poligono { ox, oy, puntos }
}

impl Poligono {
    /// ¿Está el punto dentro? El polígono es estrellado desde su origen: se busca entre qué dos rayos cae y se compara con
    /// el segmento que los une.
    pub fn contiene(&self, x: f64, y: f64) -> bool {
        let n = self.puntos.len();
        if n < 2 {
            return false;
        }
        let (qx, qy) = (x - self.ox, y - self.oy);
        let d = (qx * qx + qy * qy).sqrt();
        if d < EPS {
            return true;
        }
        let a = qy.atan2(qx);
        let i = self.puntos.partition_point(|p| p.0 < a);
        let (p1, p2) = if i == 0 || i == n { (self.puntos[n - 1], self.puntos[0]) } else { (self.puntos[i - 1], self.puntos[i]) };
        // Intersección del rayo origen→q con el segmento p1–p2
        let (ux, uy) = (qx / d, qy / d);
        let (ax, ay) = (p1.1 - self.ox, p1.2 - self.oy);
        let (bx, by) = (p2.1 - self.ox, p2.2 - self.oy);
        let (ex, ey) = (bx - ax, by - ay);
        let den = ux * ey - uy * ex;
        let hasta = if den.abs() < 1e-12 {
            ((ax * ax + ay * ay).sqrt()).min((bx * bx + by * by).sqrt())
        } else {
            (ax * ey - ay * ex) / den
        };
        d <= hasta + 1e-6
    }
}

// ------------------------------------------------------------------
// Luz y visión
// ------------------------------------------------------------------

fn dentro_del_radio(ox: f64, oy: f64, (x, y): Celda, radio: f64) -> bool {
    let (cx, cy) = (f64::from(x) + 0.5 - ox, f64::from(y) + 0.5 - oy);
    cx * cx + cy * cy <= radio * radio + 1e-9
}

/// Las casillas oscuras que no ilumina ninguna luz.
fn apagadas(r: Rejilla, m: &Mazmorra, tapa: &HashSet<Borde>) -> HashSet<Celda> {
    let mut oscuras: HashSet<Celda> = mazmorra::casillas_de(&m.oscuro).filter(|&(x, y)| x < r.columnas && y < r.filas).collect();
    let metros = f64::from(m.metros_casilla.max(0.01));
    for l in &m.luces {
        if oscuras.is_empty() {
            break;
        }
        let (ox, oy) = (f64::from(l.x) + 0.5, f64::from(l.y) + 0.5);
        let radio = f64::from(l.radio) / metros;
        let pol = poligono(r, tapa, ox, oy);
        oscuras.retain(|&c| !(dentro_del_radio(ox, oy, c, radio) && pol.contiene(f64::from(c.0) + 0.5, f64::from(c.1) + 0.5)));
    }
    oscuras
}

/// Las casillas que ven esos observadores: su cuerpo, y las que caen en su polígono y están iluminadas o a su alcance nocturno.
fn ven(r: Rejilla, tapa: &HashSet<Borde>, apagadas: &HashSet<Celda>, observadores: &[Observador]) -> HashSet<Celda> {
    let mut visibles = HashSet::new();
    for o in observadores {
        visibles.extend(o.cuerpo.iter().copied());
        let pol = poligono(r, tapa, o.x + 1e-7, o.y + 1.3e-7);
        for y in 0..r.filas {
            for x in 0..r.columnas {
                let c = (x, y);
                if visibles.contains(&c) {
                    continue;
                }
                if apagadas.contains(&c) && !dentro_del_radio(o.x, o.y, c, o.radio) {
                    continue;
                }
                if pol.contiene(f64::from(x) + 0.5, f64::from(y) + 0.5) {
                    visibles.insert(c);
                }
            }
        }
    }
    visibles
}

/// La visión de un mapa con mazmorra (`None` sin mazmorra: ahí todo se ve como siempre).
pub fn calcular(mapa: &Mapa, instancias: &[Instancia]) -> Option<VisionMapa> {
    let m = mapa.mazmorra.as_ref()?;
    let r = Rejilla::de(mapa);
    let tapa = bloqueos(m);
    let apagadas = apagadas(r, m, &tapa);
    let visibles = ven(r, &tapa, &apagadas, &observadores(mapa, instancias));
    let suelo = mazmorra::casillas_de(&m.suelo).collect();
    Some(VisionMapa { rejilla: Some(r), visibles, suelo, apagadas })
}

/// ¿Ve `jugador` directamente esa puerta con SUS fichas (algún lado del borde)?
pub fn ve_puerta(mapa: &Mapa, instancias: &[Instancia], jugador: IdJugador, borde: Borde) -> bool {
    let Some(m) = mapa.mazmorra.as_ref() else { return false };
    let r = Rejilla::de(mapa);
    let suyos: Vec<Observador> = observadores(mapa, instancias).into_iter().filter(|o| o.jugadores.contains(&jugador)).collect();
    if suyos.is_empty() {
        return false;
    }
    // La propia puerta no tapa su vista (desde un lado se ve la puerta aunque esté cerrada)
    let mut tapa = bloqueos(m);
    for b in mazmorra::grupo_puerta(m, borde) {
        tapa.remove(&b);
    }
    let visibles = ven(r, &tapa, &apagadas(r, m, &tapa), &suyos);
    mazmorra::lados_de_borde(r, borde).into_iter().flatten().any(|c| visibles.contains(&c))
}

// ------------------------------------------------------------------
// En el estado
// ------------------------------------------------------------------

/// ¿Puede este delta cambiar lo que ven los jugadores? (Lo que solo descubre casillas, no.)
pub fn afecta(delta: &DeltaPartida) -> bool {
    use DeltaPartida as D;
    match delta {
        D::MazmorraCambiada { cambios, .. } => {
            let solo_explorar = CambiosMazmorra { explorado_poner: vec![], ..cambios.clone() };
            !solo_explorar.vacio()
        }
        D::InstanciaCreada(..)
        | D::InstanciaModificada(..)
        | D::InstanciaBorrada(..)
        | D::EntidadCambiada { .. }
        | D::EntidadModificada(..)
        | D::EntidadBorrada(..)
        | D::MapaCreado(..)
        | D::MapaModificado(..)
        | D::MapaBorrado(..)
        | D::ZonaEliminada(..)
        | D::PuertaAlternada { .. }
        | D::JugadorEliminado(..)
        | D::EnviadoAPapelera(..)
        | D::RestauradoDePapelera(..)
        | D::PapeleraVaciada => true,
        _ => false,
    }
}

/// Vuelve a calcular la visión de todos los mapas con mazmorra (al cargar una partida y tras los cambios que la afectan).
pub fn recalcular_todo(est: &mut EstadoPartida) {
    let vision: HashMap<u16, VisionMapa> =
        est.mapas.iter().filter_map(|m| calcular(m, &est.instancias_activas).map(|v| (m.id, v))).collect();
    est.vision = vision;
}

/// Los cuatro bordes de una casilla (arriba, abajo, izquierda, derecha).
fn bordes_de_celda((x, y): Celda) -> [Borde; 4] {
    [
        Borde { x, y, vertical: false },
        Borde { x, y: y + 1, vertical: false },
        Borde { x, y, vertical: true },
        Borde { x: x + 1, y, vertical: true },
    ]
}

/// Lo que acaban de descubrir los jugadores en cada mapa: lo visible que aún no estaba explorado y es suelo o toca un muro
/// (lo que no es suelo solo hace falta recordarlo por sus muros). (Para registrarlo.)
pub fn descubierto(est: &EstadoPartida) -> Vec<(u16, CambiosMazmorra)> {
    let mut nuevos = vec![];
    for mapa in &est.mapas {
        let (Some(m), Some(v)) = (mapa.mazmorra.as_ref(), est.vision.get(&mapa.id)) else { continue };
        let explorado = densa(&m.explorado);
        let muros: HashSet<Borde> = m.muros.iter().map(|w| w.borde).collect();
        let toca_muro = |c: Celda| bordes_de_celda(c).iter().any(|b| muros.contains(b));
        let celdas: CapaDensa = v
            .visibles
            .iter()
            .filter(|&&c| (v.suelo.contains(&c) || toca_muro(c)) && !explorado.contains_key(&(c.1, c.0)))
            .map(|&(x, y)| ((y, x), 1))
            .collect();
        if !celdas.is_empty() {
            nuevos.push((mapa.id, CambiosMazmorra { explorado_poner: de_densa(&celdas), ..Default::default() }));
        }
    }
    nuevos
}

/// La visión de ese mapa: la guardada en el estado o, si no la hay (p. ej. en los tests), calculada ahora.
pub fn de_mapa(est: &EstadoPartida, mapa: &Mapa) -> Option<VisionMapa> {
    mapa.mazmorra.as_ref()?;
    est.vision.get(&mapa.id).cloned().or_else(|| calcular(mapa, &est.instancias_activas))
}

// ------------------------------------------------------------------
// Lo que recibe un jugador
// ------------------------------------------------------------------

fn capa_de(celdas: impl Iterator<Item = Celda>) -> mazmorra::Capa {
    let d: CapaDensa = celdas.map(|(x, y)| ((y, x), 1)).collect();
    de_densa(&d)
}

/// La mazmorra tal como la recibe un jugador: el suelo descubierto (explorado, zona inicial o visible ahora), los muros que
/// tocan una casilla vista (explorada, zona inicial o visible ahora; así de una sala sin ver no sale ni el borde), la oscuridad
/// de lo que no es suelo y del suelo descubierto, qué se ve ahora (`visible`) y el suelo por
/// descubrir (`niebla`, que se pinta negro; no sale con `ocultar_fuera`). Nunca las luces ni la zona inicial como tal.
pub fn vista_mazmorra(m: &Mazmorra, v: &VisionMapa) -> Mazmorra {
    let r = v.rejilla.unwrap_or(Rejilla { columnas: 0, filas: 0 });
    let suelo = densa(&m.suelo);
    // Lo visto (suelo o no): explorado, zona inicial o visible ahora
    let visto: BTreeSet<Celda> = mazmorra::casillas_de(&m.explorado)
        .chain(mazmorra::casillas_de(&m.inicial))
        .chain(v.visibles.iter().copied())
        .collect();
    let descubierto: BTreeSet<Celda> = visto.iter().copied().filter(|&(x, y)| suelo.contains_key(&(y, x))).collect();
    let se_ve = |c: Celda| !suelo.contains_key(&(c.1, c.0)) || descubierto.contains(&c);
    let suelo_visto: CapaDensa = suelo.iter().filter(|(k, _)| descubierto.contains(&(k.1, k.0))).map(|(&k, &v)| (k, v)).collect();
    let muros = m
        .muros
        .iter()
        .filter(|w| mazmorra::lados_de_borde(r, w.borde).into_iter().flatten().any(|c| visto.contains(&c)))
        .cloned()
        .collect();
    let oscuro = capa_de(mazmorra::casillas_de(&m.oscuro).filter(|&c| se_ve(c)));
    let explorado = capa_de(
        mazmorra::casillas_de(&m.explorado)
            .chain(mazmorra::casillas_de(&m.inicial))
            .filter(|&(x, y)| suelo.contains_key(&(y, x)))
            .collect::<BTreeSet<_>>()
            .into_iter(),
    );
    let mut visibles: Vec<Celda> = v.visibles.iter().copied().collect();
    visibles.sort_unstable_by_key(|&(x, y)| (y, x));
    let niebla = if m.ocultar_fuera {
        vec![]
    } else {
        capa_de(suelo.keys().map(|&(y, x)| (x, y)).filter(|c| !descubierto.contains(c)))
    };
    Mazmorra {
        metros_casilla: m.metros_casilla,
        suelo: de_densa(&suelo_visto),
        oscuro,
        inicial: vec![],
        explorado,
        muros,
        luces: vec![],
        ocultar_fuera: m.ocultar_fuera,
        visible: capa_de(visibles.into_iter()),
        niebla,
    }
}

/// ¿Ven los jugadores esta instancia ajena? Sin mazmorra, sí; con ella, si alguna de sus casillas está a la vista.
pub fn instancia_a_la_vista(inst: &Instancia, v: Option<&VisionMapa>) -> bool {
    let Some(v) = v else { return true };
    let Some(r) = v.rejilla else { return true };
    let cuerpo = cuerpo_de(inst, r);
    cuerpo.is_empty() || cuerpo.into_iter().any(|c| v.a_la_vista(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablero_general::mazmorra::{Luz, Muro, Tramo};
    use crate::tablero_general::modelos::Casilla;

    const R: Rejilla = Rejilla { columnas: 10, filas: 8 };

    fn muro(x: u16, y: u16, vertical: bool) -> Muro {
        Muro { borde: Borde { x, y, vertical }, color: [0, 0, 0, 255], grosor: 3, automatico: false, puerta: None }
    }

    fn mapa_con(m: Mazmorra) -> Mapa {
        Mapa {
            id: 1, id_zona: 1, nombre: "1".into(), url_imagen_fondo: None, ancho: 500, alto: 400, rejilla: 50,
            color_opacidad: vec![255, 255, 255, 76], grosor: 1, orden: 0, compartido: true, batalla: None, mazmorra: Some(m),
        }
    }

    fn ficha(id: u16, x: u16, y: u16, vision: u16, propietarios: Vec<IdJugador>) -> Instancia {
        use crate::tablero_general::modelos::{Cuerpo, Entidad, TipoEntidad};
        Instancia {
            id_instancia: id,
            id_mapa: Some(1),
            base: Entidad {
                id,
                nombre: "F".into(),
                tipo: TipoEntidad::Jugador,
                parametros: vec![],
                variables: vec![],
                pasos_valor: vec![],
                cuerpo: Cuerpo::Pequenio,
                zona_id: 1,
                foto_url: None,
                miniatura_url: None,
                foto_encuadre: Default::default(),
                archivos_adjuntos: vec![],
                es_unico: false, vision, plantilla_id: None, actuales: vec![],
                propietarios,
            },
            valores_actuales: vec![],
            coordenadas: Coordenada::Casilla(Casilla { x, y }),
            activo: true,
            rotacion: 0,
            espejo: false,
            orden: 0,
            capa: 0,
            oculto: false,
            atenuada: false,
        }
    }

    fn todo(capa_x0: u16, capa_x1: u16, y0: u16, y1: u16) -> mazmorra::Capa {
        (y0..=y1).map(|y| Tramo { y, x0: capa_x0, x1: capa_x1, v: 1 }).collect()
    }

    #[test]
    fn sin_muros_se_ve_todo_lo_claro() {
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), ..Default::default() };
        let v = calcular(&mapa_con(m), &[ficha(1, 2, 2, 0, vec![1])]).unwrap();
        assert_eq!(v.visibles.len(), 80);
    }

    #[test]
    fn un_muro_tapa_lo_de_detras() {
        // Una pared vertical entera en x = 5: la ficha en (2, 3) no ve las columnas 5..9
        let muros = (0..8).map(|y| muro(5, y, true)).collect();
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), muros, ..Default::default() };
        let v = calcular(&mapa_con(m), &[ficha(1, 2, 3, 0, vec![1])]).unwrap();
        assert!(v.visibles.contains(&(4, 3)) && v.visibles.contains(&(0, 7)));
        assert!(!v.visibles.contains(&(5, 3)) && !v.visibles.contains(&(9, 0)));
    }

    #[test]
    fn una_puerta_abierta_deja_ver_y_una_cerrada_no() {
        let mut muros: Vec<Muro> = (0..8).map(|y| muro(5, y, true)).collect();
        muros[3].puerta = Some(false);
        let cerrada = Mazmorra { suelo: todo(0, 9, 0, 7), muros: muros.clone(), ..Default::default() };
        let v = calcular(&mapa_con(cerrada), &[ficha(1, 2, 3, 0, vec![1])]).unwrap();
        assert!(!v.visibles.contains(&(6, 3)));
        muros[3].puerta = Some(true);
        let abierta = Mazmorra { suelo: todo(0, 9, 0, 7), muros, ..Default::default() };
        let v = calcular(&mapa_con(abierta), &[ficha(1, 2, 3, 0, vec![1])]).unwrap();
        assert!(v.visibles.contains(&(6, 3)) && v.visibles.contains(&(9, 3)));
        assert!(!v.visibles.contains(&(9, 0)), "por la rendija no se ve todo");
    }

    #[test]
    fn una_esquina_no_deja_ver_detras() {
        // Habitación (0..4 × 0..3) con salida en su lado derecho por la fila 3 (pasillo hacia abajo a la derecha)
        let mut muros = vec![];
        for y in 0..3 {
            muros.push(muro(5, y, true)); // pared derecha de la habitación, filas 0..2
        }
        for x in 5..10 {
            muros.push(muro(x, 3, false)); // techo del pasillo que sale por la derecha (fila 3)
        }
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), muros, ..Default::default() };
        let v = calcular(&mapa_con(m), &[ficha(1, 1, 1, 0, vec![1])]).unwrap();
        assert!(!v.visibles.contains(&(7, 1)), "tras la pared");
        assert!(v.visibles.contains(&(5, 4)), "por la esquina se asoma");
    }

    #[test]
    fn a_oscuras_solo_hasta_la_vision_nocturna_y_con_luz() {
        let oscuro = todo(0, 9, 0, 7);
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), oscuro: oscuro.clone(), metros_casilla: 1.5, ..Default::default() };
        // Sin visión nocturna solo ve su casilla
        let v = calcular(&mapa_con(m.clone()), &[ficha(1, 2, 2, 0, vec![1])]).unwrap();
        assert_eq!(v.visibles, HashSet::from([(2, 2)]));
        // 3 m = 2 casillas
        let v = calcular(&mapa_con(m.clone()), &[ficha(1, 2, 2, 3, vec![1])]).unwrap();
        assert!(v.visibles.contains(&(4, 2)) && !v.visibles.contains(&(5, 2)));
        // Una luz en (8, 2) de 3 m ilumina lo suyo, y se ve desde lejos
        let con_luz = Mazmorra { luces: vec![Luz { x: 8, y: 2, radio: 3 }], ..m.clone() };
        let v = calcular(&mapa_con(con_luz), &[ficha(1, 2, 2, 0, vec![1])]).unwrap();
        assert!(v.visibles.contains(&(8, 2)) && v.visibles.contains(&(9, 3)));
        assert!(!v.visibles.contains(&(5, 2)));
        // Un muro tapa la luz: lo de detrás sigue apagado
        let muros = (0..8).map(|y| muro(7, y, true)).collect();
        let tapada = Mazmorra { luces: vec![Luz { x: 8, y: 2, radio: 3 }], muros, ..m };
        let v = calcular(&mapa_con(tapada), &[]).unwrap();
        assert!(v.apagadas.contains(&(6, 2)) && !v.apagadas.contains(&(8, 2)));
    }

    #[test]
    fn solo_ven_las_fichas_de_jugadores() {
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), ..Default::default() };
        let v = calcular(&mapa_con(m), &[ficha(1, 2, 2, 0, vec![])]).unwrap();
        assert!(v.visibles.is_empty());
    }

    #[test]
    fn la_vista_de_un_jugador_no_revela_lo_no_descubierto() {
        // Dos habitaciones separadas por una pared: la ficha ve la izquierda
        let muros: Vec<Muro> = (0..8).map(|y| muro(5, y, true)).collect();
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), muros, ..Default::default() };
        let mapa = mapa_con(m.clone());
        let v = calcular(&mapa, &[ficha(1, 2, 3, 0, vec![1])]).unwrap();
        let vista = vista_mazmorra(&m, &v);
        assert_eq!(mazmorra::contar(&vista.suelo), 40);
        assert_eq!(mazmorra::contar(&vista.niebla), 40);
        assert!(vista.muros.iter().all(|w| w.borde.x == 5), "la pared que la separa sí (toca lo visto)");
        // Con «negro fuera» no sale la niebla (no se revela la silueta)
        let negro = Mazmorra { ocultar_fuera: true, ..m };
        assert!(vista_mazmorra(&negro, &v).niebla.is_empty());
    }

    #[test]
    fn de_una_sala_sin_ver_no_sale_ni_el_borde() {
        // Sala A (x 0..2) con su contorno; sala B (x 6..8) aparte, con el suyo; en medio, fuera de la mazmorra, un muro suelto
        // en x = 4. La ficha está en A: ve A y su contorno, pero ni el contorno de B ni el muro suelto (A tapa lo de fuera).
        let contorno = |x0: u16, x1: u16| -> Vec<Muro> {
            let mut v = vec![];
            for y in 0..8 {
                v.push(muro(x0, y, true));
                v.push(muro(x1 + 1, y, true));
            }
            for x in x0..=x1 {
                v.push(muro(x, 0, false));
                v.push(muro(x, 8, false));
            }
            v
        };
        let mut muros = contorno(0, 2);
        muros.extend(contorno(6, 8));
        muros.push(muro(4, 3, true));
        let suelo = [todo(0, 2, 0, 7), todo(6, 8, 0, 7)].concat();
        let m = Mazmorra { suelo, muros, ..Default::default() };
        let mapa = mapa_con(m.clone());
        let v = calcular(&mapa, &[ficha(1, 1, 3, 0, vec![1])]).unwrap();
        let vista = vista_mazmorra(&m, &v);
        assert!(vista.muros.iter().all(|w| w.borde.x <= 3), "solo el contorno de A: {:?}", vista.muros.iter().map(|w| w.borde).collect::<Vec<_>>());
        assert_eq!(vista.muros.len(), 8 * 2 + 3 * 2);
        // Explorado el pasillo de fuera junto al muro suelto, ese muro se recuerda aunque ya no se vea
        let explorado = todo(3, 3, 3, 3);
        let vista = vista_mazmorra(&Mazmorra { explorado, ..m }, &v);
        assert!(vista.muros.iter().any(|w| w.borde == Borde { x: 4, y: 3, vertical: true }));
    }

    #[test]
    fn instancias_a_la_vista() {
        let muros: Vec<Muro> = (0..8).map(|y| muro(5, y, true)).collect();
        // Mazmorra a la derecha (x ≥ 5); a la izquierda, fuera: claro salvo una zona oscura en (0..1, 0..7)
        let m = Mazmorra { suelo: todo(5, 9, 0, 7), oscuro: todo(0, 1, 0, 7), muros, ..Default::default() };
        let mapa = mapa_con(m);
        let v = calcular(&mapa, &[]).unwrap();
        assert!(instancia_a_la_vista(&ficha(2, 3, 3, 0, vec![]), Some(&v)), "fuera y claro: se ve");
        assert!(!instancia_a_la_vista(&ficha(2, 0, 3, 0, vec![]), Some(&v)), "fuera y oscuro, sin nadie: no");
        assert!(!instancia_a_la_vista(&ficha(2, 7, 3, 0, vec![]), Some(&v)), "en la mazmorra sin ver: no");
        let v = calcular(&mapa, &[ficha(1, 6, 3, 0, vec![1])]).unwrap();
        assert!(instancia_a_la_vista(&ficha(2, 8, 3, 0, vec![]), Some(&v)), "la ve una ficha de jugador");
    }

    #[test]
    fn un_jugador_ve_la_puerta_que_tiene_delante() {
        let mut muros: Vec<Muro> = (0..8).map(|y| muro(5, y, true)).collect();
        muros[3].puerta = Some(false);
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), muros, ..Default::default() };
        let mapa = mapa_con(m);
        let puerta = Borde { x: 5, y: 3, vertical: true };
        assert!(ve_puerta(&mapa, &[ficha(1, 2, 3, 0, vec![1])], 1, puerta));
        assert!(!ve_puerta(&mapa, &[ficha(1, 2, 3, 0, vec![1])], 2, puerta), "otro jugador sin fichas ahí");
        // Desde detrás de otra pared, no
        let muros2: Vec<Muro> = (0..8).map(|y| muro(5, y, true)).chain((0..8).map(|y| muro(3, y, true))).map(|mut w| {
            if w.borde == puerta {
                w.puerta = Some(false);
            }
            w
        }).collect();
        let mapa2 = mapa_con(Mazmorra { suelo: todo(0, 9, 0, 7), muros: muros2, ..Default::default() });
        assert!(!ve_puerta(&mapa2, &[ficha(1, 1, 3, 0, vec![1])], 1, puerta));
    }
}
