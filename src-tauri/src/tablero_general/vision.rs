// src-tauri/src/tablero_general/vision.rs
//
// Qué ven los jugadores de un mapa con mazmorra (fase 2). Puro: ni Tauri ni disco, con tests.
//
//  * OBSERVADORES: las instancias puestas en el mapa, no ocultas, de fichas con algún dueño jugador. La visión es COMÚN:
//    lo que ve una ficha de un jugador lo ven todos los jugadores. Las fichas del host no ven nada.
//  * Claro = se ve hasta un muro; oscuro = solo dentro de la visión nocturna de la ficha (en metros = casillas) o si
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
    /// Las casillas que alguna ficha tendría en su línea de visión pero no ve por estar A OSCURAS (fuera de su visión
    /// nocturna y sin luz). Para la media luz del borde de lo que se ve (`vista_mazmorra`): el borde que corta un muro no la lleva.
    pub en_sombra: HashSet<Celda>,
    /// Las casillas que se ven EN PARTE (el borde del cono que dejan las esquinas), con el porcentaje visto (1..=99). Solo para
    /// el dibujo (`vista_mazmorra` → `Mazmorra.parcial`); lo que cuenta para el juego es `visibles` (el centro).
    pub parcial: HashMap<Celda, u8>,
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

/// Lo máximo de fuentes de luz de fichas que cuentan en un mapa (cada una es un polígono de visión más: no es para llenar el mapa de antorchas).
const MAX_LUCES_DE_FICHAS: usize = 50;

/// Las luces que emiten las fichas de ese mapa: centro de su cuerpo (el mismo punto de vista que un observador) y radio en casillas. Cuentan
/// las instancias PUESTAS con `luz > 0`, de jugadores o del host (la antorcha de un enemigo también ilumina), pero no las ocultas: a los
/// jugadores no debe llegarles nada de ellas, ni su luz.
pub fn luces_de_fichas(mapa: &Mapa, instancias: &[Instancia]) -> Vec<(f64, f64, f64)> {
    instancias
        .iter()
        .filter(|i| i.id_mapa == Some(mapa.id) && !i.oculto && i.luz > 0)
        .filter_map(|i| {
            let Coordenada::Casilla(c) = i.coordenadas else { return None };
            let (ancho, alto) = lados_instancia(i);
            let (x0, y0, _, _) = rectangulo(c, (ancho, alto));
            Some((f64::from(x0) + f64::from(ancho) / 2.0, f64::from(y0) + f64::from(alto) / 2.0, f64::from(i.luz)))
        })
        .take(MAX_LUCES_DE_FICHAS)
        .collect()
}

