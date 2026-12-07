// src/lib/modoCreador.svelte.ts
//
// El MODO CREADOR (el lápiz de la barra de la rejilla, solo el host): herramientas tipo Paint para dibujar la mazmorra del mapa
// abierto (ver $lib/mazmorra y src-tauri/src/tablero_general/mazmorra.rs).
//  * Suelo, Oscuridad, Zona inicial: el botón izquierdo pinta las casillas por las que pasa, el derecho las quita.
//  * Muros, Puertas: lo mismo con el borde más cercano al puntero.
//  * Luz: pone (izquierdo) o quita (derecho) una fuente de luz en la casilla.
//  * Decorado: imágenes libres del banco de decoraciones (`$lib/decoraciones.svelte`): se ponen arrastrándolas del banco o con una
//    «armada» y clic; clic elige (Ctrl suma), arrastrar mueve, las asas de la elegida cambian su tamaño y su giro.
//  * Selección: clic en un muro, una luz o una casilla de suelo (Ctrl suma); arrastrar, un recuadro. Lo elegido cambia de estilo
//    desde el panel de parámetros de la herramienta (como el formato de un texto en Word) y Supr lo borra. La selección se queda
//    tras cada cambio, para hacer uno detrás de otro.
// Con Ctrl, arrastrar hace un RECTÁNGULO: lo rellena o lo vacía (con muros: el contorno, o quita todos los de dentro).
// Lo que se pinta se ve al momento (el trazo); al soltar se manda UNA edición a Rust, que la valida y la resuelve. Igual con los
// controles de estilo: mientras se arrastra uno (`previsualizar`) el cambio se ve en `vistaPrevia`, solo en pantalla, y al soltarlo
// (`cambiarX`) va a Rust.
// Los muros no tienen transparencia: la opacidad es solo del suelo.
import { vistaJugador } from "$lib/vistaJugador.svelte";
import { decoraciones, type Decoracion } from "$lib/decoraciones.svelte";
import { partida, type Casilla } from "$lib/partida.svelte";
import { casillaEn, casillaMasCercana, pasosEntre, type RejillaTablero } from "$lib/tablero";
import {
  bordeMasCercano,
  bordeValido,
  candadoDeClic,
  bordesDentro,
  ladoAtras,
  lineaRectaBordes,
  lineaRectaCasillas,
  capaDeCasillas,
  casillasDe,
  casillasDeCapa,
  claveBorde,
  claveCasilla,
  conEstilo,
  densa,
  estiloComun,
  type EstiloComun,
  haySeleccion,
  partesSeleccion,
  perimetro,
  rangoDeMovimiento,
  rgba,
  rgbDeHex,
  seleccionMovida,
  seleccionVacia,
  soloTipo,
  TOLERANCIA_BORDE,
  type Borde,
  type CambioEstilo,
  type EdicionMazmorra,
  type EstiloMuro,
  type Mazmorra,
  type SeleccionMazmorra,
  type TipoEstilo,
  asaDeGiro,
  conDecorados,
  copiadoVacio,
  copiarSeleccion,
  desplazamientoParaPegar,
  seleccionDePegado,
  type ContenidoCopiado,
  decoradoEnPunto,
  decoradosEnRectangulo,
  decoradosMovidos,
  escalarDecorado,
  esquinasDecorado,
  escalarLadoDecorado,
  ladosDecorado,
  estiloDecorados,
  girarDecorado,
  MAX_LADO_DECORADO,
  MIN_LADO_DECORADO,
  normalizarGiro,
  tamanoInicialDecorado,
  type Decorado
} from "$lib/mazmorra";

export type Herramienta = "seleccion" | "suelo" | "muros" | "puertas" | "oscuridad" | "luz" | "inicial" | "decorado";

/** Botones de la barra que no son una herramienta (no se «eligen»: hacen algo al pulsarlos). Salen antes que las herramientas. */
export const ACCIONES: { id: "deshacer" | "rehacer"; nombre: string; ayuda: string; rutas: string[]; ejecutar: () => void }[] = [
  {
    id: "deshacer",
    nombre: "Deshacer",
    ayuda: "\nCtrl + Z",
    rutas: ["M9 14 L4 9 L9 4", "M4 9 H14 A6 6 0 0 1 14 21 H9"],
    ejecutar: () => void modoCreador.deshacer()
  },
  {
    id: "rehacer",
    nombre: "Rehacer",
    ayuda: "\nCtrl + Mayús + Z",
    rutas: ["M15 14 L20 9 L15 4", "M20 9 H10 A6 6 0 0 0 10 21 H15"],
    ejecutar: () => void modoCreador.rehacer()
  }
];

export const HERRAMIENTAS: { id: Herramienta; icono: string; nombre: string; ayuda: string }[] = [
  { id: "seleccion", icono: "⬚", nombre: "Selección", ayuda: "\nClic izq: seleccionar el área (con un decorado elegido, sus asas cambian el tamaño y el giro).\nClic der: arrastrar lo seleccionado\nSuprimir: Borra lo seleccionado\nCtrl + C / Ctrl + V: copiar y pegar lo seleccionado (se pega bajo el puntero)" },
  { id: "suelo", icono: "▦", nombre: "Suelo", ayuda: "\nClic izq: Crear casillas pertenecientes a la mazmorra\nClic der: quita las áreas sobre las que pulses\nCtrl + clic izq-der: Se aplica en un área rectangular la acción\nShift + clic izq-der: Se aplica en una línea la acción" },
  { id: "muros", icono: "▌", nombre: "Muros", ayuda: "\nClic izq: poner un muro\nClic der: quitar un muro\nCtrl + clic izq-der: Se aplica en un área rectangular la acción\nShift + clic izq-der: Se aplica en una línea la acción" },
  { id: "puertas", icono: "🚪", nombre: "Puertas", ayuda: "\nClic izq: crea una puerta (varias seguidas son una sola)\nClic izq sobre una puerta ya creada: pone candado\nClic der: las borra o lo deja como un muro" },
  { id: "oscuridad", icono: "◐", nombre: "Oscuridad", ayuda: "\nClic izq: Crea zonas oscuras, solo visible con luz o visión nocturna\nClic der: Quita una zona oscura\nCtrl + clic izq-der: Se aplica en un área rectangular la acción\nShift + clic izq-der: Se aplica en una línea la acción" },
  { id: "luz", icono: "☀", nombre: "Luz", ayuda: "\nClic izq: Pone una fuente de luz (en zonas clara no hace nada)\nClic der: Quita una fuente de luz" },
  { id: "inicial", icono: "⇥", nombre: "Zona inicial", ayuda: "\nClic Izq: Crea casillas que los jugadores ven desde el principio\nClick der: las quita\nCtrl + clic izq-der: Se aplica en un área rectangular la acción\nShift + clic izq-der: Se aplica en una línea la acción" },
  { id: "decorado", icono: "❦", nombre: "Decorado", ayuda: "\nArrastra una imagen del banco (a la derecha) al mapa, o elígela y haz clic en el mapa\nClic izq: elegir un decorado (Ctrl suma) y arrastrarlo para moverlo\nEsquinas y lados: tamaño (Mayús: mantener la proporción)\nAsa de arriba: girar (Mayús: de 15 en 15°)\nSuprimir: borrar lo elegido · Esc: soltar\nCtrl + C / Ctrl + V: copiar y pegar lo elegido (se pega bajo el puntero)" }
];

