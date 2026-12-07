// src/lib/red/protocolo.ts
//
// Espejo a mano de src-tauri/src/red/protocolo.rs y red/vista.rs. Si cambia algo allí, cámbialo aquí y
// sube VERSION_PROTOCOLO en los dos lados (y publica la página a la vez que la app).
import type { AvisoTablero } from "$lib/avisosTablero";
import type { RestriccionJugadores, AsociacionMacro, DefinicionParametro, DefinicionVariable, GrupoVariables, Entidad, Instancia, Macro, Mapa, Zona } from "$lib/partida.svelte";

/** 11: variables de las fichas (`definiciones_variables`, `Entidad.variables`, `idInstancia` en `tirar_dado`).
 *  12: `Entidad.pasos_valor` y la acción `poner_paso_valor` (el paso de los botones − / +, por ficha).
 *  13: grupos de variables (`grupos_variables`; derivadas con `bases`/`opcionales`; `ValorVariable.opcionales`).
 *  15: parámetros visuales como fuente de una derivada (`parametros`/`parametros_opcionales`, `parametros_marcados`).
 *  16: modo batalla (`Mapa.batalla`, la acción `pasar_turno`) y la visión de las fichas (`Entidad.vision`).
 *  18: macros (`macros` y `asociaciones_macro` en la vista y sus acciones) y tiradas privadas de un jugador.
 *  19: imágenes adjuntas a una ficha (la acción `adjuntar_imagen`; las de `archivos/entidad_<id>/` se piden por la conexión).
 *  20: mazmorras para los jugadores (niebla, explorado, `visible`/`niebla` en la mazmorra del mapa) y la acción `alternar_puerta`.
 *  21: la luz que emite una ficha (`Instancia.luz`, solo la ven el host y los dueños) y la acción `poner_luz`.
 *  22: el candado de las puertas (`Muro.candado`, dentro de la mazmorra que ven los jugadores); con candado un jugador no abre la puerta.
 *  23: los decorados del mapa (`Mazmorra.decorados`, solo los de lo descubierto; sus imágenes se piden por la conexión). */
export const VERSION_PROTOCOLO = 23;

export interface Jugador {
  id: number;
  nombre: string;
}

/** Una tirada del chat (`Tiradas` en Rust). `autor` es el nombre de quien tiró, vacío si fue el host. */
export interface TiradaChat {
  total: number;
  comando: string;
  hora: string;
  jugador: number;
  autor: string;
  /** Solo en una comparación (`1d100 <= acro`): «Éxito difícil», «Fallo»... con el nombre que le da la escala del conjunto. */
  veredicto?: string;
  /** Si la comparación acertó (para pintarla). */
  acierta?: boolean | null;
  /** El resultado salió de una regla del dado natural (crítico, pifia...). */
  especial?: boolean;
  informativa?: boolean;
}

/** `red::vista::VistaJugador`: lo que ve este jugador de la partida (lo mismo que lee la app, filtrado). */
export interface VistaJugador {
  zonas: Zona[];
  mapas: Mapa[];
  instancias: Instancia[];
  entidades: Entidad[];
  definiciones: DefinicionParametro[];
  /** Las variables de la partida (los valores van solo en sus fichas). */
  definiciones_variables?: DefinicionVariable[];
  /** Sus grupos (las secciones de la pestaña «Variables» de sus fichas). */
  grupos_variables?: GrupoVariables[];
  /** El chat de tiradas, de todos, la más reciente primero. */
  historial_tiradas: TiradaChat[];
  /** El mapa que debe tener abierto (el del host, si lo comparte). `null`/ausente: aún ninguno. */
  mapa_visible?: number | null;
  /** Sus macros (con código) y las de otros asociadas a lo suyo (sin código). */
  macros?: Macro[];
  /** Las macros asociadas a sus fichas e instancias. */
  asociaciones_macro?: AsociacionMacro[];
  /** La huella del conjunto de parámetros en uso (la calcula el host; va en la plantilla que exporta el jugador). */
  huella_conjunto?: string;
  /** Lo que el host les ha quitado: señalar (`Senalar`) o también todo lo visual (`Visual`). */
  restriccion?: RestriccionJugadores;
}

