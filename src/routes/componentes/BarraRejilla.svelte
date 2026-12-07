<!-- src/routes/componentes/BarraRejilla.svelte -->
<script lang="ts">
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { onMount } from "svelte";
  import { partida, LIMITES_REJILLA } from "$lib/partida.svelte";
  import { ACCIONES, CAPAS_VISIBLES, HERRAMIENTAS, modoCreador } from "$lib/modoCreador.svelte";
  import { rejillaAdmiteMazmorra } from "$lib/mazmorra";
  import IconoHerramienta from "./comunes/IconoHerramienta.svelte";
  import SelectorColor from "./comunes/SelectorColor.svelte";
  import { rejillaDe } from "$lib/tablero";

  // Un mapa con demasiadas casillas no admite mazmorra (Rust lo rechazaría): se avisa en vez de dejar pintar
  const cabe = $derived(
    !partida.mapaActual || rejillaAdmiteMazmorra(rejillaDe(partida.mapaActual.ancho, partida.mapaActual.alto, partida.mapaActual.rejilla))
  );

  const { tamanoMin: TAMANO_MIN, tamanoMax: TAMANO_MAX, grosorMin: GROSOR_MIN, grosorMax: GROSOR_MAX } =
    LIMITES_REJILLA;
  const GROSOR_PASO = 1;

  let barraRef: HTMLDivElement | null = $state(null);

  // Quitar el foco y guardar de inmediato si se pulsa en cualquier otra parte
  onMount(() => {
    function onPointerDownGlobal(e: PointerEvent) {
      const target = e.target as Node;
      // Si el clic fue fuera de la barra de herramientas
      if (barraRef && !barraRef.contains(target)) {
        // Desenfocar explícitamente cualquier input activo
        if (document.activeElement instanceof HTMLElement) {
          document.activeElement.blur();
        }
        void partida.guardarRejilla();
      }
    }

    window.addEventListener("pointerdown", onPointerDownGlobal);
    return () => {
      window.removeEventListener("pointerdown", onPointerDownGlobal);
      void partida.guardarRejilla();
      // Sin la barra no hay herramientas: el modo creador se apaga con ella
      modoCreador.apagar();
    };
  });

  function normalizarTamano() {
    const t = Math.round(Number(partida.rejilla.tamano));
    const fallback = partida.mapaActual?.rejilla || 50;
    partida.rejilla.tamano = Number.isFinite(t) && t > 0 ? Math.min(TAMANO_MAX, Math.max(TAMANO_MIN, t)) : fallback;
    partida.marcarRejillaModificada();
  }

  function normalizarGrosor() {
    const g = Number(partida.rejilla.grosor);
    const fallback = partida.mapaActual?.grosor ?? 1;
    partida.rejilla.grosor =
      Number.isFinite(g) && g >= GROSOR_MIN ? Math.min(GROSOR_MAX, Math.max(GROSOR_MIN, g)) : fallback;
    partida.marcarRejillaModificada();
  }

  function alRuedaGrosor(e: WheelEvent) {
    if (!partida.mapaActual) return;
    e.preventDefault();
    const delta = e.deltaY < 0 ? 1 : -1;

    // Si es 0 u otro número válido, lo respeta en lugar de caer al fallback
    const actual = Number.isFinite(Number(partida.rejilla.grosor))
      ? Math.round(Number(partida.rejilla.grosor))
      : (partida.mapaActual.grosor ?? 1);

    partida.rejilla.grosor = Math.min(GROSOR_MAX, Math.max(GROSOR_MIN, actual + delta));
    partida.marcarRejillaModificada();
  }

  // MODIFICACIÓN CON LA RUEDA DEL RATÓN
  function alRuedaTamano(e: WheelEvent) {
    if (!partida.mapaActual) return;
    e.preventDefault();
    const delta = e.deltaY < 0 ? 5 : -5;
    const actual = Math.round(Number(partida.rejilla.tamano) || partida.mapaActual.rejilla || 50);
    partida.rejilla.tamano = Math.min(TAMANO_MAX, Math.max(TAMANO_MIN, actual + delta));
    partida.marcarRejillaModificada();
  }
</script>