/** Herramientas que trabajan con casillas (pintar arrastrando). */
const DE_CASILLAS: Herramienta[] = ["suelo", "oscuridad", "inicial"];
/** Herramientas que trabajan con bordes. */
const DE_BORDES: Herramienta[] = ["muros", "puertas"];
/** Cada cuánto (en casillas) se mira el borde más cercano al arrastrar muros: no se salta ninguno aunque el ratón vaya deprisa. */
const PASO_MUESTREO = 0.2;

type Punto = { x: number; y: number };
/** Pasa un punto de la pantalla a px del mapa (y su rejilla), o `null` si no cae en el tablero. */
type AMapa = (clienteX: number, clienteY: number) => { p: Punto; r: RejillaTablero } | null;

/** Lo que se está pintando ahora (hasta que se suelta y Rust responde). */
interface Trazo {
  herramienta: Herramienta;
  boton: 0 | 2;
  /** Ctrl al empezar: rectángulo (en Selección, siempre que se arrastra). */
  rect: boolean;
  /** Mayús al empezar: línea recta desde donde se pulsó hasta el puntero (solo casillas y bordes). */
  recta: boolean;
  desde: Casilla;
  hasta: Casilla;
  casillas: Map<string, [number, number]>;
  bordes: Map<string, Borde>;
  /** Claves de los bordes (con Puertas) que el ratón tenía por arriba / la izquierda al añadirlos: su hoja va de ese lado. */
  atras: Set<string>;
  ultimoPunto: Punto;
  ultimaCasilla: Casilla | null;
  inicio: Punto;
  /** Selección con Ctrl: se suma a la anterior. */
  sumar: boolean;
  /** Ya se soltó y se espera a Rust (se sigue viendo hasta que llega el mapa nuevo). */
  enviando: boolean;
  /** Clic derecho sobre lo seleccionado: se arrastra la selección `dx`, `dy` casillas. */
  mover?: { dx: number; dy: number };
}

/** Lo que el tablero dibuja del trazo. */
export interface VistaTrazo {
  borrar: boolean;
  casillas: [number, number][];
  bordes: Borde[];
  rect: { desde: Casilla; hasta: Casilla } | null;
  /** Con la herramienta Puertas: los bordes se dibujan desplazados como la hoja de una puerta (del lado del ratón, `atras` = arriba / izquierda). */
  puertas?: { grosor: number; atras: Set<string> };
  /** Luces que se están moviendo (sitio nuevo). */
  luces?: [number, number][];
}

/** Lo que enseñan los controles de estilo: `null` = varios valores distintos; `false` en `ver` = ese control no se enseña. */
export interface Controles {
  color: string | null;
  opacidad: number | null;
  grosor: number | null;
  radio: number | null;
  ver: { color: boolean; opacidad: boolean; grosor: boolean; radio: boolean };
}

/** Una sección del panel de una selección: un tipo de cosa elegida con lo que tienen en común (`null` = varios valores). */
export interface SeccionEstilo extends EstiloComun {
  tipo: TipoEstilo | "oscuridad" | "decorados";
  titulo: string;
  cantidad: number;
  ver: { color: boolean; opacidad: boolean; grosor: boolean; radio: boolean };
}

/** Las capas que se pueden esconder en el modo creador (fuera de él se dibuja todo). */
export type CapaVisible = "suelo" | "muros" | "oscuridad" | "inicial" | "luces" | "decorados";

export const CAPAS_VISIBLES: { id: CapaVisible; nombre: string }[] = [
  { id: "oscuridad", nombre: "Oscuridad" },
  { id: "decorados", nombre: "Decorados" },
  { id: "inicial", nombre: "Zona inicial" },
  { id: "luces", nombre: "Luces" },
  { id: "muros", nombre: "Muros" },
  { id: "suelo", nombre: "Suelo" }
];

class ModoCreador {
  activo = $state(false);
  herramienta = $state<Herramienta>("suelo");
  estiloSuelo = $state({ color: "#6b5b45", opacidad: 1 });
  estiloMuro = $state({ color: "#1c1917", grosor: 4 });
  /** Las puertas tienen su propio color (azul al principio), independiente del de los muros. */
  estiloPuerta = $state({ color: "#0ea5e9", grosor: 4 });
  /** Radio (m) de las luces nuevas. */
  radioLuz = $state(9);
  /** Capas que se ven en el modo creador. */
  ver = $state<Record<CapaVisible, boolean>>({ suelo: true, muros: true, oscuridad: true, inicial: true, luces: true, decorados: true });
  /** Zoom del tablero (lo pone `Tablero.svelte`): las asas de los decorados miden lo mismo en pantalla a cualquier zoom. */
  zoom = $state(1);
  /** Al cambiar el tamaño de un decorado (con el panel o con las asas), el otro lado lo acompaña. Mayús lo hace solo mientras se arrastra. */
  proporcionFija = $state(false);
  /** Lo que se está haciendo con los decorados elegidos (mover, cambiar el tamaño, girar) hasta soltar. */
  #gesto: GestoDecorado | null = null;
  seleccion = $state.raw<SeleccionMazmorra>(seleccionVacia());
  /** La mazmorra con el cambio de estilo que se está arrastrando, solo en pantalla (`null` = ninguno). */
  vistaPrevia = $state.raw<Mazmorra | null>(null);
  /** Sube cada vez que cambia el trazo (el tablero se repinta). */
  version = $state(0);
  #trazo: Trazo | null = null;
  /** Lo registra `Tablero.svelte`: pasa un punto de la pantalla a px del mapa (y su rejilla), o `null` si no cae en el tablero. */
  #aMapa: AMapa | null = null;

  registrarTablero(aMapa: AMapa | null) {
    this.#aMapa = aMapa;
  }

  /** Una decoración del banco soltada en ese punto de la pantalla: si cae en el tablero, se pone ahí. */
  async soltarDecoracionEn(dec: Decoracion, clienteX: number, clienteY: number): Promise<boolean> {
    if (!this.activo || !partida.mapaActual) return false;
    const destino = this.#aMapa?.(clienteX, clienteY);
    if (!destino) return false;
    if (this.herramienta !== "decorado") this.elegir("decorado");
    await this.ponerDecoracion(dec, destino.p, destino.r);
    return true;
  }

  /** La mazmorra del mapa abierto tal como está en Rust. */
  get guardada(): Mazmorra | null {
    return partida.mapaActual?.mazmorra ?? null;
  }

  /** La que se ve: la guardada o, mientras se arrastra un control de estilo, la vista previa. */
  get mazmorra(): Mazmorra | null {
    return this.vistaPrevia ?? this.guardada;
  }

