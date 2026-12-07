<!-- src/routes/componentes/panel-izquierdo/ListaMapas.svelte -->
<script lang="ts">
  import { enfocarYSeleccionar } from "$lib/enfocar";
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { onMount } from "svelte";
  import { flip } from "svelte/animate";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { notificaciones } from "$lib/notificaciones.svelte";
  import { partida, type Mapa } from "$lib/partida.svelte";
  import { arrastre } from "$lib/arrastreFicha.svelte";
  import { miniaturas } from "$lib/miniaturas.svelte";
  import { conversionImagen } from "$lib/conversionImagen.svelte";
  import TextoConvirtiendo from "../comunes/TextoConvirtiendo.svelte";
  import { esJugador } from "$lib/modo";
  import { vistaJugador } from "$lib/vistaJugador.svelte";
  import { ListaOrdenable } from "$lib/ordenable.svelte";
  import { esImagen, EXTENSIONES_IMAGEN } from "$lib/imagenes";
  import { alSoltarArchivos } from "$lib/soltarArchivos";
  import { zonaSoltar, esImagenArrastrada } from "$lib/arrastreSO";

  // Soltar una imagen de mapa del sistema (solo el host): crea un mapa nuevo en la lista o cambia la imagen de una tarjeta
  const aceptaImagenDeMapa = (a: Parameters<typeof esImagenArrastrada>[0][]) => !esJugador && a.some((x) => esImagenArrastrada(x, "mapa"));
  import MenuContextual from "../comunes/MenuContextual.svelte";
  import ArrastreFlotante from "../comunes/ArrastreFlotante.svelte";
  import VentanaReemplazoImagen from "./VentanaReemplazoImagen.svelte";
  import MiniaturaMapa from "./MiniaturaMapa.svelte";

  let editandoId = $state<number | null>(null);
  let textoEdicion = $state("");
  let menu = $state<{ x: number; y: number; mapa: Mapa } | null>(null);
  // Mapa con imagen al que se intenta poner otra: se pide confirmación antes de importarla.
  let reemplazo = $state<{ mapa: Mapa; rutaOrigen: string; pierdeMazmorra: boolean } | null>(null);

  const lista = new ListaOrdenable<Mapa>({
    selector: ".tarjeta-mapa",
    alReordenar: (ids) => partida.reordenarMapas(ids),
    alPulsar: (m) => partida.seleccionarMapa(m),
    bloqueado: () => editandoId !== null,
    soloClic: esJugador // el jugador solo abre los mapas que le comparten
  });

  // En «Vista jugador» (host), solo los compartidos, como los ve un jugador
  $effect(() => lista.sincronizar(vistaJugador.activa ? partida.mapas.filter((m) => m.compartido) : partida.mapas));

  // Genera las miniaturas que falten cada vez que cambia la lista de mapas
  $effect(() => {
    for (const m of partida.mapas) miniaturas.asegurar(m.url_imagen_fondo);
  });

  // ---- Imágenes ----
  // Se pide confirmación si el mapa ya tenía imagen, o si tiene mazmorra y la imagen (un .webp exportado por OpenRoll) trae otra, que
  // sustituirá a la suya
  async function asignarImagen(mapa: Mapa, rutaOrigen: string) {
    const trae = mapa.mazmorra ? await partida.leerMapaDeImagen(rutaOrigen) : null;
    const pierdeMazmorra = !!trae?.tiene_mazmorra;
    if (mapa.url_imagen_fondo?.trim() || pierdeMazmorra) {
      reemplazo = { mapa, rutaOrigen, pierdeMazmorra };
      return;
    }
    await partida.cambiarImagenMapa(mapa, rutaOrigen);
  }

  // ---- Exportar (con la mazmorra dentro del .webp, para compartirlo) ----
  async function exportar(mapa: Mapa) {
    menu = null;
    const nombre = (mapa.nombre.trim() || "mapa").replace(/[\\/:*?"<>|]/g, "_");
    const destino = await save({ defaultPath: `${nombre}.webp`, filters: [{ name: "Mapa de OpenRoll (WebP)", extensions: ["webp"] }] });
    if (!destino) return;
    try {
      await partida.exportarMapa(mapa, destino);
      notificaciones.mostrar(`Mapa «${mapa.nombre}» exportado`);
    } catch (err) {
      partida.avisar(`No se pudo exportar el mapa: ${err}`);
    }
  }

  async function confirmarReemplazo() {
    if (!reemplazo) return;
    const { mapa, rutaOrigen } = reemplazo;
    reemplazo = null;
    await partida.cambiarImagenMapa(mapa, rutaOrigen);
  }

  async function abrirSelector(mapa: Mapa) {
    menu = null;
    const ruta = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "Imágenes", extensions: EXTENSIONES_IMAGEN.mapa }]
    });
    if (typeof ruta === "string") await asignarImagen(mapa, ruta);
  }

  // Soltar una imagen del sistema: sobre una tarjeta la asigna a ese mapa, sobre la lista crea uno nuevo y sobre el tablero la pone
  // de fondo del mapa abierto (con la misma confirmación si ya tenía una; en «Vista jugador» no, que es solo para mirar)
  onMount(() =>
    alSoltarArchivos(async ([ruta], el) => {
      if (!esImagen(ruta, "mapa")) return;
      if (el?.closest('[data-destino="tablero"]')) {
        const abierto = partida.mapaActual;
        if (abierto && !vistaJugador.activa) await asignarImagen(abierto, ruta);
        return;
      }
      const tarjeta = el?.closest<HTMLElement>(".tarjeta-mapa");
      if (tarjeta?.dataset.mapaId) {
        const mapa = partida.mapas.find((m) => m.id === Number(tarjeta.dataset.mapaId));
        if (mapa) return asignarImagen(mapa, ruta);
      }
      if (el?.closest(".sub-mapas")) await partida.crearMapa(ruta);
    })
  );

  // ---- Nombre ----
  function iniciarEdicion(m: Mapa) {
    menu = null;
    editandoId = m.id;
    textoEdicion = m.nombre;
  }

  async function guardarEdicion(m: Mapa) {
    if (editandoId === null) return;
    editandoId = null;
    const nombre = textoEdicion.trim() || m.nombre;
    if (nombre !== m.nombre) await partida.renombrarMapa(m, nombre);
  }

  function abrirMenu(e: MouseEvent, mapa: Mapa) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, mapa };
  }
