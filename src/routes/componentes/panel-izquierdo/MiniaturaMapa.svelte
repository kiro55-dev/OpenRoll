<!-- src/routes/componentes/panel-izquierdo/MiniaturaMapa.svelte -->
<!-- La miniatura de un mapa CON mazmorra (solo el host): la de su imagen de fondo, si la tiene, y encima la mazmorra a escala. Sin
     imagen, solo la mazmorra (en lugar del emoji). A los jugadores nunca se les enseña: no deben saber su forma de antemano.
     Los decorados se dibujan entre el suelo y los muros, en cuanto su imagen está cargada (una animación, quieta). -->
<script lang="ts" module>
  /** Las imágenes de los decorados ya cargadas, compartidas por todas las miniaturas (por ruta). */
  const cargadas = new Map<string, HTMLImageElement>();
  const pedidas = new Set<string>();
</script>

<script lang="ts">
  import type { Mapa } from "$lib/partida.svelte";
  import { urlDeImagen } from "$lib/imagenes";
  import { rejillaDe } from "$lib/tablero";
  import { cajaContenida, cajaSobreMiniatura, dibujarMazmorraEn } from "$lib/dibujoMazmorra";

  let { mapa, imagen = null }: { mapa: Mapa; imagen?: string | null } = $props();

  let ancho = $state(0);
  let alto = $state(0);
  let canvas = $state<HTMLCanvasElement | null>(null);
  /** Sube al cargar la imagen de un decorado: se vuelve a dibujar. */
  let nuevas = $state(0);

  // Pide las imágenes de los decorados que aún no están
  $effect(() => {
    for (const d of mapa.mazmorra?.decorados ?? []) {
      if (cargadas.has(d.ruta) || pedidas.has(d.ruta)) continue;
      pedidas.add(d.ruta);
      const img = new Image();
      img.onload = () => {
        cargadas.set(d.ruta, img);
        pedidas.delete(d.ruta);
        nuevas++;
      };
      img.onerror = () => pedidas.delete(d.ruta);
      img.src = urlDeImagen(d.ruta);
    }
  });

  $effect(() => {
    void nuevas;
    const m = mapa.mazmorra;
    const [w, h] = [ancho, alto];
    if (!canvas || !w || !h) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    if (!m) return;
    const r = rejillaDe(mapa.ancho, mapa.alto, mapa.rejilla);
    const caja = imagen ? cajaSobreMiniatura(mapa.ancho, mapa.alto, w, h) : cajaContenida(mapa.ancho, mapa.alto, w, h);
    dibujarMazmorraEn(ctx, m, r, caja, cargadas);
  });
</script>

<div class="miniatura" bind:clientWidth={ancho} bind:clientHeight={alto}>
  {#if imagen}
    <img src={imagen} alt="" draggable="false" />
  {/if}
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .miniatura { position: relative; width: 100%; height: 100%; pointer-events: none; }
  img, canvas { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; user-select: none; }
  img { object-fit: cover; -webkit-user-drag: none; }
</style>