  get pintando(): boolean {
    return (!!this.#trazo && !this.#trazo.enviando) || (!!this.#gesto && !this.#gesto.enviando);
  }

  alternar() {
    if (this.activo) this.apagar();
    else {
      // Dibujar la mazmorra no es compatible con ver lo que ven los jugadores: la vista jugador se quita
      vistaJugador.apagar();
      this.activo = true;
    }
  }

  apagar() {
    this.activo = false;
    this.cancelar();
    this.vaciarSeleccion();
  }

  elegir(h: Herramienta) {
    this.herramienta = h;
    this.cancelar();
    if (h !== "seleccion") this.vaciarSeleccion();
    if (h !== "decorado") decoraciones.armada = null;
  }

  vaciarSeleccion() {
    if (haySeleccion(this.seleccion)) this.seleccion = seleccionVacia();
    this.vistaPrevia = null;
  }

  cancelar() {
    if (this.#trazo && !this.#trazo.enviando) {
      this.#trazo = null;
      this.version++;
    }
    if (this.#gesto && !this.#gesto.enviando) {
      this.#gesto = null;
      this.vistaPrevia = null;
      this.version++;
    }
  }

  /** El estilo de los muros nuevos: siempre opacos. */
  get estiloDeMuro(): EstiloMuro {
    return { color: rgba(this.estiloMuro.color, 1), grosor: this.estiloMuro.grosor };
  }

  // ------------------------------------------------------------------
  // Ratón (lo llama el tablero con puntos en px del mapa)
  // ------------------------------------------------------------------

  /** Botón pulsado sobre el tablero. `true` si lo usa el modo creador (el tablero captura el puntero). */
  presionar(p: Punto, r: RejillaTablero, boton: number, ctrl: boolean, mayus = false): boolean {
    if (!this.activo || (boton !== 0 && boton !== 2) || this.#trazo || this.#gesto) return false;
    const h = this.herramienta;
    if (h === "decorado") return this.#presionarDecorado(p, r, boton, ctrl);
    // Con Selección, las asas del decorado elegido también valen
    if (h === "seleccion" && boton === 0 && !ctrl && this.#empezarEnAsa(p, r)) return true;
    if (h === "seleccion" && boton === 2) {
      // Clic derecho sobre algo seleccionado: se arrastra la selección
      if (!this.#sobreLoSeleccionado(p, r)) return false;
      const c = casillaMasCercana(r, p.x, p.y);
      this.#trazo = {
        herramienta: h, boton: 2, rect: false, recta: false, desde: c, hasta: c, casillas: new Map(), bordes: new Map(), atras: new Set(),
        ultimoPunto: p, ultimaCasilla: null, inicio: p, sumar: false, enviando: false, mover: { dx: 0, dy: 0 }
      };
      this.version++;
      return true;
    }
    const desde = casillaMasCercana(r, p.x, p.y);
    const rect = h === "seleccion" || (ctrl && h !== "luz");
    const t: Trazo = {
      herramienta: h,
      boton,
      rect,
      recta: mayus && !rect && h !== "luz",
      desde,
      hasta: desde,
      casillas: new Map(),
      bordes: new Map(),
      atras: new Set(),
      ultimoPunto: p,
      ultimaCasilla: null,
      inicio: p,
      sumar: ctrl,
      enviando: false
    };
    if (!t.rect) {
      if (DE_CASILLAS.includes(h) || h === "luz") {
        const c = casillaEn(r, p.x, p.y);
        if (c) t.casillas.set(claveCasilla(c.x, c.y), [c.x, c.y]);
        t.ultimaCasilla = c;
      } else if (DE_BORDES.includes(h)) {
        // El primer clic vale aunque no se esté justo encima de la línea
        const b = bordeMasCercano(r, p.x, p.y);
        if (b) this.#anadirBorde(t, b.borde, p, r);
      }
    }
    this.#trazo = t;
    this.version++;
    return true;
  }

  /** Añade un borde al trazo y apunta de qué lado de su línea estaba el ratón (la hoja de la puerta sobresale de ese lado). */
  #anadirBorde(t: Trazo, b: Borde, p: Punto, r: RejillaTablero) {
    const k = claveBorde(b);
    t.bordes.set(k, b);
    if (ladoAtras(r, b, p)) t.atras.add(k);
    else t.atras.delete(k);
  }

  /** Los bordes del trazo (o del rectángulo) cuya hoja va arriba / a la izquierda. Con un rectángulo, el lado donde está el ratón. */
  #lados(t: Trazo, r: RejillaTablero, bordes: Borde[]): Set<string> {
    if (!t.rect) return t.atras;
    return new Set(bordes.filter((b) => ladoAtras(r, b, t.ultimoPunto)).map(claveBorde));
  }

  mover(p: Punto, r: RejillaTablero, mayus = false) {
    if (this.#gesto) return this.#moverGesto(p, r, mayus);
    const t = this.#trazo;
    if (!t || t.enviando) return;
    if (t.mover) {
      const celda = (q: Punto) => [Math.floor(q.x / r.anchoCasilla), Math.floor(q.y / r.altoCasilla)];
      const [a, b] = [celda(t.inicio), celda(p)];
      const lim = rangoDeMovimiento(this.guardada, r, this.seleccion);
      const dx = Math.min(lim.dxMax, Math.max(lim.dxMin, b[0] - a[0]));
      const dy = Math.min(lim.dyMax, Math.max(lim.dyMin, b[1] - a[1]));
      if (dx !== t.mover.dx || dy !== t.mover.dy) {
        t.mover = { dx, dy };
        // Los decorados elegidos se ven en su sitio nuevo
        const m = this.guardada;
        if (m && this.seleccion.decorados.size) this.vistaPrevia = conDecorados(m, decoradosMovidos(m.decorados ?? [], this.seleccion.decorados, dx, dy, r));
        this.version++;
      }
      t.ultimoPunto = p;
      return;
    }
    if (t.rect) {
      const hasta = casillaMasCercana(r, p.x, p.y);
      if (hasta.x !== t.hasta.x || hasta.y !== t.hasta.y) {
        t.hasta = hasta;
        this.version++;
      }
      t.ultimoPunto = p;
      return;
    }
    if (t.recta) {
      // Se recalcula entera con cada movimiento: la línea sigue al puntero, no deja rastro
      const hasta = casillaMasCercana(r, p.x, p.y);
      t.casillas.clear();
      t.bordes.clear();
      t.atras.clear();
      if (DE_BORDES.includes(t.herramienta)) for (const b of lineaRectaBordes(r, t.inicio, p)) this.#anadirBorde(t, b, p, r);
      else for (const k of lineaRectaCasillas(t.desde, hasta)) t.casillas.set(claveCasilla(k.x, k.y), [k.x, k.y]);
      t.ultimoPunto = p;
      this.version++;
      return;
    }
    let cambia = false;
    if (DE_CASILLAS.includes(t.herramienta)) {
      const c = casillaEn(r, p.x, p.y);
      if (c) {
        const camino = t.ultimaCasilla ? pasosEntre(t.ultimaCasilla, c) : [c];
        for (const k of camino) {
          if (k.x < 0 || k.y < 0 || k.x >= r.columnas || k.y >= r.filas) continue;
          const clave = claveCasilla(k.x, k.y);
          if (!t.casillas.has(clave)) {
            t.casillas.set(clave, [k.x, k.y]);
            cambia = true;
          }
        }
        t.ultimaCasilla = c;
      }
    } else if (DE_BORDES.includes(t.herramienta)) {
      const a = t.ultimoPunto;
      const tramo = Math.hypot((p.x - a.x) / r.anchoCasilla, (p.y - a.y) / r.altoCasilla);
      const n = Math.max(1, Math.ceil(tramo / PASO_MUESTREO));
      for (let i = 1; i <= n; i++) {
        const q = { x: a.x + ((p.x - a.x) * i) / n, y: a.y + ((p.y - a.y) * i) / n };
        const b = bordeMasCercano(r, q.x, q.y, true);
        if (b && b.distancia <= TOLERANCIA_BORDE && !t.bordes.has(claveBorde(b.borde))) {
          this.#anadirBorde(t, b.borde, q, r);
          cambia = true;
        }
      }
    }
    t.ultimoPunto = p;
    if (cambia) this.version++;
  }

  /** Se suelta el botón: se manda la edición (o se cambia la selección). */
  async soltar(p: Punto, r: RejillaTablero, mayus = false) {
    if (this.#gesto) return this.#soltarGesto(p, r, mayus);
    const t = this.#trazo;
    if (!t || t.enviando) return;
    this.mover(p, r);
    if (t.mover) {
      await this.#soltarMovimiento(t);
      return;
    }
    if (t.herramienta === "seleccion" || t.herramienta === "decorado") {
      this.#trazo = null;
      this.version++;
      if (t.herramienta === "seleccion") this.#seleccionar(t, p, r);
      else this.#seleccionarDecorados(t);
      return;
    }
    const edicion = this.#edicionDe(t, r);
    if (!edicion) {
      this.#trazo = null;
      this.version++;
      return;
    }
    t.enviando = true;
    try {
      await partida.editarMazmorra(edicion);
      // Una luz recién puesta queda elegida: el panel edita su radio (y la siguiente que se ponga la sustituye)
      if (t.herramienta === "luz" && t.boton === 0) {
        const c = [...t.casillas.values()][0] ?? ([t.desde.x, t.desde.y] as [number, number]);
        if (this.herramienta === "luz") this.seleccion = { ...seleccionVacia(), luces: new Set([claveCasilla(c[0], c[1])]) };
      } else if (t.herramienta === "luz") this.vaciarSeleccion();
    } finally {
      if (this.#trazo === t) this.#trazo = null;
      this.version++;
    }
  }

  /** ¿Está el puntero sobre algo de lo seleccionado? */
  #sobreLoSeleccionado(p: Punto, r: RejillaTablero): boolean {
    if (!haySeleccion(this.seleccion)) return false;
    const s = this.seleccion;
    const d = decoradoEnPunto(this.guardada, r, p.x, p.y);
    if (d && s.decorados.has(d.id)) return true;
    return elementosEn(this.guardada, r, p).some((e) => s[e.tipo].has(e.clave));
  }

  /** Suelta el arrastre de la selección: una edición `Mover` y la selección sigue a lo movido. */
  async #soltarMovimiento(t: Trazo) {
    const { dx, dy } = t.mover!;
    const m = this.guardada;
    const partes = partesSeleccion(m, this.seleccion);
    t.enviando = true;
    try {
      if ((dx || dy) && (partes.casillas.length || partes.oscuras.length || partes.bordes.length || partes.luces.length || partes.decorados.length)) {
        const nueva = seleccionMovida(m, this.seleccion, dx, dy);
        await partida.editarMazmorra({ Mover: { ...partes, dx, dy, muro: this.estiloDeMuro } });
        this.seleccion = nueva;
      }
    } finally {
      if (this.#trazo === t) this.#trazo = null;
      this.vistaPrevia = null;
      this.version++;
    }
  }

  #edicionDe(t: Trazo, r: RejillaTablero): EdicionMazmorra | null {
    const poner = t.boton === 0;
    const casillas = t.rect ? casillasDe(t.desde, t.hasta) : [...t.casillas.values()];
    const capa = capaDeCasillas(casillas);
    switch (t.herramienta) {
      case "suelo":
        return capa.length ? { Suelo: { casillas: capa, color: poner ? rgba(this.estiloSuelo.color, this.estiloSuelo.opacidad) : null, muro: this.estiloDeMuro } } : null;
      case "oscuridad":
        return capa.length ? { Oscuridad: { casillas: capa, oscuro: poner } } : null;
      case "inicial":
        return capa.length ? { Inicial: { casillas: capa, visible: poner } } : null;
      case "luz": {
        const c = casillas[0];
        return c ? { Luces: { casillas: [{ x: c[0], y: c[1] }], radio: poner ? this.radioLuz : null } } : null;
      }
      case "muros":
      case "puertas": {
        const bordes = (t.rect ? (poner ? perimetro(t.desde, t.hasta) : bordesDentro(t.desde, t.hasta)) : [...t.bordes.values()]).filter((b) =>
          bordeValido(r, b)
        );
        if (!bordes.length) return null;
        if (t.herramienta === "muros") return { Muros: { bordes, estilo: poner ? this.estiloDeMuro : null } };
        // Un clic sobre una puerta que ya existe (sin Ctrl ni Mayús) no la «pone» otra vez: le pone o le quita el candado
        if (poner && !t.rect && !t.recta) {
          const candado = candadoDeClic(this.guardada, bordes);
          if (candado) return candado;
        }
        // Al quitar la puerta el borde se queda como un muro del estilo de los muros
        return { Puertas: { bordes, estilo: poner ? this.estiloDePuerta : this.estiloDeMuro, puerta: poner, atras: bordes.filter((b) => this.#lados(t, r, bordes).has(claveBorde(b))) } };
      }
      default:
        return null;
    }
  }

  // ------------------------------------------------------------------
  // Selección
  // ------------------------------------------------------------------

  #seleccionar(t: Trazo, p: Punto, r: RejillaTablero) {
    const m = this.guardada;
    const clic = t.desde.x === t.hasta.x && t.desde.y === t.hasta.y && Math.hypot((p.x - t.inicio.x) / r.anchoCasilla, (p.y - t.inicio.y) / r.altoCasilla) < 0.3;
    const nueva = {
      casillas: new Set(t.sumar ? this.seleccion.casillas : []),
      bordes: new Set(t.sumar ? this.seleccion.bordes : []),
      luces: new Set(t.sumar ? this.seleccion.luces : []),
      oscuras: new Set(t.sumar ? this.seleccion.oscuras : []),
      decorados: new Set(t.sumar ? this.seleccion.decorados : [])
    };
    // Un decorado bajo el puntero (si no hay un muro justo ahí) se elige antes que lo que tenga debajo
    const deco = clic ? decoradoEnPunto(m, r, p.x, p.y) : null;
    if (deco && elementosEn(m, r, p)[0]?.tipo !== "bordes") {
      if (t.sumar && nueva.decorados.has(deco.id)) nueva.decorados.delete(deco.id);
      else nueva.decorados.add(deco.id);
      this.seleccion = nueva;
      return;
    }
    if (clic) {
      const elegidos = elementosEn(m, r, p);
      // Ctrl + clic en algo ya elegido lo quita
      const quitar = t.sumar && elegidos.length > 0 && elegidos.every((e) => nueva[e.tipo].has(e.clave));
      for (const e of elegidos) {
        if (quitar) nueva[e.tipo].delete(e.clave);
        else nueva[e.tipo].add(e.clave);
      }
    } else {
      const suelo = densa(m?.suelo);
      const oscuro = densa(m?.oscuro);
      for (const [x, y] of casillasDe(t.desde, t.hasta)) {
        if (suelo.has(claveCasilla(x, y))) nueva.casillas.add(claveCasilla(x, y));
        if (oscuro.has(claveCasilla(x, y))) nueva.oscuras.add(claveCasilla(x, y));
      }
      const dentro = new Set(bordesDentro(t.desde, t.hasta).map(claveBorde));
      for (const w of m?.muros ?? []) if (dentro.has(claveBorde(w.borde))) nueva.bordes.add(claveBorde(w.borde));
      const [x0, x1, y0, y1] = [Math.min(t.desde.x, t.hasta.x), Math.max(t.desde.x, t.hasta.x), Math.min(t.desde.y, t.hasta.y), Math.max(t.desde.y, t.hasta.y)];
      for (const l of m?.luces ?? []) if (l.x >= x0 && l.x <= x1 && l.y >= y0 && l.y <= y1) nueva.luces.add(claveCasilla(l.x, l.y));
      for (const id of decoradosEnRectangulo(m, x0, y0, x1, y1)) nueva.decorados.add(id);
    }
    this.seleccion = nueva;
  }

  // ------------------------------------------------------------------
  // Decorados (herramienta Decorado)
  // ------------------------------------------------------------------

  /** Los decorados elegidos, tal como se ven (con la vista previa). */
  get decoradosElegidos(): Decorado[] {
    const s = this.seleccion.decorados;
    return (this.mazmorra?.decorados ?? []).filter((d) => s.has(d.id));
  }

  /** Lo que tienen en común los decorados elegidos (`null` = distintos). */
  get estiloDecorados() {
    return estiloDecorados(this.decoradosElegidos);
  }

  /** Tolerancia (px del mapa) para coger un asa: lo mismo en pantalla a cualquier zoom. */
  get #tolerancia(): number {
    return 9 / Math.max(0.05, this.zoom);
  }

  /** Separación (px del mapa) del asa de giro sobre el decorado. */
  get separacionAsa(): number {
    return 26 / Math.max(0.05, this.zoom);
  }

  /** Las asas (giro, esquinas y lados) del decorado elegido, si hay uno solo: si `p` cae en una, empieza ese gesto. */
  #empezarEnAsa(p: Punto, r: RejillaTablero): boolean {
    if (this.seleccion.decorados.size !== 1) return false;
    const [solo] = (this.guardada?.decorados ?? []).filter((d) => this.seleccion.decorados.has(d.id));
    if (!solo) return false;
    const tol = this.#tolerancia;
    const giro = asaDeGiro(solo, r, this.separacionAsa);
    if (Math.hypot(p.x - giro.x, p.y - giro.y) <= tol) {
      this.#gesto = { tipo: "girar", original: solo, inicio: p, enviando: false };
      return true;
    }
    const esquina = esquinasDecorado(solo, r).findIndex((e) => Math.hypot(p.x - e.x, p.y - e.y) <= tol);
    if (esquina >= 0) {
      this.#gesto = { tipo: "escalar", original: solo, esquina, inicio: p, enviando: false };
      return true;
    }
    const lado = ladosDecorado(solo, r).findIndex((e) => Math.hypot(p.x - e.x, p.y - e.y) <= tol);
    if (lado >= 0) {
      this.#gesto = { tipo: "lado", original: solo, lado, inicio: p, enviando: false };
      return true;
    }
    return false;
  }

  #presionarDecorado(p: Punto, r: RejillaTablero, boton: number, ctrl: boolean): boolean {
    const m = this.guardada;
    if (boton === 2) {
      // Clic derecho: suelta la decoración armada
      if (decoraciones.armada) decoraciones.armar(null);
      return true;
    }
    if (!ctrl && this.#empezarEnAsa(p, r)) return true;
    const d = decoradoEnPunto(m, r, p.x, p.y);
    if (d) {
      if (ctrl) {
        const s = new Set(this.seleccion.decorados);
        if (s.has(d.id)) s.delete(d.id);
        else s.add(d.id);
        this.seleccion = { ...seleccionVacia(), decorados: s };
        return true;
      }
      const yaElegido = this.seleccion.decorados.has(d.id);
      if (!yaElegido) this.seleccion = { ...seleccionVacia(), decorados: new Set([d.id]) };
      const ids = this.seleccion.decorados;
      this.#gesto = { tipo: "mover", originales: (m?.decorados ?? []).filter((x) => ids.has(x.id)), sobre: d.id, inicio: p, movido: false, enviando: false };
      return true;
    }
    // En vacío: con una decoración armada se pone una copia; si no, un recuadro elige (Ctrl suma)
    const armada = decoraciones.armada;
    if (armada && !ctrl) {
      void this.ponerDecoracion(armada, p, r);
      return true;
    }
    const desde = casillaMasCercana(r, p.x, p.y);
    this.#trazo = {
      herramienta: "decorado", boton: 0, rect: true, recta: false, desde, hasta: desde, casillas: new Map(), bordes: new Map(), atras: new Set(),
      ultimoPunto: p, ultimaCasilla: null, inicio: p, sumar: ctrl, enviando: false
    };
    this.version++;
    return true;
  }

  #moverGesto(p: Punto, r: RejillaTablero, mayus: boolean) {
    const g = this.#gesto;
    const m = this.guardada;
    if (!g || g.enviando || !m) return;
    let cambiados: Decorado[];
    if (g.tipo === "mover") {
      const dx = (p.x - g.inicio.x) / r.anchoCasilla;
      const dy = (p.y - g.inicio.y) / r.altoCasilla;
      // Un temblor al hacer clic no mueve nada
      if (!g.movido && Math.hypot(p.x - g.inicio.x, p.y - g.inicio.y) * this.zoom < 3) return;
      g.movido = true;
      cambiados = decoradosMovidos(g.originales, new Set(g.originales.map((d) => d.id)), dx, dy, r);
    } else if (g.tipo === "escalar") cambiados = [escalarDecorado(g.original, r, g.esquina, p, !(mayus || this.proporcionFija))];
    else if (g.tipo === "lado") cambiados = [escalarLadoDecorado(g.original, r, g.lado, p, mayus || this.proporcionFija)];
    else cambiados = [girarDecorado(g.original, r, p, mayus)];
    this.vistaPrevia = conDecorados(m, cambiados);
    this.version++;
  }

