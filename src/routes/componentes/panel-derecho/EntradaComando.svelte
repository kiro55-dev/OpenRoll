<!-- src/routes/componentes/panel-derecho/EntradaComando.svelte -->
<script lang="ts">
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { tiradas } from "$lib/tiradas.svelte";
  import { AutocompletadoTirada } from "$lib/autocompletarTirada.svelte";
  import ListaSugerencias from "../comunes/ListaSugerencias.svelte";

  let input: HTMLInputElement | null = $state(null);

  // La barra de dados le pide el foco a través del store: ya no hace falta bind:this desde la página.
  $effect(() => tiradas.registrarFoco(() => input?.focus()));

  // Autocompletado de @parámetros y variables (también tras `Batalla`)
  const auto = new AutocompletadoTirada(
    () => input,
    () => tiradas.comando,
    (texto) => (tiradas.comando = texto)
  );

  function colocarCursorAlFinal() {
    requestAnimationFrame(() => {
      if (input) input.setSelectionRange(input.value.length, input.value.length);
    });
  }

  async function alTeclear(e: KeyboardEvent) {
    if (auto.alTeclear(e)) return;
    if (e.key === "Enter") {
      auto.cerrar();
      await tiradas.enviar();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (await tiradas.historialAnterior()) colocarCursorAlFinal();
    } else if (e.key === "ArrowDown") {
      if (!tiradas.navegandoHistorial) return; // si no se estaba navegando, no hace nada
      e.preventDefault();
      if (tiradas.historialSiguiente()) colocarCursorAlFinal();
    }
  }
</script>

<div class="input-comando-contenedor">
  <ListaSugerencias {auto} ancla={input} />
  <input
    type="text"
    bind:this={input}
    bind:value={tiradas.comando}
    placeholder="Escribir comando (ej: 2d6 + 3)..."
    title={ayuda("Variables de la ficha con el foco por su nombre o abreviatura (2d6 + f) y parámetros visuales con @ (1d20 + @velocidad; @vida es el valor actual y @vida.max el máximo).\nAl escribir @ o letras sale la lista de los disponibles: ↑ ↓ para elegir y Enter, Tab o clic para escribirlo.\nComparar una tirada con un objetivo: 1d20 >= 12 (iguala o supera), 1d20 > 12 (supera), 1d100 <= 45 (iguala o baja), 1d100 < 45 (baja) o 1d100 vs acro (igual que <=). El host puede nombrar el resultado en Parámetros > Resultados")}
    onkeydown={alTeclear}
    onkeyup={(e) => auto.alSoltarTecla(e)}
    oninput={() => auto.recalcular()}
    onclick={() => auto.recalcular()}
    onblur={() => auto.cerrar()}
    autocomplete="off"
    class="input-chat"
  />
</div>

<style>
  .input-comando-contenedor {
    border-top: 1px solid #27272a; /* Línea fina separadora */
    background: #111113;
    padding: 4px 6px;
  }
  .input-chat {
    width: 100%;
    background: transparent;
    border: none;
    color: white;
    font-size: calc(12px * var(--escala-chat, 1));
    outline: none;
    box-sizing: border-box;
  }
</style>