/// Las fichas de jugador que miran en ese mapa. Su alcance a oscuras es el mayor de su visión nocturna y de la luz que emiten.
pub fn observadores(mapa: &Mapa, instancias: &[Instancia]) -> Vec<Observador> {
    let r = Rejilla::de(mapa);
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
                radio: f64::from(i.base.vision.max(i.luz)),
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

/// Las casillas oscuras que no ilumina ninguna luz: las de la mazmorra y las que llevan las fichas (`luces_de_fichas`).
fn apagadas(r: Rejilla, m: &Mazmorra, tapa: &HashSet<Borde>, de_fichas: &[(f64, f64, f64)]) -> HashSet<Celda> {
    let mut oscuras: HashSet<Celda> = mazmorra::casillas_de(&m.oscuro).filter(|&(x, y)| x < r.columnas && y < r.filas).collect();
    let luces = m.luces.iter().map(|l| (f64::from(l.x) + 0.5, f64::from(l.y) + 0.5, f64::from(l.radio))).chain(de_fichas.iter().copied());
    for (ox, oy, radio) in luces {
        if oscuras.is_empty() {
            break;
        }
        let pol = poligono(r, tapa, ox, oy);
        oscuras.retain(|&c| !(dentro_del_radio(ox, oy, c, radio) && pol.contiene(f64::from(c.0) + 0.5, f64::from(c.1) + 0.5)));
    }
    oscuras
}

/// Lo que ven unos observadores.
#[derive(Default)]
struct Vistas {
    /// Las casillas cuyo CENTRO ven (y su cuerpo): lo que cuenta para el juego.
    visibles: HashSet<Celda>,
    /// Las que verían si no estuvieran a oscuras (el centro en su polígono, pero apagadas y fuera de su visión nocturna).
    en_sombra: HashSet<Celda>,
    /// Las que ven EN PARTE (el borde del cono que dejan las esquinas): porcentaje 1..=99, el mayor entre observadores. Solo
    /// para el dibujo; la que alguien ve entera no está.
    parcial: HashMap<Celda, u8>,
}

/// Lado de la rejilla de muestras con que se mide la parte vista de una casilla del borde del polígono (4 × 4 = 16 puntos).
const MUESTRAS: u16 = 4;

/// Las casillas que ven esos observadores (su cuerpo, y las que caen en su polígono y están iluminadas o a su alcance
/// nocturno), las que verían si no estuvieran a oscuras y la parte que ven de las del borde del cono.
///
/// La parte vista: se mira el polígono en las cuatro esquinas y el centro de cada casilla; si todo está dentro, se ve entera,
/// y si todo fuera, nada. Solo las mezcladas (el borde del polígono) se muestrean con 16 puntos.
fn ven(r: Rejilla, tapa: &HashSet<Borde>, apagadas: &HashSet<Celda>, observadores: &[Observador]) -> Vistas {
    let mut v = Vistas::default();
    let mut enteras: HashSet<Celda> = HashSet::new();
    let ancho_v = usize::from(r.columnas) + 1;
    for o in observadores {
        v.visibles.extend(o.cuerpo.iter().copied());
        enteras.extend(o.cuerpo.iter().copied());
        let pol = poligono(r, tapa, o.x + 1e-7, o.y + 1.3e-7);
        // El polígono en cada vértice de la rejilla (lo comparten las cuatro casillas que lo tocan)
        let mut vertices = vec![false; ancho_v * (usize::from(r.filas) + 1)];
        for y in 0..=r.filas {
            for x in 0..=r.columnas {
                vertices[usize::from(y) * ancho_v + usize::from(x)] = pol.contiene(f64::from(x), f64::from(y));
            }
        }
        let vertice = |x: u16, y: u16| vertices[usize::from(y) * ancho_v + usize::from(x)];
        for y in 0..r.filas {
            for x in 0..r.columnas {
                let c = (x, y);
                if enteras.contains(&c) {
                    continue;
                }
                let centro = pol.contiene(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let esquinas = [vertice(x, y), vertice(x + 1, y), vertice(x, y + 1), vertice(x + 1, y + 1)];
                if !centro && !esquinas.contains(&true) {
                    continue;
                }
                if apagadas.contains(&c) && !dentro_del_radio(o.x, o.y, c, o.radio) {
                    if centro {
                        v.en_sombra.insert(c);
                    }
                    continue;
                }
                let vistas = if centro && !esquinas.contains(&false) {
                    MUESTRAS * MUESTRAS
                } else {
                    let mut k = 0;
                    for j in 0..MUESTRAS {
                        for i in 0..MUESTRAS {
                            let px = f64::from(x) + (f64::from(i) + 0.5) / f64::from(MUESTRAS);
                            let py = f64::from(y) + (f64::from(j) + 0.5) / f64::from(MUESTRAS);
                            if pol.contiene(px, py) {
                                k += 1;
                            }
                        }
                    }
                    k
                };
                if centro {
                    v.visibles.insert(c);
                }
                if vistas == MUESTRAS * MUESTRAS {
                    enteras.insert(c);
                } else if vistas > 0 {
                    let pct = ((u32::from(vistas) * 100 + u32::from(MUESTRAS * MUESTRAS) / 2) / u32::from(MUESTRAS * MUESTRAS)).clamp(1, 99) as u8;
                    let e = v.parcial.entry(c).or_insert(0);
                    *e = (*e).max(pct);
                }
            }
        }
    }
    v.en_sombra.retain(|c| !v.visibles.contains(c));
    v.parcial.retain(|c, _| !enteras.contains(c));
    v
}

/// La visión de un mapa con mazmorra (`None` sin mazmorra: ahí todo se ve como siempre).
pub fn calcular(mapa: &Mapa, instancias: &[Instancia]) -> Option<VisionMapa> {
    let m = mapa.mazmorra.as_ref()?;
    let r = Rejilla::de(mapa);
    let tapa = bloqueos(m);
    let apagadas = apagadas(r, m, &tapa, &luces_de_fichas(mapa, instancias));
    let Vistas { visibles, en_sombra, parcial } = ven(r, &tapa, &apagadas, &observadores(mapa, instancias));
    let suelo = mazmorra::casillas_de(&m.suelo).collect();
    Some(VisionMapa { rejilla: Some(r), visibles, suelo, apagadas, en_sombra, parcial })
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
    let visibles = ven(r, &tapa, &apagadas(r, m, &tapa, &luces_de_fichas(mapa, instancias)), &suyos).visibles;
    mazmorra::lados_de_borde(r, borde).into_iter().flatten().any(|c| visibles.contains(&c))
}

// ------------------------------------------------------------------
// En el estado
// ------------------------------------------------------------------

/// ¿Puede este delta cambiar lo que ven los jugadores? (Lo que solo descubre casillas, no.)
/// Con «negro fuera» un JUGADOR solo pone sus fichas en lo descubierto: todo su cuerpo en suelo explorado, de la zona inicial o
/// visible ahora. Sin «negro fuera», sin mazmorra o sin casilla (fuera del tablero), vale cualquier sitio.
pub fn en_lo_descubierto(est: &EstadoPartida, inst: &Instancia) -> bool {
    let (Some(id_mapa), Coordenada::Casilla(_)) = (inst.id_mapa, inst.coordenadas) else { return true };
    let Some(mapa) = est.mapas.iter().find(|m| m.id == id_mapa) else { return true };
    let Some(m) = mapa.mazmorra.as_ref().filter(|m| m.ocultar_fuera) else { return true };
    let v = de_mapa(est, mapa);
    let (suelo, explorado, inicial) = (densa(&m.suelo), densa(&m.explorado), densa(&m.inicial));
    let cuerpo = cuerpo_de(inst, Rejilla::de(mapa));
    !cuerpo.is_empty()
        && cuerpo.iter().all(|&(x, y)| {
            let k = (y, x);
            suelo.contains_key(&k)
                && (explorado.contains_key(&k) || inicial.contains_key(&k) || v.as_ref().is_some_and(|v| v.visibles.contains(&(x, y))))
        })
}

/// Dónde está una instancia (para saber si se ha MOVIDO con un delta): mapa, casilla y lados del cuerpo (girar una ficha
/// cuadrada no la mueve).
pub type Sitio = (Option<u16>, Coordenada, (u16, u16));

fn sitio(i: &Instancia) -> Sitio {
    (i.id_mapa, i.coordenadas, lados_instancia(i))
}

pub fn sitio_de(est: &EstadoPartida, id_instancia: u16) -> Option<Sitio> {
    est.instancias_activas.iter().find(|i| i.id_instancia == id_instancia).map(sitio)
}

/// La instancia que un delta puede poner en otro sitio (la que llega o la que cambia).
pub fn instancia_que_cambia(delta: &DeltaPartida) -> Option<u16> {
    match delta {
        DeltaPartida::InstanciaCreada(i) | DeltaPartida::InstanciaModificada(i) => Some(i.id_instancia),
        _ => None,
    }
}

/// Las puertas CERRADAS que abre una instancia al ponerse a su lado: si tras el delta está en otro sitio que `antes` (llega,
/// cambia de casilla o de mapa, o gira y ocupa otras casillas), está puesta, no oculta, y un lado de su cuerpo es una puerta cerrada, esa puerta (entera)
/// se abre. Cualquier ficha, del host o de un jugador. Cada grupo una vez: `(mapa, bordes)`.
pub fn puertas_que_abre(est: &EstadoPartida, id_instancia: u16, antes: Option<Sitio>) -> Vec<(u16, Vec<Borde>)> {
    let Some(inst) = est.instancias_activas.iter().find(|i| i.id_instancia == id_instancia) else { return vec![] };
    if inst.oculto || antes == Some(sitio(inst)) {
        return vec![];
    }
    let (Some(id_mapa), Coordenada::Casilla(c)) = (inst.id_mapa, inst.coordenadas) else { return vec![] };
    let Some(m) = est.mapas.iter().find(|m| m.id == id_mapa).and_then(|m| m.mazmorra.as_ref()) else { return vec![] };
    let cerradas: HashSet<Borde> = m.muros.iter().filter(|w| w.puerta == Some(false)).map(|w| w.borde).collect();
    if cerradas.is_empty() {
        return vec![];
    }
    let (x0, y0, x1, y1) = rectangulo(c, lados_instancia(inst));
    let a_u16 = |v: i32| u16::try_from(v).ok();
    let mut lados = vec![];
    for x in x0..=x1 {
        lados.extend(a_u16(x).zip(a_u16(y0)).map(|(x, y)| Borde { x, y, vertical: false }));
        lados.extend(a_u16(x).zip(a_u16(y1 + 1)).map(|(x, y)| Borde { x, y, vertical: false }));
    }
    for y in y0..=y1 {
        lados.extend(a_u16(x0).zip(a_u16(y)).map(|(x, y)| Borde { x, y, vertical: true }));
        lados.extend(a_u16(x1 + 1).zip(a_u16(y)).map(|(x, y)| Borde { x, y, vertical: true }));
    }
    let mut vistos: HashSet<Borde> = HashSet::new();
    let mut grupos = vec![];
    for b in lados {
        if cerradas.contains(&b) && !vistos.contains(&b) {
            let grupo = mazmorra::grupo_puerta(m, b);
            vistos.extend(grupo.iter().copied());
            grupos.push((id_mapa, grupo));
        }
    }
    grupos
}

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
/// descubrir (`niebla`, que se pinta negro; no sale con `ocultar_fuera`) lo visible a media luz (`penumbra`) y lo que se ve en parte (`parcial`, con su porcentaje; su suelo y sus muros también
/// se mandan). Nunca las luces ni la zona inicial como tal.
pub fn vista_mazmorra(m: &Mazmorra, v: &VisionMapa) -> Mazmorra {
    let r = v.rejilla.unwrap_or(Rejilla { columnas: 0, filas: 0 });
    let suelo = densa(&m.suelo);
    // Lo visto (suelo o no): explorado, zona inicial o visible ahora
    let visto: BTreeSet<Celda> = mazmorra::casillas_de(&m.explorado)
        .chain(mazmorra::casillas_de(&m.inicial))
        .chain(v.visibles.iter().copied())
        .chain(v.parcial.keys().copied())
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
    // Media luz: lo visible que toca, sin muro ni puerta cerrada en medio, una casilla que no se ve por estar a oscuras y que no
    // se recuerda (el suelo explorado ya va atenuado). El borde que corta un muro (una sala vista por un pasillo estrecho) no.
    let tapa = bloqueos(m);
    let mut penumbra: Vec<Celda> = v
        .visibles
        .iter()
        .copied()
        .filter(|&c| {
            let [arriba, abajo, izq, der] = bordes_de_celda(c);
            let (x, y) = (i32::from(c.0), i32::from(c.1));
            [(x, y - 1, arriba), (x, y + 1, abajo), (x - 1, y, izq), (x + 1, y, der)].into_iter().any(|(vx, vy, b)| {
                let (Ok(vx), Ok(vy)) = (u16::try_from(vx), u16::try_from(vy)) else { return false };
                !tapa.contains(&b) && v.en_sombra.contains(&(vx, vy)) && !(suelo.contains_key(&(vy, vx)) && visto.contains(&(vx, vy)))
            })
        })
        .collect();
    penumbra.sort_unstable_by_key(|&(x, y)| (y, x));
    let parcial: CapaDensa = v.parcial.iter().map(|(&(x, y), &p)| ((y, x), u32::from(p))).collect();
    let niebla = if m.ocultar_fuera {
        vec![]
    } else {
        capa_de(suelo.keys().map(|&(y, x)| (x, y)).filter(|c| !descubierto.contains(c)))
    };
    Mazmorra {
        suelo: de_densa(&suelo_visto),
        oscuro,
        inicial: vec![],
        explorado,
        muros,
        luces: vec![],
        ocultar_fuera: m.ocultar_fuera,
        visible: capa_de(visibles.into_iter()),
        niebla,
        penumbra: capa_de(penumbra.into_iter()),
        parcial: de_densa(&parcial),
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

    fn muro(x: u16, y: u16, vertical: bool) -> Muro {
        Muro { borde: Borde { x, y, vertical }, color: [0, 0, 0, 255], grosor: 3, automatico: false, puerta: None, sobre_muro: false, atras: false }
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
                es_unico: false, vision, plantilla_id: None, actuales: vec![], luz: 0,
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
            atenuada: false, luz: 0,
        }
    }

    fn todo(capa_x0: u16, capa_x1: u16, y0: u16, y1: u16) -> mazmorra::Capa {
        (y0..=y1).map(|y| Tramo { y, x0: capa_x0, x1: capa_x1, v: 1 }).collect()
    }

    fn estado_con(m: Mazmorra, instancias: Vec<Instancia>) -> EstadoPartida {
        EstadoPartida { mapas: vec![mapa_con(m)], instancias_activas: instancias, ..Default::default() }
    }

    #[test]
    fn una_ficha_que_se_pone_al_lado_abre_la_puerta_entera() {
        // Pared en x = 5 con una puerta cerrada de dos bordes (y = 3 y 4)
        let mut muros: Vec<Muro> = (0..8).map(|y| muro(5, y, true)).collect();
        muros[3].puerta = Some(false);
        muros[4].puerta = Some(false);
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), muros, ..Default::default() };
        let est = estado_con(m, vec![ficha(1, 4, 3, 0, vec![])]);
        let puerta = vec![Borde { x: 5, y: 3, vertical: true }, Borde { x: 5, y: 4, vertical: true }];
        // Acaba de llegar (o venía de otra casilla): la abre, entera y una sola vez
        assert_eq!(puertas_que_abre(&est, 1, None), vec![(1, puerta.clone())]);
        let lejos = Some((Some(1), Coordenada::Casilla(Casilla { x: 1, y: 1 }), (1, 1)));
        assert_eq!(puertas_que_abre(&est, 1, lejos), vec![(1, puerta)]);
        // Si no se ha movido (p. ej. otro cambio de la instancia), no: así se puede volver a cerrar con ella al lado
        let quieta = Some((Some(1), Coordenada::Casilla(Casilla { x: 4, y: 3 }), (1, 1)));
        assert!(puertas_que_abre(&est, 1, quieta).is_empty());
        // En diagonal o lejos, no; oculta, tampoco
        assert!(puertas_que_abre(&estado_con(est.mapas[0].mazmorra.clone().unwrap(), vec![ficha(1, 4, 2, 0, vec![])]), 1, None).is_empty());
        let mut oculta = ficha(1, 4, 3, 0, vec![]);
        oculta.oculto = true;
        assert!(puertas_que_abre(&estado_con(est.mapas[0].mazmorra.clone().unwrap(), vec![oculta]), 1, None).is_empty());
    }

    #[test]
    fn con_negro_fuera_solo_se_pone_en_lo_descubierto() {
        // Suelo en x 0..5; la zona inicial es (0..1, 0); explorado (2, 0); el resto del suelo, sin descubrir
        let m = Mazmorra {
            suelo: todo(0, 5, 0, 7),
            inicial: todo(0, 1, 0, 0),
            explorado: todo(2, 2, 0, 0),
            ocultar_fuera: true,
            ..Default::default()
        };
        let est = estado_con(m.clone(), vec![]);
        assert!(en_lo_descubierto(&est, &ficha(1, 0, 0, 0, vec![1])), "zona inicial");
        assert!(en_lo_descubierto(&est, &ficha(1, 2, 0, 0, vec![1])), "explorado");
        assert!(!en_lo_descubierto(&est, &ficha(1, 4, 6, 0, vec![1])), "suelo sin descubrir");
        assert!(!en_lo_descubierto(&est, &ficha(1, 8, 0, 0, vec![1])), "fuera de la mazmorra");
        // Lo que ve ahora una ficha de un jugador también vale
        let est = estado_con(m.clone(), vec![ficha(2, 1, 0, 0, vec![1])]);
        assert!(en_lo_descubierto(&est, &ficha(1, 4, 6, 0, vec![1])), "sin muros, la ficha ve todo el suelo claro");
        // Sin «negro fuera», cualquier sitio
        let est = estado_con(Mazmorra { ocultar_fuera: false, ..m }, vec![]);
        assert!(en_lo_descubierto(&est, &ficha(1, 8, 0, 0, vec![1])));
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
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), oscuro: oscuro.clone(), ..Default::default() };
        // Sin visión nocturna solo ve su casilla
        let v = calcular(&mapa_con(m.clone()), &[ficha(1, 2, 2, 0, vec![1])]).unwrap();
        assert_eq!(v.visibles, HashSet::from([(2, 2)]));
        // 2 m = 2 casillas
        let v = calcular(&mapa_con(m.clone()), &[ficha(1, 2, 2, 2, vec![1])]).unwrap();
        assert!(v.visibles.contains(&(4, 2)) && !v.visibles.contains(&(5, 2)));
        // Una luz en (8, 2) de 2 m ilumina lo suyo, y se ve desde lejos
        let con_luz = Mazmorra { luces: vec![Luz { x: 8, y: 2, radio: 2 }], ..m.clone() };
        let v = calcular(&mapa_con(con_luz), &[ficha(1, 2, 2, 0, vec![1])]).unwrap();
        assert!(v.visibles.contains(&(8, 2)) && v.visibles.contains(&(9, 3)));
        assert!(!v.visibles.contains(&(5, 2)));
        // Un muro tapa la luz: lo de detrás sigue apagado
        let muros = (0..8).map(|y| muro(7, y, true)).collect();
        let tapada = Mazmorra { luces: vec![Luz { x: 8, y: 2, radio: 2 }], muros, ..m };
        let v = calcular(&mapa_con(tapada), &[]).unwrap();
        assert!(v.apagadas.contains(&(6, 2)) && !v.apagadas.contains(&(8, 2)));
    }

    #[test]
    fn la_luz_de_una_ficha_alcanza_lo_que_su_vision_no_y_se_aplica_el_mayor() {
        let m = Mazmorra { suelo: todo(0, 19, 0, 7), oscuro: todo(0, 19, 0, 7), ..Default::default() };
        let con = |vision: u16, luz: u16| {
            let mut f = ficha(1, 2, 2, vision, vec![1]);
            f.luz = luz;
            calcular(&mapa_con(m.clone()), &[f]).unwrap()
        };
        // Visión 2: llega a 4; con una luz de 6, hasta 8; con luz menor que la visión manda la visión
        assert!(con(2, 0).visibles.contains(&(4, 2)) && !con(2, 0).visibles.contains(&(5, 2)));
        assert!(con(2, 6).visibles.contains(&(8, 2)) && !con(2, 6).visibles.contains(&(9, 2)));
        assert!(con(2, 1).visibles.contains(&(4, 2)) && !con(2, 1).visibles.contains(&(5, 2)));
    }

    #[test]
    fn la_luz_de_una_ficha_ilumina_para_los_demas_pero_no_atraviesa_muros_ni_si_esta_oculta() {
        // Una sala oscura: el observador (jugador 1) está lejos, sin visión; otra ficha del host lleva una antorcha de 2 m
        let m = Mazmorra { suelo: todo(0, 9, 0, 7), oscuro: todo(0, 9, 0, 7), ..Default::default() };
        let observador = ficha(1, 1, 1, 0, vec![1]);
        let mut antorcha = ficha(2, 5, 1, 0, vec![]);
        antorcha.luz = 2;
        let v = calcular(&mapa_con(m.clone()), &[observador.clone(), antorcha.clone()]).unwrap();
        assert!(v.visibles.contains(&(5, 1)) && v.visibles.contains(&(6, 1)), "lo ve iluminado desde lejos");
        assert!(!v.visibles.contains(&(8, 1)), "más allá de su luz, a oscuras");
        // Oculta, o sin colocar: no ilumina
        let mut oculta = antorcha.clone();
        oculta.oculto = true;
        assert!(!calcular(&mapa_con(m.clone()), &[observador.clone(), oculta]).unwrap().visibles.contains(&(6, 1)));
        let mut sin_colocar = antorcha.clone();
        sin_colocar.coordenadas = Coordenada::NoPuesto;
        assert!(!calcular(&mapa_con(m.clone()), &[observador.clone(), sin_colocar]).unwrap().visibles.contains(&(6, 1)));
        // Un muro entre la antorcha y el observador tapa la luz (y la vista)
        let muros = (0..8).map(|y| muro(3, y, true)).collect();
        let con_muro = Mazmorra { muros, ..m };
        let v = calcular(&mapa_con(con_muro), &[observador, antorcha]).unwrap();
        assert!(v.apagadas.contains(&(2, 1)) && !v.apagadas.contains(&(5, 1)));
        assert!(!v.visibles.contains(&(5, 1)));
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

#[cfg(test)]
mod tests_penumbra {
    use super::*;
    use crate::tablero_general::mazmorra::{Luz, Muro, Tramo};

    /// Sala grande con una luz, un pasillo de 1 hacia abajo hasta la sala de la ficha y otro hacia arriba (puerta abierta).
    fn salas() -> (Mazmorra, HashSet<Celda>) {
        let mut suelo: HashSet<Celda> = HashSet::new();
        for y in 6..13 {
            for x in 4..12 {
                suelo.insert((x, y));
            }
        }
        for y in 14..17 {
            for x in 6..9 {
                suelo.insert((x, y));
            }
        }
        for y in 2..5 {
            for x in 6..9 {
                suelo.insert((x, y));
            }
        }
        suelo.insert((7, 13));
        suelo.insert((7, 5));
        let mut bordes = vec![];
        for &(x, y) in &suelo {
            if y == 0 || !suelo.contains(&(x, y - 1)) {
                bordes.push(Borde { x, y, vertical: false });
            }
            if !suelo.contains(&(x, y + 1)) {
                bordes.push(Borde { x, y: y + 1, vertical: false });
            }
            if x == 0 || !suelo.contains(&(x - 1, y)) {
                bordes.push(Borde { x, y, vertical: true });
            }
            if !suelo.contains(&(x + 1, y)) {
                bordes.push(Borde { x: x + 1, y, vertical: true });
            }
        }
        let puerta = Borde { x: 7, y: 6, vertical: false };
        let muros: Vec<Muro> = bordes
            .into_iter()
            .map(|b| Muro { borde: b, color: [0, 0, 0, 255], grosor: 3, automatico: true, puerta: (b == puerta).then_some(true), sobre_muro: false, atras: false })
            .collect();
        let capa: Vec<Tramo> = suelo.iter().map(|&(x, y)| Tramo { y, x0: x, x1: x, v: 1 }).collect();
        let m = Mazmorra { suelo: capa.clone(), oscuro: capa, muros, luces: vec![Luz { x: 7, y: 9, radio: 6 }], ..Default::default() };
        (m, suelo)
    }

    fn vision_de(m: &Mazmorra, radio: f64) -> VisionMapa {
        let r = Rejilla { columnas: 20, filas: 20 };
        let tapa = bloqueos(m);
        let apagadas = apagadas(r, m, &tapa, &[]);
        let obs = vec![Observador { x: 7.5, y: 15.5, radio, cuerpo: vec![(7, 15)], jugadores: vec![1] }];
        let Vistas { visibles, en_sombra, parcial } = ven(r, &tapa, &apagadas, &obs);
        let suelo = mazmorra::casillas_de(&m.suelo).collect();
        VisionMapa { rejilla: Some(r), visibles, suelo, apagadas, en_sombra, parcial }
    }

    #[test]
    fn lo_que_tapa_un_muro_no_deja_a_media_luz_lo_que_se_ve() {
        // Por el pasillo estrecho solo se ve la columna del centro de la sala iluminada: no lleva media luz
        let (m, _) = salas();
        let v = vision_de(&m, 1.0);
        for y in [4, 5, 11, 12, 13] {
            assert!(v.visibles.contains(&(7, y)), "la casilla (7, {y}) se ve");
        }
        let vista = vista_mazmorra(&m, &v);
        let penumbra: Vec<Celda> = mazmorra::casillas_de(&vista.penumbra).collect();
        for y in [4, 5, 6, 7, 8, 9, 10, 11, 12, 13] {
            assert!(!penumbra.contains(&(7, y)), "(7, {y}) a media luz: {penumbra:?}");
        }
        // Lo que sí corta la oscuridad (la fila de arriba, fuera del radio de la luz) sí la lleva
        assert!(penumbra.contains(&(7, 3)));
    }

    #[test]
    fn el_borde_de_la_oscuridad_si_va_a_media_luz() {
        // Sin la luz, la ficha ve 2 casillas: la última que ve (pasillo) toca una a oscuras que tendría a la vista
        let (mut m, _) = salas();
        m.luces.clear();
        let v = vision_de(&m, 2.0);
        assert!(v.visibles.contains(&(7, 13)) && !v.visibles.contains(&(7, 12)));
        assert!(v.en_sombra.contains(&(7, 12)));
        let vista = vista_mazmorra(&m, &v);
        let penumbra: Vec<Celda> = mazmorra::casillas_de(&vista.penumbra).collect();
        assert!(penumbra.contains(&(7, 13)), "{penumbra:?}");
    }

    #[test]
    fn el_borde_del_cono_se_ve_en_parte() {
        // Desde la sala de abajo, por el pasillo de 1, el cono se abre en la sala grande: sus bordes cruzan casillas
        let (m, _) = salas();
        let v = vision_de(&m, 1.0);
        assert!(!v.parcial.is_empty());
        assert!(v.parcial.values().all(|&p| (1..=99).contains(&p)));
        // La columna del centro se ve entera; lo de detrás de un muro, nada
        for y in 6..=13 {
            assert!(!v.parcial.contains_key(&(7, y)), "(7, {y}) se ve entera");
        }
        assert!(!v.parcial.contains_key(&(4, 12)) && !v.visibles.contains(&(4, 12)));
        // Alguna casilla con el centro fuera se ve en parte (no cuenta para el juego, solo para el dibujo)
        assert!(v.parcial.keys().any(|c| !v.visibles.contains(c)));
        // Se manda su suelo y no va en la niebla
        let vista = vista_mazmorra(&m, &v);
        let suelo: HashSet<Celda> = mazmorra::casillas_de(&vista.suelo).collect();
        let niebla: HashSet<Celda> = mazmorra::casillas_de(&vista.niebla).collect();
        let parcial: HashMap<Celda, u32> = vista.parcial.iter().flat_map(|t| (t.x0..=t.x1).map(move |x| ((x, t.y), t.v))).collect();
        assert_eq!(parcial.len(), v.parcial.len());
        for (c, p) in &parcial {
            assert_eq!(u32::from(v.parcial[c]), *p);
            assert!(suelo.contains(c) && !niebla.contains(c));
        }
    }
}