<div class="barra-herramientas" class:desactivada={!partida.mapaActual} bind:this={barraRef}>
  <!-- El lápiz arriba y, debajo (solo en el modo creador), deshacer a su izquierda y rehacer a su derecha -->
  <div class="lateral">
  <button
    class="btn-lapiz"
    class:activo={modoCreador.activo}
    title={ayuda(modoCreador.activo ? "Volver al modo normal" : "Modo creador: dibujar una mazmorra sobre la rejilla (suelo, muros, puertas, oscuridad, luces)")}
    aria-pressed={modoCreador.activo}
    disabled={!partida.mapaActual}
    onclick={() => modoCreador.alternar()}
    ><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
      ><path d="M4 20 L5 15 L16 4 L20 8 L9 19 Z" /><path d="M13.5 6.5 L17.5 10.5" /></svg
    ></button
  >
  {#if modoCreador.activo && cabe}
    <div class="acciones">
      {#each ACCIONES as a (a.id)}
        <button
          class="herramienta"
          title={`${a.nombre}${ayuda(": " + a.ayuda) ?? ""}`}
          aria-label={a.nombre}
          onclick={a.ejecutar}
          ><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            >{#each a.rutas as d}<path {d} />{/each}</svg
          ></button
        >
      {/each}
    </div>
  {/if}
  </div>

  {#if modoCreador.activo}
    {#if !cabe}
      <span class="aviso">Este mapa tiene demasiadas casillas para una mazmorra: agranda la rejilla</span>
    {:else}
      <!-- Las herramientas tienen sitio fijo: sus parámetros salen en el panel derecho, así nunca se mueven -->
      <div class="herramientas" role="toolbar" aria-label="Herramientas de la mazmorra">
        {#each HERRAMIENTAS as h (h.id)}
          <button
            class="herramienta"
            class:elegida={modoCreador.herramienta === h.id}
            title={`${h.nombre}${ayuda(": " + h.ayuda) ?? ""}`}
            aria-label={h.nombre}
            onclick={() => modoCreador.elegir(h.id)}><IconoHerramienta herramienta={h.id} icono={h.icono} /></button
          >
        {/each}
      </div>

      <fieldset class="capas" title={ayuda("Qué se dibuja mientras editas. Fuera del modo creador se ve todo como siempre")}>
        <legend class="capas-titulo">Capas visibles</legend>
        {#each CAPAS_VISIBLES as c (c.id)}
          <label><input type="checkbox" bind:checked={modoCreador.ver[c.id]} /> {c.nombre}</label>
        {/each}
      </fieldset>
    {/if}
  {:else}

  <div class="control" class:apagado={!partida.mapaActual}>
    <label for="rejilla-tamano">Rejilla:</label>
    <input
      id="rejilla-tamano"
      type="number"
      disabled={!partida.mapaActual}
      bind:value={partida.rejilla.tamano}
      oninput={() => partida.marcarRejillaModificada()}
      onchange={normalizarTamano}
      onwheel={alRuedaTamano}
      min={TAMANO_MIN}
      max={TAMANO_MAX}
      step="5"
      title={ayuda("Rueda del ratón para subir/bajar de 5 en 5")}
    />
    <span>px</span>
  </div>

  <div class="control" class:apagado={!partida.mapaActual}>
    <label for="rejilla-color">Color:</label>
    <SelectorColor
      id="rejilla-color"
      disabled={!partida.mapaActual}
      bind:value={partida.rejilla.color}
      oninput={() => partida.marcarRejillaModificada()}
    />
  </div>

  <div class="control" class:apagado={!partida.mapaActual}>
    <label for="rejilla-grosor">Grosor:</label>
    <input
      id="rejilla-grosor"
      type="number"
      disabled={!partida.mapaActual}
      bind:value={partida.rejilla.grosor}
      oninput={() => partida.marcarRejillaModificada()}
      onchange={normalizarGrosor}
      onwheel={alRuedaGrosor}
      min={GROSOR_MIN}
      max={GROSOR_MAX}
      step={GROSOR_PASO}
      title={ayuda("Rueda del ratón para subir/bajar de 1 en 1")}
    />
  </div>

  <div class="control" class:apagado={!partida.mapaActual}>
    <label for="rejilla-opacidad">Opacidad:</label>
    <input
      id="rejilla-opacidad"
      type="range"
      disabled={!partida.mapaActual}
      min="0"
      max="1"
      step="0.05"
      bind:value={partida.rejilla.opacidad}
      oninput={() => partida.marcarRejillaModificada()}
    />
    <span class="porcentaje">{Math.round(partida.rejilla.opacidad * 100)}%</span>
  </div>
  {/if}
</div>

<style>
  .barra-herramientas {
    display: flex;
    align-items: center;
    gap: 15px;
    background-color: #262626;
    padding: 6px 16px;
    border-radius: 6px;
    font-size: 13px;
    border: 1px solid #3f3f46;
    user-select: none;
  }
  .barra-herramientas.desactivada {
    opacity: 0.5;
    pointer-events: none;
  }
  .control { display: flex; align-items: center; gap: 6px; }
  .control.apagado { opacity: 0.4; }
  .control input[type="number"] {
    width: 50px;
    background: #18181b;
    color: white;
    border: 1px solid #52525b;
    border-radius: 4px;
    padding: 2px 4px;
  }
  .porcentaje { min-width: 32px; text-align: right; }
  .btn-lapiz {
    background: none; border: 1px solid #52525b; border-radius: 4px; cursor: pointer; color: #d4d4d8;
    width: 32px; height: 30px; padding: 0; display: flex; align-items: center; justify-content: center;
  }
  .btn-lapiz.activo { background: #3b2f12; border-color: #f59e0b; }
  /* Deshacer y rehacer apilados a la izquierda y las herramientas en dos filas de cuatro: sitio fijo, nunca se mueven */
  .herramientas {
    display: grid;
    grid-template-columns: repeat(4, 32px);
    gap: 4px;
  }
  /* El lápiz arriba y, debajo, deshacer (izquierda) y rehacer (derecha) */
  .lateral { display: flex; flex-direction: column; gap: 4px; align-self: flex-start; align-items: center; }
  .acciones { display: flex; gap: 4px; }
  .herramienta {
    width: 32px; height: 30px; display: flex; align-items: center; justify-content: center; padding: 0;
    background: #18181b; color: #e4e4e7; border: 1px solid #3f3f46; border-radius: 4px; cursor: pointer; font-size: 16px;
  }
  .herramienta:hover { border-color: #71717a; }
  .herramienta.elegida { background: #1e3a5f; border-color: #38bdf8; }
  /* Un marco fino alrededor de las capas que se corta en el título (el de un fieldset) */
  .capas {
    display: grid; grid-template-columns: repeat(3, auto); gap: 4px 12px; align-items: center; font-size: 12px; color: #d4d4d8;
    margin: 0; padding: 4px 10px 6px; border: 1px solid #52525b; border-radius: 4px; min-width: 0;
  }
  .capas-titulo {
    padding: 0 5px; font-size: 11px; font-weight: 600; letter-spacing: 0.04em; text-transform: uppercase; color: #a1a1aa; }
  .capas label { display: flex; align-items: center; gap: 3px; cursor: pointer; white-space: nowrap; }
  .aviso { color: #fbbf24; font-size: 12px; }
</style>