  async #soltarGesto(p: Punto, r: RejillaTablero, mayus: boolean) {
    const g = this.#gesto;
    if (!g || g.enviando) return;
    this.#moverGesto(p, r, mayus);
    // Un clic sin mover sobre uno de varios elegidos deja elegido solo ese
    if (g.tipo === "mover" && !g.movido) {
      if (this.seleccion.decorados.size > 1) this.seleccion = { ...seleccionVacia(), decorados: new Set([g.sobre]) };
      this.#gesto = null;
      this.version++;
      return;
    }
    const ids = new Set(g.tipo === "mover" ? g.originales.map((d) => d.id) : [g.original.id]);
    const poner = (this.vistaPrevia?.decorados ?? []).filter((d) => ids.has(d.id));
    g.enviando = true;
    try {
      if (poner.length) await partida.editarMazmorra({ Decorados: { poner } });
    } finally {
      if (this.#gesto === g) this.#gesto = null;
      this.vistaPrevia = null;
      this.version++;
    }
  }

  #seleccionarDecorados(t: Trazo) {
    const [x0, x1, y0, y1] = [Math.min(t.desde.x, t.hasta.x), Math.max(t.desde.x, t.hasta.x), Math.min(t.desde.y, t.hasta.y), Math.max(t.desde.y, t.hasta.y)];
    const s = new Set(t.sumar ? this.seleccion.decorados : []);
    for (const id of decoradosEnRectangulo(this.guardada, x0, y0, x1, y1)) s.add(id);
    this.seleccion = { ...seleccionVacia(), decorados: s };
  }

  // ------------------------------------------------------------------
  // Copiar y pegar (Ctrl+C / Ctrl+V con la herramienta Selección o Decorado)
  // ------------------------------------------------------------------

  /** Lo copiado con Ctrl+C (datos, no ids: vale aunque el mapa cambie, en otro mapa y en otra partida, aunque los decorados de otra partida
   *  se rechazan porque su imagen no existe aquí). Solo en pantalla. */
  portapapeles = $state.raw<ContenidoCopiado | null>(null);
  /** Dónde está el ratón sobre el tablero (px del mapa), o `null` si no está encima: el sitio donde se pega. Lo pone `Tablero.svelte`. */
  punteroMapa: Punto | null = null;

  /** ¿Ctrl+C / Ctrl+V valen ahora? Solo el host en el modo creador con Selección o Decorado. */
  get puedeCopiarPegar(): boolean {
    return this.activo && !vistaJugador.activa && (this.herramienta === "seleccion" || this.herramienta === "decorado");
  }

  /** Ctrl+C: copia lo elegido. `false` si no había nada elegido. */
  copiar(): boolean {
    if (!this.puedeCopiarPegar || !haySeleccion(this.seleccion)) return false;
    const c = copiarSeleccion(this.guardada, this.seleccion);
    if (copiadoVacio(c)) return false;
    this.portapapeles = c;
    return true;
  }

  /** Ctrl+V: pega lo copiado con su centro bajo el ratón (sin ratón sobre el mapa, una casilla abajo a la derecha) y lo deja elegido. */
  async pegar(r: RejillaTablero): Promise<boolean> {
    const c = this.portapapeles;
    if (!this.puedeCopiarPegar || !c || !partida.mapaActual) return false;
    const objetivo = this.punteroMapa ? casillaEn(r, this.punteroMapa.x, this.punteroMapa.y) : null;
    const d = desplazamientoParaPegar(c, r, objetivo);
    if (!d) {
      partida.avisar("Lo copiado no cabe en este mapa");
      return false;
    }
    const antes = new Set((this.guardada?.decorados ?? []).map((x) => x.id));
    const ok = await partida.editarMazmorra({ Pegar: { ...c, dx: d.dx, dy: d.dy, muro: this.estiloDeMuro } });
    if (!ok) return false;
    const nueva = seleccionDePegado(c, d.dx, d.dy);
    nueva.decorados = new Set((this.guardada?.decorados ?? []).filter((x) => !antes.has(x.id)).map((x) => x.id));
    this.seleccion = nueva;
    return true;
  }

  /** Pone en el mapa abierto un decorado con esa imagen del banco, centrado en `p` (px del mapa), encima de los demás, y lo elige. */
  async ponerDecoracion(dec: Decoracion, p: Punto, r: RejillaTablero) {
    const m = this.guardada;
    const ds = m?.decorados ?? [];
    const tam = tamanoInicialDecorado(dec.ancho, dec.alto);
    const dentro = (v: number, max: number) => Math.round(Math.min(max, Math.max(0, v)) * 1000) / 1000;
    const nuevo: Decorado = {
      id: 0,
      ruta: dec.ruta,
      x: dentro(p.x / r.anchoCasilla, r.columnas),
      y: dentro(p.y / r.altoCasilla, r.filas),
      ...tam,
      rotacion: 0,
      opacidad: 255,
      orden: ds.length ? Math.min(1_000_000, Math.max(...ds.map((d) => d.orden)) + 1) : 0
    };
    const antes = new Set(ds.map((d) => d.id));
    if (await partida.editarMazmorra({ Decorados: { poner: [nuevo] } })) {
      const puesto = (this.guardada?.decorados ?? []).find((d) => !antes.has(d.id));
      if (puesto) this.seleccion = { ...seleccionVacia(), decorados: new Set([puesto.id]) };
    }
  }

  /** Los decorados elegidos con un valor del panel (ancho / alto en casillas, giro en grados, opacidad 0..1), o `null` si no vale. */
  #decoradosCon(campo: CampoDecorado, valor: number): Decorado[] | null {
    if (!Number.isFinite(valor)) return null;
    const base = (this.guardada?.decorados ?? []).filter((d) => this.seleccion.decorados.has(d.id));
    if (!base.length) return null;
    const lado = (v: number) => Math.round(Math.min(MAX_LADO_DECORADO, Math.max(MIN_LADO_DECORADO, v)) * 1000) / 1000;
    return base.map((d) => {
      switch (campo) {
        case "ancho":
          return { ...d, ancho: lado(valor), alto: this.proporcionFija ? lado((d.alto * valor) / d.ancho) : d.alto };
        case "alto":
          return { ...d, alto: lado(valor), ancho: this.proporcionFija ? lado((d.ancho * valor) / d.alto) : d.ancho };
        case "rotacion":
          return { ...d, rotacion: normalizarGiro(valor) };
        case "opacidad":
          return { ...d, opacidad: Math.round(Math.min(1, Math.max(0, valor)) * 255) };
      }
    });
  }

  /** Mientras se arrastra un control del panel: se ve al momento, sin mandar nada. */
  previsualizarDecorado(campo: CampoDecorado, valor: number) {
    const m = this.guardada;
    const cambiados = this.#decoradosCon(campo, valor);
    if (m && cambiados) this.vistaPrevia = conDecorados(m, cambiados);
  }

  /** Al soltar un control del panel: el cambio va a Rust. */
  async cambiarDecorado(campo: CampoDecorado, valor: number) {
    const cambiados = this.#decoradosCon(campo, valor);
    await this.#mandarDecorados(cambiados ?? []);
  }

  /** Gira los elegidos 90° (o −90°). */
  async girarDecorados(grados: number) {
    const base = (this.guardada?.decorados ?? []).filter((d) => this.seleccion.decorados.has(d.id));
    await this.#mandarDecorados(base.map((d) => ({ ...d, rotacion: normalizarGiro(d.rotacion + grados) })));
  }

  /** Los elegidos pasan encima (o debajo) de todos los demás, sin cambiar el orden entre ellos. */
  async ordenarDecorados(alFrente: boolean) {
    const todos = this.guardada?.decorados ?? [];
    const elegidos = todos.filter((d) => this.seleccion.decorados.has(d.id));
    const resto = todos.filter((d) => !this.seleccion.decorados.has(d.id));
    if (!elegidos.length) return;
    const limite = 1_000_000;
    const base = alFrente
      ? (resto.length ? Math.max(...resto.map((d) => d.orden)) + 1 : 0)
      : (resto.length ? Math.min(...resto.map((d) => d.orden)) - elegidos.length : 0);
    await this.#mandarDecorados(elegidos.map((d, i) => ({ ...d, orden: Math.min(limite, Math.max(-limite, base + i)) })));
  }

  async #mandarDecorados(poner: Decorado[]) {
    const vista = this.vistaPrevia;
    if (poner.length) await partida.editarMazmorra({ Decorados: { poner } });
    if (this.vistaPrevia === vista) this.vistaPrevia = null;
  }

  /** Lo que el tablero dibuja de los decorados elegidos: su contorno y, con uno solo y la herramienta Decorado, sus asas. */
  get marcasDecorados(): { ids: ReadonlySet<number>; asas: boolean } {
    return { ids: this.seleccion.decorados, asas: (this.herramienta === "decorado" || this.herramienta === "seleccion") && this.seleccion.decorados.size === 1 };
  }

  /** Ctrl+Z: deshace la última edición de la mazmorra. La selección se suelta (podría apuntar a lo que ya no está). */
  async deshacer() {
    if (this.#trazo) return;
    this.vaciarSeleccion();
    await partida.deshacerMazmorra();
  }

  /** Ctrl+Mayús+Z: rehace lo último que se deshizo (una edición nueva lo vacía). */
  async rehacer() {
    if (this.#trazo) return;
    this.vaciarSeleccion();
    await partida.rehacerMazmorra();
  }

  /** Los jugadores olvidan lo explorado del mapa abierto (Rust vuelve a descubrir al momento lo que ven ahora). */
  async olvidarExplorado() {
    await partida.editarMazmorra("OlvidarExplorado");
  }

  async borrarSeleccion() {
    const partes = partesSeleccion(this.guardada, this.seleccion);
    this.vaciarSeleccion();
    if (!partes.casillas.length && !partes.oscuras.length && !partes.bordes.length && !partes.luces.length && !partes.decorados.length) return;
    await partida.editarMazmorra({ Borrar: { ...partes, muro: this.estiloDeMuro } });
  }

  /** El estilo de las puertas nuevas: siempre opacas. */
  get estiloDePuerta(): EstiloMuro {
    return { color: rgba(this.estiloPuerta.color, 1), grosor: this.estiloPuerta.grosor };
  }

  // ------------------------------------------------------------------
  // Estilo (el panel de parámetros de la herramienta)
  // ------------------------------------------------------------------

  get conSeleccion(): boolean {
    return (
      (this.herramienta === "seleccion" && haySeleccion(this.seleccion)) ||
      (this.herramienta === "luz" && this.seleccion.luces.size > 0) ||
      (this.herramienta === "decorado" && this.seleccion.decorados.size > 0)
    );
  }

  get controles(): Controles {
    const h = this.herramienta;
    if (h === "seleccion") {
      const s = this.seleccion;
      const comun = estiloComun(this.mazmorra, s);
      return { ...comun, ver: { color: s.casillas.size + s.bordes.size > 0, opacidad: s.casillas.size > 0, grosor: s.bordes.size > 0, radio: s.luces.size > 0 } };
    }
    if (h === "suelo") return { ...this.estiloSuelo, grosor: null, radio: null, ver: { color: true, opacidad: true, grosor: false, radio: false } };
    if (h === "puertas") return { ...this.estiloPuerta, opacidad: null, radio: null, ver: { color: true, opacidad: false, grosor: true, radio: false } };
    if (h === "muros") return { ...this.estiloMuro, opacidad: null, radio: null, ver: { color: true, opacidad: false, grosor: true, radio: false } };
    if (h === "luz" && this.seleccion.luces.size) return { color: null, opacidad: null, grosor: null, radio: estiloComun(this.mazmorra, this.seleccion).radio, ver: { color: false, opacidad: false, grosor: false, radio: true } };
    if (h === "luz") return { color: null, opacidad: null, grosor: null, radio: this.radioLuz, ver: { color: false, opacidad: false, grosor: false, radio: true } };
    return { color: null, opacidad: null, grosor: null, radio: null, ver: { color: false, opacidad: false, grosor: false, radio: false } };
  }

  /** Con Selección, una sección de edición por cada tipo de cosa elegida (color y opacidad del suelo, color y grosor de muros y puertas, radio de las luces), cada una independiente. */
  get secciones(): SeccionEstilo[] {
    if (this.herramienta !== "seleccion") return [];
    const m = this.mazmorra;
    const s = this.seleccion;
    const out: SeccionEstilo[] = [];
    const tipos: [TipoEstilo, string, SeccionEstilo["ver"]][] = [
      ["suelo", "Suelo", { color: true, opacidad: true, grosor: false, radio: false }],
      ["muros", "Muros", { color: true, opacidad: false, grosor: true, radio: false }],
      ["puertas", "Puertas", { color: true, opacidad: false, grosor: true, radio: false }],
      ["luces", "Luces", { color: false, opacidad: false, grosor: false, radio: true }]
    ];
    for (const [tipo, titulo, ver] of tipos) {
      const parte = soloTipo(m, s, tipo);
      const cantidad = parte.casillas.size + parte.bordes.size + parte.luces.size;
      if (cantidad > 0) out.push({ tipo, titulo, cantidad, ver, ...estiloComun(m, parte) });
    }
    const oscuras = densa(m?.oscuro);
    const nOscuras = [...s.oscuras].filter((k) => oscuras.has(k)).length;
    if (nOscuras > 0) out.push({ tipo: "oscuridad", titulo: "Oscuridad", cantidad: nOscuras, ver: { color: false, opacidad: false, grosor: false, radio: false }, color: null, opacidad: null, grosor: null, radio: null });
    const nDecorados = (m?.decorados ?? []).filter((d) => s.decorados.has(d.id)).length;
    if (nDecorados > 0) out.push({ tipo: "decorados", titulo: "Decorados", cantidad: nDecorados, ver: { color: false, opacidad: false, grosor: false, radio: false }, color: null, opacidad: null, grosor: null, radio: null });
    return out;
  }

  /** Con Suelo el panel enseña a la vez el estilo del suelo y el de los muros (uno debajo del otro); con Muros, solo el de los muros. */
  get dosEstilos(): boolean {
    return !this.conSeleccion && this.herramienta === "suelo";
  }

  /** Cambia directamente el estilo del suelo o el de los muros que se pintarán a partir de ahora (control de `dosEstilos`). */
  ponerEstiloDe(parte: "suelo" | "muro", campo: "color" | "opacidad" | "grosor", valor: string | number) {
    if (campo === "color") {
      if (parte === "suelo") this.estiloSuelo.color = String(valor);
      else this.estiloMuro.color = String(valor);
      return;
    }
    const n = Number(valor);
    if (!Number.isFinite(n)) return;
    if (campo === "opacidad") this.estiloSuelo.opacidad = Math.min(1, Math.max(0, n));
    else if (Math.round(n) >= 1 && Math.round(n) <= 20) this.estiloMuro.grosor = Math.round(n);
  }

  /** Lo que pide un control con su valor ya comprobado, o `null` si el valor no vale. */
  #cambioDe(campo: keyof CambioEstilo, valor: string | number): CambioEstilo | null {
    if (campo === "color") return typeof valor === "string" ? { color: rgbDeHex(valor) } : null;
    const n = Number(valor);
    if (campo === "opacidad") return Number.isFinite(n) ? { opacidad: Math.round(Math.min(1, Math.max(0, n)) * 255) } : null;
    const entero = Math.round(n);
    if (campo === "grosor") return entero >= 1 && entero <= 20 ? { grosor: entero } : null;
    return entero >= 1 && entero <= 1000 ? { radio: entero } : null;
  }

  /** Sin selección, el control cambia el estilo de la herramienta (de lo que se pinte a partir de ahora). */
  #ponerEnHerramienta(cambio: CambioEstilo, hex?: string) {
    if (hex !== undefined) {
      if (this.herramienta === "suelo") this.estiloSuelo.color = hex;
      else if (this.herramienta === "muros") this.estiloMuro.color = hex;
      else if (this.herramienta === "puertas") this.estiloPuerta.color = hex;
    }
    if (cambio.opacidad != null) this.estiloSuelo.opacidad = cambio.opacidad / 255;
    if (cambio.grosor != null) {
      if (this.herramienta === "puertas") this.estiloPuerta.grosor = cambio.grosor;
      else this.estiloMuro.grosor = cambio.grosor;
    }
    if (cambio.radio != null) this.radioLuz = cambio.radio;
  }

  /**
   * Mientras se arrastra un control (`input`): con una selección se ve el cambio al momento sin mandar nada; sin ella, cambia el
   * estilo de la herramienta.
   */
  previsualizar(campo: keyof CambioEstilo, valor: string | number, tipo?: TipoEstilo) {
    const cambio = this.#cambioDe(campo, valor);
    if (!cambio) return;
    if (!this.conSeleccion) return this.#ponerEnHerramienta(cambio, campo === "color" ? String(valor) : undefined);
    const m = this.guardada;
    if (m) this.vistaPrevia = conEstilo(m, tipo ? soloTipo(m, this.seleccion, tipo) : this.seleccion, cambio);
  }

  /** Al soltar un control (`change`): con una selección, el cambio va a Rust (y la selección se queda, para el siguiente). */
  async cambiar(campo: keyof CambioEstilo, valor: string | number, tipo?: TipoEstilo) {
    const cambio = this.#cambioDe(campo, valor);
    if (!cambio) return;
    if (!this.conSeleccion) return this.#ponerEnHerramienta(cambio, campo === "color" ? String(valor) : undefined);
    const partes = partesSeleccion(this.guardada, tipo ? soloTipo(this.guardada, this.seleccion, tipo) : this.seleccion);
    const vista = this.vistaPrevia;
    // La siguiente luz que se ponga nace con el radio que se acaba de elegir
    if (cambio.radio != null && this.herramienta === "luz") this.radioLuz = cambio.radio;
    if (partes.casillas.length || partes.bordes.length || partes.luces.length) {
      await partida.editarMazmorra({ Estilo: { casillas: partes.casillas, bordes: partes.bordes, luces: partes.luces, cambio } });
    }
    // Lo que llega de Rust sustituye a la vista previa (si mientras tanto no se ha empezado a arrastrar otra cosa)
    if (this.vistaPrevia === vista) this.vistaPrevia = null;
  }

  cambiarColor = (hex: string) => this.cambiar("color", hex);
  cambiarOpacidad = (opacidad: number) => this.cambiar("opacidad", opacidad);
  cambiarGrosor = (grosor: number) => this.cambiar("grosor", grosor);
  cambiarRadio = (radio: number) => this.cambiar("radio", radio);

  /** Que lo que no es mazmorra se vea negro (o vuelva a verse). */
  async cambiarOcultarFuera(ocultar: boolean) {
    await partida.editarMazmorra({ OcultarFuera: ocultar });
  }

  // ------------------------------------------------------------------
  // Lo que dibuja el tablero
  // ------------------------------------------------------------------

  vistaTrazo(r?: RejillaTablero): VistaTrazo | null {
    const t = this.#trazo;
    if (t?.mover) {
      // La selección que se arrastra, en su sitio nuevo (lo de verdad no cambia hasta soltar)
      const { dx, dy } = t.mover;
      if (!dx && !dy) return null;
      const p = partesSeleccion(this.guardada, this.seleccion);
      const celdas = [...casillasDeCapa(p.casillas), ...casillasDeCapa(p.oscuras)].map(([x, y]) => [x + dx, y + dy] as [number, number]);
      return {
        borrar: false,
        casillas: celdas,
        bordes: p.bordes.map((b) => ({ x: b.x + dx, y: b.y + dy, vertical: b.vertical })),
        rect: null,
        luces: p.luces.map((l) => [l.x + dx, l.y + dy] as [number, number])
      };
    }
    if (!t || (t.herramienta === "seleccion" && !t.rect)) return null;
    const borrar = t.boton === 2;
    let v: VistaTrazo;
    if (t.rect) {
      const rect = { desde: t.desde, hasta: t.hasta };
      if (DE_BORDES.includes(t.herramienta)) v = { borrar, casillas: [], bordes: borrar ? bordesDentro(t.desde, t.hasta) : perimetro(t.desde, t.hasta), rect };
      else v = { borrar, casillas: t.herramienta === "seleccion" || t.herramienta === "decorado" ? [] : casillasDe(t.desde, t.hasta), bordes: [], rect };
      if (t.herramienta === "seleccion" || t.herramienta === "decorado") v.borrar = false;
    } else v = { borrar, casillas: [...t.casillas.values()], bordes: [...t.bordes.values()], rect: null };
    if (t.herramienta === "puertas" && r) v.puertas = { grosor: this.estiloPuerta.grosor, atras: this.#lados(t, r, v.bordes) };
    return v;
  }
}

