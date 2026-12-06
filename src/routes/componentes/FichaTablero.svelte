<!-- src/routes/componentes/FichaTablero.svelte -->
<!-- Una ficha en el tablero: un cuadrado del tamaño de su cuerpo con un borde del color de su tipo y su foto ORIGINAL en un <img> (girada,
     en espejo y con el encuadre de su ventana), o la inicial de su nombre si no tiene foto. Va dentro de la capa de fichas de
     Tablero.svelte, que está en px del mapa y aplica la cámara con un transform; esa capa da `--zoom` para que el borde, el contorno del
     foco y la sombra midan lo mismo en pantalla con cualquier zoom. Una foto animada (GIF o WebP animado) la anima el navegador. -->
<script lang="ts">
  import type { VistaFicha } from "$lib/fichasTablero";

  let { v }: { v: VistaFicha } = $props();

  // Si la foto no se puede cargar se ve la inicial, como una ficha sin foto
  let urlFallida = $state("");
  const conFoto = $derived(!!v.url && v.url !== urlFallida);
</script>

<div
  class="ficha"
  class:gris={v.gris}
  class:sombra={v.sombra}
  class:propio={v.contorno === "propio"}
  class:ajeno={v.contorno === "ajeno"}
  style:left="{v.x}px"
  style:top="{v.y}px"
  style:width="{v.w}px"
  style:height="{v.h}px"
  style:opacity={v.opacidad < 1 ? v.opacidad : null}
  style:--color={v.color}
  style:--lado="{Math.min(v.w, v.h)}px"
>
  <div
    class="foto"
    style:width="{v.foto.ancho}px"
    style:height="{v.foto.alto}px"
    style:transform="translate(-50%, -50%) rotate({v.foto.giro}deg){v.foto.espejo ? ' scaleX(-1)' : ''}"
  >
    {#if conFoto}
      <img
        src={v.url}
        alt=""
        draggable="false"
        decoding="async"
        style:object-fit={v.encuadre.ajuste}
        style:object-position={v.encuadre.posicion}
        style:transform-origin={v.encuadre.posicion}
        style:transform={v.encuadre.escala !== 1 ? `scale(${v.encuadre.escala})` : null}
        onerror={() => (urlFallida = v.url)}
      />
    {:else}
      <span class="inicial" style:font-size="{Math.min(v.w, v.h) * 0.5}px">{v.inicial}</span>
    {/if}
  </div>
</div>

<style>
  .ficha {
    position: absolute;
    background: #18181b;
    overflow: hidden;
    /* El borde mide en pantalla entre 2 y 5 px (el 6 % del lado corto), con cualquier zoom */
    --borde: max(calc(2px / var(--zoom)), min(calc(5px / var(--zoom)), calc(var(--lado) * 0.06)));
  }
  .ficha::after {
    content: "";
    position: absolute;
    inset: 0;
    border: var(--borde) solid var(--color);
    pointer-events: none;
  }
  .foto {
    position: absolute;
    left: 50%;
    top: 50%;
    overflow: hidden;
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    max-width: none;
    user-select: none;
  }
  .inicial {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--color);
    font: bold 1em system-ui, sans-serif;
    line-height: 1;
    user-select: none;
  }
  .gris {
    filter: grayscale(100%);
  }
  .sombra {
    box-shadow: calc(4px / var(--zoom)) calc(6px / var(--zoom)) calc(14px / var(--zoom)) rgba(0, 0, 0, 0.55);
  }
  /* El foco propio (o la ficha que moverá la flecha): discontinuo blanco; el de otro jugador, violeta */
  .propio,
  .ajeno {
    outline: calc(2px / var(--zoom)) dashed #fafafa;
    outline-offset: calc(2px / var(--zoom));
  }
  .ajeno {
    outline-style: dotted;
    outline-color: #a855f7;
  }
</style>