</script>

<div class="lista sub-mapas" use:zonaSoltar={{ acepta: aceptaImagenDeMapa }}>
  <span class="titulo-mini">MAPAS</span>
  <div class="scroll">
    {#each lista.visuales as m, i (m.id)}
      <div class="item-mapa" animate:flip={{ duration: 150 }}>
        <button
          type="button"
          class="tarjeta-mapa"
          use:zonaSoltar={{ acepta: aceptaImagenDeMapa }}
          class:seleccionado={partida.mapaActual?.id === m.id}
          class:fantasma-origen={lista.activo && lista.item?.id === m.id}
          data-mapa-id={m.id}
          data-destino={esJugador ? undefined : "mapa"}
          class:destino={!esJugador && arrastre.actual?.zona === "mapa" && arrastre.actual.idMapa === m.id}
          data-indice={i}
          onpointerdown={(e) => lista.iniciar(m, i, e)}
          ondblclick={(e) => {
            e.stopPropagation();
            if (!esJugador) iniciarEdicion(m);
          }}
          oncontextmenu={(e) => (esJugador ? e.preventDefault() : abrirMenu(e, m))}
        >
          <!-- Contenedor de imagen blindado para no interceptar clics/arrastres -->
          {#if conversionImagen.enCurso(m.id, !!miniaturas.de(m.url_imagen_fondo))}
            <div class="contenedor-low"><span class="convirtiendo"><TextoConvirtiendo /></span></div>
          {:else if !esJugador && !vistaJugador.activa && m.mazmorra}
            <!-- Con mazmorra (solo el host): se dibuja encima de la miniatura, o en su lugar si no hay imagen -->
            <div class="contenedor-low">
              <MiniaturaMapa mapa={m} imagen={miniaturas.de(m.url_imagen_fondo)} />
            </div>
          {:else if miniaturas.de(m.url_imagen_fondo)}
            <div class="contenedor-low">
              <img src={miniaturas.de(m.url_imagen_fondo)} alt="" class="img-low" draggable="false" />
            </div>
          {:else}
            <span class="previa-mapa">Arrastre una imagen</span>
          {/if}

          {#if editandoId === m.id}
            <input
              type="text"
              class="input-nombre"
              bind:value={textoEdicion}
              onblur={() => guardarEdicion(m)}
              onkeydown={(e) => {
                if (e.key === "Enter") guardarEdicion(m);
                if (e.key === "Escape") editandoId = null;
              }}
              onclick={(e) => e.stopPropagation()}
              use:enfocarYSeleccionar
            />
          {:else}
            <span class="nombre-mapa texto-recortado">{m.nombre}</span>
          {/if}
        </button>
        {#if !esJugador}
          <!-- El ojo de compartir: abierto = los jugadores de la sala ven este mapa (al momento); cerrado = solo el host. Pulsarlo alterna -->
          <span
            class="compartir"
            role="button"
            tabindex="-1"
            aria-label={m.compartido ? "Dejar de compartir con los jugadores" : "Compartir con los jugadores"}
            aria-pressed={m.compartido}
            title={ayuda(m.compartido ? "Lo ven los jugadores. Pulsa para dejar de compartirlo" : "Solo lo ves tú. Pulsa para que lo vean los jugadores")}
            onpointerdown={(e) => e.stopPropagation()}
            onclick={(e) => {
              e.stopPropagation();
              void partida.compartirMapa(m, !m.compartido);
            }}
            onkeydown={(e) => e.stopPropagation()}
          >
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              {#if m.compartido}
                <path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z" />
                <circle cx="12" cy="12" r="3" />
              {:else}
                <!-- Ojo cerrado: párpado y pestañas -->
                <path d="M3 10c2.2 3.2 5.2 5 9 5s6.8-1.8 9-5" />
                <path d="M5 13l-2 3M9.5 15.2L8.5 18.5M14.5 15.2l1 3.3M19 13l2 3" />
              {/if}
            </svg>
          </span>
        {/if}
      </div>
    {/each}
    {#each Array(conversionImagen.nuevos) as _, k (k)}
      <div class="tarjeta-mapa"><div class="contenedor-low"><span class="convirtiendo"><TextoConvirtiendo /></span></div></div>
    {/each}
    {#if !esJugador}
      <button
        class="tarjeta-mapa nueva"
        disabled={partida.zonaId === null}
        onclick={() => partida.crearMapa(null)}
        title={ayuda(partida.zonaId === null ? "Crea primero una zona" : "Añadir mapa")}
      >+</button>
    {/if}
  </div>
</div>

<ArrastreFlotante {lista}>
  {#if lista.item}
    <div class="tarjeta-mapa clon seleccionado">
      {#if !esJugador && !vistaJugador.activa && lista.item.mazmorra}
        <div class="contenedor-low">
          <MiniaturaMapa mapa={lista.item} imagen={miniaturas.de(lista.item.url_imagen_fondo)} />
        </div>
      {:else if miniaturas.de(lista.item.url_imagen_fondo)}
        <div class="contenedor-low">
          <img src={miniaturas.de(lista.item.url_imagen_fondo)} alt="" class="img-low" />
        </div>
      {:else}
        <span class="previa-mapa">Arrastre una imagen</span>
      {/if}
      <span class="nombre-mapa texto-recortado">{lista.item.nombre}</span>
    </div>
  {/if}
</ArrastreFlotante>

{#if menu}
  {@const mapa = menu.mapa}
  <MenuContextual
    x={menu.x}
    y={menu.y}
    onCerrar={() => (menu = null)}
    opciones={[
      { texto: "Cambiar imagen", accion: () => abrirSelector(mapa) },
      { texto: "Cambiar nombre", accion: () => iniciarEdicion(mapa) },
      { texto: "Exportar mapa…", accion: () => exportar(mapa) },
      { texto: "Borrar mapa", peligro: true, accion: () => partida.borrarMapa(mapa) }
    ]}
  />
{/if}

{#if reemplazo}
  <VentanaReemplazoImagen mapa={reemplazo.mapa} pierdeMazmorra={reemplazo.pierdeMazmorra} onConfirmar={confirmarReemplazo} onCancelar={() => (reemplazo = null)} />
{/if}

<style>
  .lista { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .titulo-mini { font-size: 10px; font-weight: bold; color: #71717a; margin-bottom: 3px; display: block; }
  .scroll { flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 3px; }

  .tarjeta-mapa {
    background: #1f1f23; border: 1px solid #3f3f46; border-radius: 4px; padding: 3px;
    text-align: center; cursor: grab; width: 100%; color: inherit; font: inherit; display: block;
    touch-action: none;
  }
  .tarjeta-mapa:active { cursor: grabbing; }
  .tarjeta-mapa.seleccionado { border-color: #3b82f6; background: #2a2a32; }
  .tarjeta-mapa.destino { border-color: #60a5fa; background: rgba(96, 165, 250, 0.15); }
  .tarjeta-mapa.nueva { border-style: dashed; font-size: 14px; padding: 6px; cursor: pointer; }
  .tarjeta-mapa.nueva:disabled { opacity: 0.4; cursor: not-allowed; }
  .convirtiendo { font-size: 9px; color: #a1a1aa; padding: 0 2px; }
  .previa-mapa { font-size: 12px; display: block; pointer-events: none; color:#d4d4d8}
  .item-mapa { position: relative; }
  /* El ojo de compartir, arriba a la derecha de la tarjeta, sobre un fondo negro al 66 % para que se distinga con cualquier miniatura */
  .compartir {
    position: absolute; top: 4px; right: 4px; display: flex; align-items: center; justify-content: center;
    width: 24px; height: 24px; border-radius: 4px; background: rgba(0, 0, 0, 0.66); color: #D9D9D9; cursor: pointer;
  }
  .compartir:hover { background: rgba(0, 0, 0, 0.8); }
  .nombre-mapa { font-size: 9px; color: #d4d4d8; display: block; margin-top: 2px; pointer-events: none; }

  /* Efecto hueco punteado mientras se arrastra */
  .fantasma-origen {
    opacity: 0.25 !important;
    border: 1px dashed #60a5fa !important;
    transform: scale(0.96);
  }

  .texto-recortado { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .input-nombre {
    width: 90%; background: #09090b; border: 1px solid #60a5fa; color: white;
    font-size: 10px; padding: 2px; border-radius: 2px; text-align: center; outline: none;
  }

  /* Blindaje total para que la imagen no robe el evento de arrastre */
  .contenedor-low {
    width: 100%; height: 36px; border-radius: 2px; overflow: hidden;
    background: #09090b; display: flex; align-items: center; justify-content: center;
    pointer-events: none;
  }
  .img-low {
    width: 100%; height: 100%; object-fit: cover;
    pointer-events: none; -webkit-user-drag: none; user-select: none;
  }

  .clon { cursor: grabbing !important; }
</style>
