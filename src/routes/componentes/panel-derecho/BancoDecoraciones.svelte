<!-- src/routes/componentes/panel-derecho/BancoDecoraciones.svelte -->
<!-- El banco de decoraciones (modo creador, herramienta Decorado, solo el host): las imágenes de la partida que se ponen como decorado
     en los mapas. Buscar por nombre (sin mayúsculas ni tildes), importar muchas a la vez (botón o soltándolas desde el sistema: Rust las
     convierte en paralelo y cada una aparece en cuanto está lista; mientras, una casilla «Procesando…»), clic = «armarla» (cada clic
     en el mapa pone una), arrastrarla al tablero = ponerla ahí, clic derecho = renombrar o quitarla del banco. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { urlDeImagen } from "$lib/imagenes";
  import { alSoltarArchivos } from "$lib/soltarArchivos";
  import { zonaSoltar, esImagenArrastrada } from "$lib/arrastreSO";
  import { enfocarYSeleccionar } from "$lib/enfocar";
  import { decoraciones, filtrarDecoraciones, EXTENSIONES_DECORACION, type Decoracion } from "$lib/decoraciones.svelte";
  import { modoCreador } from "$lib/modoCreador.svelte";
  import { notificaciones } from "$lib/notificaciones.svelte";
  import MenuContextual from "../comunes/MenuContextual.svelte";

  let busqueda = $state("");
  let raiz: HTMLDivElement;
  const visibles = $derived(filtrarDecoraciones(decoraciones.lista, busqueda));
  let menu = $state<{ x: number; y: number; d: Decoracion } | null>(null);
  let renombrando = $state<{ id: number; texto: string; error: string | null } | null>(null);
  /** La decoración que se arrastra hacia el tablero (su fantasma sigue al puntero). */
  let arrastrando = $state<{ d: Decoracion; x: number; y: number; movido: boolean; desde: { x: number; y: number } } | null>(null);

  $effect(() => {
    if (!decoraciones.cargada) void decoraciones.cargar();
  });

  async function importar(rutas: string[]) {
    if (!rutas.length) return;
    const r = await decoraciones.importar(rutas);
    const partes: string[] = [];
    if (r.anadidas) partes.push(`${r.anadidas} ${r.anadidas === 1 ? "decoración añadida" : "decoraciones añadidas"}`);
    if (r.repetidas) partes.push(`${r.repetidas} ya ${r.repetidas === 1 ? "estaba" : "estaban"} en el banco`);
    if (r.fallos.length) partes.push(`${r.fallos.length} ${r.fallos.length === 1 ? "no se pudo importar" : "no se pudieron importar"}: ${r.fallos.slice(0, 3).join("; ")}${r.fallos.length > 3 ? "…" : ""}`);
    if (partes.length) notificaciones.mostrar(partes.join(" · "), r.fallos.length ? 8000 : undefined, { aviso: r.fallos.length > 0 });
  }

  async function elegirArchivos() {
    const elegidos = await open({ multiple: true, filters: [{ name: "Imágenes", extensions: EXTENSIONES_DECORACION }] });
    if (!elegidos) return;
    await importar(Array.isArray(elegidos) ? elegidos : [elegidos]);
  }

  // Soltar imágenes del sistema sobre el banco: todas de golpe
  onMount(() =>
    alSoltarArchivos(async (rutas, el) => {
      if (!raiz || !el || !raiz.contains(el)) return;
      await importar(rutas);
    })
  );

  function alPresionar(e: PointerEvent, d: Decoracion) {
    if (e.button !== 0) return;
    e.preventDefault();
    arrastrando = { d, x: e.clientX, y: e.clientY, movido: false, desde: { x: e.clientX, y: e.clientY } };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function alMover(e: PointerEvent) {
    const a = arrastrando;
    if (!a) return;
    const movido = a.movido || Math.hypot(e.clientX - a.desde.x, e.clientY - a.desde.y) > 5;
    arrastrando = { ...a, x: e.clientX, y: e.clientY, movido };
  }

  async function alSoltar(e: PointerEvent) {
    const a = arrastrando;
    arrastrando = null;
    if (!a) return;
    if (!a.movido) {
      // Con el doble clic se renombra (ver `ondblclick`): el segundo clic no la arma de nuevo
      if (e.detail > 1) return;
      decoraciones.armar(a.d);
      if (decoraciones.armada && modoCreador.herramienta !== "decorado") modoCreador.elegir("decorado");
      return;
    }
    await modoCreador.soltarDecoracionEn(a.d, e.clientX, e.clientY);
  }

  async function guardarNombre() {
    const r = renombrando;
    if (!r) return;
    const error = await decoraciones.renombrar(r.id, r.texto);
    if (error) renombrando = { ...r, error };
    else renombrando = null;
  }

  async function quitar(d: Decoracion) {
    try {
      await decoraciones.borrar(d.id);
    } catch (e) {
      notificaciones.mostrar(String(e), undefined, { aviso: true });
    }
  }
</script>

<div class="banco-decoraciones" bind:this={raiz} use:zonaSoltar={{ acepta: (a) => a.some((x) => esImagenArrastrada(x, "mapa")) }}>
  <div class="cabecera">
    <span class="titulo-mini">BANCO DE DECORACIONES</span>
    <button
      class="importar"
      title={ayuda("Elige una o muchas imágenes (también puedes soltarlas aquí desde tu carpeta). Se convierten a WebP; los GIF siguen animados")}
      onclick={elegirArchivos}>+ Importar imágenes</button
    >
  </div>
  <input class="buscar" type="text" placeholder="Buscar decoración..." bind:value={busqueda} />
  <div class="rejilla-banco">
    {#each decoraciones.pendientes as p (`${p.lote}:${p.archivo}`)}
      <div class="elemento pendiente" title={p.archivo}>
        <div class="caja"><span class="procesando">Procesando…</span></div>
        <span class="nombre">{p.nombre}</span>
      </div>
    {/each}
    {#each visibles as d (d.id)}
      <div
        class="elemento"
        class:armada={decoraciones.armada?.id === d.id}
        role="button"
        tabindex="-1"
        title={ayuda(`${d.nombre}\nClic: elegirla para ponerla con clics en el mapa\nArrastrar al mapa: ponerla ahí\nClic derecho: renombrar o quitar del banco`)}
        onpointerdown={(e) => alPresionar(e, d)}
        onpointermove={alMover}
        onpointerup={alSoltar}
        onpointercancel={() => (arrastrando = null)}
        ondblclick={() => {
          // El primer clic la armó: se deja como estaba y se entra a renombrar
          renombrando = { id: d.id, texto: d.nombre, error: null };
        }}
        oncontextmenu={(e) => {
          e.preventDefault();
          menu = { x: e.clientX, y: e.clientY, d };
        }}
      >
        <div class="caja"><img src={urlDeImagen(d.ruta)} alt="" loading="lazy" draggable="false" /></div>
        {#if renombrando?.id === d.id}
          <input
            class="renombrar"
            class:error={!!renombrando.error}
            title={renombrando.error ?? ""}
            use:enfocarYSeleccionar
            bind:value={renombrando.texto}
            onpointerdown={(e) => e.stopPropagation()}
            onkeydown={(e) => {
              e.stopPropagation();
              if (e.key === "Enter") void guardarNombre();
              else if (e.key === "Escape") renombrando = null;
            }}
            onblur={() => void guardarNombre()}
          />
        {:else}
          <span class="nombre">{d.nombre}</span>
        {/if}
      </div>
    {/each}
    {#if !visibles.length && !decoraciones.pendientes.length}
      <p class="vacio">
        {decoraciones.lista.length ? "Ninguna decoración se llama así." : "Suelta aquí imágenes (todas las que quieras) o pulsa «+ Importar imágenes»."}
      </p>
    {/if}
  </div>
</div>

{#if arrastrando?.movido}
  <img class="fantasma" src={urlDeImagen(arrastrando.d.ruta)} alt="" style:left="{arrastrando.x}px" style:top="{arrastrando.y}px" />
{/if}

{#if menu}
  {@const d = menu.d}
  <MenuContextual
    x={menu.x}
    y={menu.y}
    opciones={[
      { texto: "Renombrar", accion: () => (renombrando = { id: d.id, texto: d.nombre, error: null }) },
      { texto: "Quitar del banco", peligro: true, accion: () => void quitar(d) }
    ]}
    onCerrar={() => (menu = null)}
  />
{/if}

<style>
  .banco-decoraciones { display: flex; flex-direction: column; gap: 5px; min-height: 0; flex: 1; }
  .cabecera { display: flex; justify-content: space-between; align-items: center; gap: 6px; }
  .titulo-mini { font-size: 10px; font-weight: bold; color: #71717a; }
  .importar {
    background: #27272a; color: #d4d4d8; border: 1px solid #3f3f46; border-radius: 4px; padding: 2px 8px; cursor: pointer; font-size: 11px;
  }
  .importar:hover { border-color: #71717a; }
  .buscar {
    background: #0f0f11; color: white; border: 1px solid #3f3f46; border-radius: 4px; padding: 4px 6px; font-size: 12px;
  }
  .rejilla-banco {
    flex: 1; min-height: 80px; overflow-y: auto; display: grid; grid-template-columns: repeat(auto-fill, minmax(72px, 1fr));
    gap: 6px; align-content: start; background: #18181b; border: 1px solid #27272a; border-radius: 6px; padding: 6px;
  }
  .elemento {
    display: flex; flex-direction: column; gap: 2px; cursor: grab; border: 1px solid transparent; border-radius: 4px; padding: 2px;
    user-select: none; touch-action: none;
  }
  .elemento:hover { border-color: #52525b; }
  .elemento.armada { border-color: #38bdf8; background: #1e3a5f; }
  .caja {
    aspect-ratio: 1; display: flex; align-items: center; justify-content: center; border-radius: 3px; overflow: hidden;
    /* Un damero suave: se ven las transparencias */
    background: repeating-conic-gradient(#27272a 0% 25%, #1f1f23 0% 50%) 50% / 14px 14px;
  }
  .caja img { max-width: 100%; max-height: 100%; object-fit: contain; pointer-events: none; }
  .nombre { font-size: 10px; color: #d4d4d8; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: center; }
  .pendiente { cursor: default; opacity: 0.7; }
  .procesando { font-size: 10px; color: #a1a1aa; animation: latido 1.2s ease-in-out infinite; }
  @keyframes latido { 50% { opacity: 0.35; } }
  .renombrar { width: 100%; box-sizing: border-box; font-size: 10px; background: #0f0f11; color: white; border: 1px solid #52525b; border-radius: 3px; padding: 1px 3px; }
  .renombrar.error { border-color: #ef4444; }
  .vacio { grid-column: 1 / -1; margin: 0; font-size: 11px; color: #71717a; }
  .fantasma {
    position: fixed; width: 64px; height: 64px; object-fit: contain; transform: translate(-50%, -50%); pointer-events: none; opacity: 0.8;
    z-index: 2000; filter: drop-shadow(0 4px 8px rgba(0, 0, 0, 0.6));
  }
</style>
