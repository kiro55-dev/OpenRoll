// El estado y el teclado del autocompletado de un campo donde se escribe una tirada (la caja del chat, el bonificador y el objetivo de la
// barra de dados, la tirada de «Empezar batalla»). La lógica de qué sugerir está en `sugerenciasTirada.ts` (pura y probada); esto solo
// la une a un `<input>`. La lista se pinta con `ListaSugerencias.svelte`.
import { partida } from "$lib/partida.svelte";
import { puntoDelCursor, type PuntoCursor } from "$lib/cursorTexto";
import { aplicarSugerencia, sugerencias, terminoDeMacro, terminoEnCursor, type Sugerencia, type TerminoEnCursor } from "$lib/sugerenciasTirada";

type Campo = HTMLInputElement | HTMLTextAreaElement;

export class AutocompletadoTirada {
  termino = $state<TerminoEnCursor | null>(null);
  lista = $state<Sugerencia[]>([]);
  /** La opción elegida con ↑ ↓ (−1: ninguna, y Enter hace lo de siempre en ese campo). */
  indice = $state(-1);
  /** Dónde está el cursor en la ventana, solo en una macro (un texto grande: la lista sale junto al cursor y no al pie del cuadro). */
  punto = $state<PuntoCursor | null>(null);

  readonly #input: () => Campo | null;
  readonly #enMacro: boolean;
  readonly #leer: () => string;
  readonly #escribir: (texto: string) => void;

  /** `input`: el campo; `leer`/`escribir`: el texto que guarda (un estado, o `tiradas.comando`). `enMacro`: el campo es el código de una macro (`@param`, `.variable`). */
  constructor(input: () => Campo | null, leer: () => string, escribir: (texto: string) => void, enMacro = false) {
    this.#enMacro = enMacro;
    this.#input = input;
    this.#leer = leer;
    this.#escribir = escribir;
  }

  get abierta() {
    return this.lista.length > 0;
  }

  cerrar() {
    this.termino = null;
    this.lista = [];
    this.indice = -1;
    this.punto = null;
  }

  /** Mira lo que hay bajo el cursor y abre, actualiza o cierra la lista. */
  recalcular() {
    const input = this.#input();
    if (!input) return;
    const texto = input.value;
    const cursor = input.selectionStart ?? texto.length;
    const t = this.#enMacro ? terminoDeMacro(texto, cursor) : terminoEnCursor(texto, cursor);
    const nueva = t ? sugerencias(t, partida.definiciones, partida.definicionesVariables, this.#enMacro) : [];
    // Si es la misma lista se conserva la elección; si cambia, vuelve a no haber ninguna
    const igual = nueva.length === this.lista.length && nueva.every((s, i) => s.insertar === this.lista[i].insertar);
    this.termino = nueva.length ? t : null;
    this.lista = nueva;
    this.punto = nueva.length && this.#enMacro && input instanceof HTMLTextAreaElement ? puntoDelCursor(input, cursor) : null;
    if (!igual) this.indice = -1;
  }

  elegir(s: Sugerencia) {
    if (!this.termino) return;
    const { texto, cursor } = aplicarSugerencia(this.#leer(), this.termino, s.insertar);
    this.#escribir(texto);
    this.cerrar();
    requestAnimationFrame(() => {
      const input = this.#input();
      input?.focus();
      input?.setSelectionRange(cursor, cursor);
      this.recalcular();
    });
  }

  /** Antes que el resto de teclas del campo. Devuelve `true` si la tecla era del autocompletado (hay que dejar de procesarla). */
  alTeclear(e: KeyboardEvent): boolean {
    if (!this.abierta) return false;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      e.stopPropagation();
      const n = this.lista.length;
      const paso = e.key === "ArrowDown" ? 1 : -1;
      this.indice = this.indice === -1 ? (paso === 1 ? 0 : n - 1) : (this.indice + paso + n) % n;
      return true;
    }
    if ((e.key === "Enter" || e.key === "Tab") && this.indice >= 0) {
      e.preventDefault();
      e.stopPropagation();
      this.elegir(this.lista[this.indice]);
      return true;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      this.cerrar();
      return true;
    }
    return false;
  }

  /** El cursor se mueve con las flechas laterales, Inicio o Fin: la lista sigue al término de debajo. */
  alSoltarTecla(e: KeyboardEvent) {
    if (["ArrowUp", "ArrowDown", "Enter", "Tab", "Escape"].includes(e.key)) return;
    this.recalcular();
  }
}