/** `red::vista::Cambios`: lo que no aparece, sigue igual. */
export interface Cambios {
  zonas?: Zona[];
  zonas_quitadas?: number[];
  mapas?: Mapa[];
  mapas_quitados?: number[];
  instancias?: Instancia[];
  instancias_quitadas?: number[];
  entidades?: Entidad[];
  entidades_quitadas?: number[];
  definiciones?: DefinicionParametro[];
  definiciones_variables?: DefinicionVariable[];
  grupos_variables?: GrupoVariables[];
  historial_tiradas?: TiradaChat[];
  /** Cambió el mapa que debe ver (`mapa_visible` puede venir vacío: ninguno). */
  mapa_visible_cambiado?: boolean;
  mapa_visible?: number | null;
  macros?: Macro[];
  asociaciones_macro?: AsociacionMacro[];
  huella_conjunto?: string;
  restriccion?: RestriccionJugadores;
}

export type MensajeCliente =
  | { tipo: "Hola"; version: number; sala: string; secreto: string; prueba?: string }
  /** ANTES del saludo: la oferta de la conexión directa (el código cifrado de `codigo.ts`). Una por conexión. */
  | { tipo: "OfertaDirecta"; codigo: string }
  /** `entrar_igualmente`: tras `Identificate { nombre_existente }`, entrar con el jugador que ya se llama así (mismos permisos) */
  | { tipo: "Unirse"; nombre: string; contrasena?: string; entrar_igualmente?: boolean }
  /** Una acción del jugador: `peticion` es `{ cmd, ...args }` (un comando de la lista blanca del host). */
  | { tipo: "Pedir"; id: number; peticion: Record<string, unknown> }
  /** Una imagen de la partida por esta misma conexión (ver imagenesRed.ts). `mini`: "ficha"/"mapa". */
  | { tipo: "PedirImagen"; id: number; ruta: string; mini?: string }
  | { tipo: "CancelarImagen"; id: number }
  /** Va a subir `tam` bytes en trozos binarios. */
  | { tipo: "SubirImagen"; id: number; ext: string; tam: number }
  /** Un aviso del tablero sin respuesta (el arrastre en vivo): por la conexión directa va por el canal sin reintentos. */
  | { tipo: "Aviso"; aviso: AvisoTablero };

export type MensajeHost =
  | { tipo: "Reto"; reto: string }
  | { tipo: "Rechazado"; motivo: string }
  /** `nombre_existente`: el nombre escrito ya está registrado (así) y nadie lo usa ahora: se puede entrar igualmente */
  | { tipo: "Identificate"; pide_contrasena: boolean; error?: string; nombre_existente?: string }
  | { tipo: "Bienvenido"; yo: Jugador; token?: string; sesion: string }
  | { tipo: "Vista"; vista: VistaJugador }
  | { tipo: "Cambios"; cambios: Cambios }
  | { tipo: "Aviso"; aviso: AvisoTablero }
  /** La respuesta a un `Pedir`, después de los `Cambios` que provocó. */
  | { tipo: "Respuesta"; id: number; ok?: unknown; error?: string }
  | { tipo: "SalaCerrada" }
  | { tipo: "ImagenCabecera"; id: number; mime: string; tam: number }
  | { tipo: "ImagenError"; id: number; error: string }
  | { tipo: "SubidaOk"; id: number; ruta: string }
  | { tipo: "SubidaError"; id: number; error: string }
  /** La respuesta del host a `OfertaDirecta`: su código cifrado (con la huella de su certificado). */
  | { tipo: "RespuestaDirecta"; codigo: string }
  | { tipo: "OfertaDirectaError"; error: string };
