<!-- src/routes/componentes/comunes/ListaSugerencias.svelte -->
<!-- La lista del autocompletado de una tirada (ver `autocompletarTirada.svelte.ts`). Va fija sobre la ventana, pegada al campo `ancla`
     (hacia arriba si abajo no cabe), así ningún contenedor con scroll la recorta. Elegir con el ratón usa `pointerdown` +
     `preventDefault`: el campo no pierde el foco. -->
<script lang="ts">
  import type { AutocompletadoTirada } from "$lib/autocompletarTirada.svelte";

  let { auto, ancla, minAncho = 200 }: { auto: AutocompletadoTirada; ancla: HTMLElement | null; minAncho?: number } = $props();

  // Se cuelga del <body>: un antepasado con `transform` (la barra de dados) haría de «ventana» de un `position: fixed`
  function alBody(nodo: HTMLElement) {
    document.body.appendChild(nodo);
    return { destroy: () => nodo.remove() };
  }

  const ALTO_MAX = 176;
  let contenedor = $state<HTMLElement | null>(null);

  const sitio = $derived.by(() => {
    void auto.lista; // se recoloca cuando cambia la lista
    if (!ancla) return null;
    // En un texto grande (una macro) pegada al cursor; en un campo, al campo
    const p = auto.punto;
    const r = p ? { left: p.izquierda, right: p.izquierda, top: p.arriba, bottom: p.abajo, width: 0 } : ancla.getBoundingClientRect();
    const ancho = Math.max(r.width, minAncho);
    const izquierda = Math.max(4, Math.min(r.left, window.innerWidth - ancho - 4));
    const abajoCabe = window.innerHeight - r.bottom >= Math.min(ALTO_MAX, auto.lista.length * 26 + 4);
    return abajoCabe
      ? { izquierda, ancho, arriba: r.bottom, abajo: null }
      : { izquierda, ancho, arriba: null, abajo: window.innerHeight - r.top };
  });

  // La elegida se mantiene a la vista al moverse con ↑ ↓
  $effect(() => {
    void auto.indice;
    contenedor?.querySelector<HTMLElement>(".elegida")?.scrollIntoView({ block: "nearest" });
  });
</script>

{#if auto.abierta && sitio}
  <div
    class="sugerencias"
    bind:this={contenedor}
    use:alBody
    role="listbox"
    aria-label="Parámetros y variables disponibles"
    style:left="{sitio.izquierda}px"
    style:width="{sitio.ancho}px"
    style:top={sitio.arriba !== null ? `${sitio.arriba}px` : undefined}
    style:bottom={sitio.abajo !== null ? `${sitio.abajo}px` : undefined}
  >
    {#each auto.lista as s, i (s.insertar)}
      <div
        class="sugerencia"
        class:elegida={i === auto.indice}
        role="option"
        aria-selected={i === auto.indice}
        tabindex="-1"
        onpointerdown={(e) => {
          e.preventDefault();
          auto.elegir(s);
        }}
      >
        <span class="etiqueta">{s.etiqueta}</span>
        {#if s.detalle}<span class="detalle">{s.detalle}</span>{/if}
      </div>
    {/each}
  </div>
{/if}

<style>
  .sugerencias {
    position: fixed;
    max-height: 176px;
    overflow-y: auto;
    background: #18181b;
    border: 1px solid #3f3f46;
    border-radius: 4px;
    z-index: 1000;
    box-sizing: border-box;
  }
  .sugerencia {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 8px;
    font-size: 12px;
    cursor: pointer;
  }
  .sugerencia:hover { background: #27272a; }
  .sugerencia.elegida { background: #1d4ed8; }
  .etiqueta { color: #f4f4f5; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .detalle { color: #a1a1aa; font-size: 10px; flex-shrink: 0; align-self: center; }
  .sugerencia.elegida .detalle { color: #dbeafe; }
</style>