/** Un campo de los decorados que cambia el panel. */
export type CampoDecorado = "ancho" | "alto" | "rotacion" | "opacidad";

/** Lo que se hace con los decorados elegidos mientras el botón sigue pulsado. */
type GestoDecorado =
  | { tipo: "mover"; originales: Decorado[]; sobre: number; inicio: Punto; movido: boolean; enviando: boolean }
  | { tipo: "escalar"; original: Decorado; esquina: number; inicio: Punto; enviando: boolean }
  | { tipo: "lado"; original: Decorado; lado: number; inicio: Punto; enviando: boolean }
  | { tipo: "girar"; original: Decorado; inicio: Punto; enviando: boolean };

/** Lo que hay bajo un punto para la herramienta Selección: un muro cerca de su borde, si no una luz, si no una casilla de suelo. */
export type ElementoMazmorra = { tipo: "casillas" | "bordes" | "luces" | "oscuras"; clave: string };

/** Lo que hay bajo el puntero: un muro, o una luz, o lo que tenga la casilla (suelo y/o oscuridad). */
export function elementosEn(m: Mazmorra | null | undefined, r: RejillaTablero, p: Punto): ElementoMazmorra[] {
  const b = bordeMasCercano(r, p.x, p.y);
  if (b && b.distancia <= TOLERANCIA_BORDE && (m?.muros ?? []).some((w) => claveBorde(w.borde) === claveBorde(b.borde))) {
    return [{ tipo: "bordes", clave: claveBorde(b.borde) }];
  }
  const c = casillaEn(r, p.x, p.y);
  if (!c) return [];
  const clave = claveCasilla(c.x, c.y);
  if ((m?.luces ?? []).some((l) => l.x === c.x && l.y === c.y)) return [{ tipo: "luces", clave }];
  const out: ElementoMazmorra[] = [];
  if (densa(m?.suelo).has(clave)) out.push({ tipo: "casillas", clave });
  if (densa(m?.oscuro).has(clave)) out.push({ tipo: "oscuras", clave });
  return out;
}

export function elementoEn(m: Mazmorra | null | undefined, r: RejillaTablero, p: Punto): { tipo: "casillas" | "bordes" | "luces"; clave: string } | null {
  const b = bordeMasCercano(r, p.x, p.y);
  if (b && b.distancia <= TOLERANCIA_BORDE && (m?.muros ?? []).some((w) => claveBorde(w.borde) === claveBorde(b.borde))) {
    return { tipo: "bordes", clave: claveBorde(b.borde) };
  }
  const c = casillaEn(r, p.x, p.y);
  if (!c) return null;
  const clave = claveCasilla(c.x, c.y);
  if ((m?.luces ?? []).some((l) => l.x === c.x && l.y === c.y)) return { tipo: "luces", clave };
  if (densa(m?.suelo).has(clave)) return { tipo: "casillas", clave };
  return null;
}

export const modoCreador = new ModoCreador();
