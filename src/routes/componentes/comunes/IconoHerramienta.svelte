<!-- src/routes/componentes/comunes/IconoHerramienta.svelte -->
<!-- El icono de una herramienta del modo creador. La mayoría son un carácter (`HERRAMIENTAS[].icono`); Puertas (la hoja con su
     barrido, como en un plano), Zona inicial (entrar: una flecha hacia un marco, en blanco y negro) y Decorado (un cuadro con un
     monte y un sol, girado como una imagen suelta) se dibujan. -->
<script lang="ts">
  import type { Herramienta } from "$lib/modoCreador.svelte";

  let { herramienta, icono, tam = 18 }: { herramienta: Herramienta; icono: string; tam?: number } = $props();
</script>

{#if herramienta === "puertas"}
  <svg width={tam} height={tam} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
    <!-- Los dos trozos de muro a los lados del hueco -->
    <rect x="2.5" y="19" width="3" height="3" />
    <rect x="18.5" y="19" width="3" height="3" />
    <!-- La hoja, abierta, y el arco que barre al abrirse -->
    <rect x="5" y="3" width="2" height="16" />
    <path d="M7 3 A 12 12 0 0 1 19 15 L 19 19" stroke-linecap="round" />
  </svg>
{:else if herramienta === "muros"}
  <svg width={tam} height={tam} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
    <!-- Un trozo de muro: una barra gruesa, centrada -->
    <rect x="9" y="3" width="6" height="18" rx="0.5" />
  </svg>
{:else if herramienta === "inicial"}
  <svg width={tam} height={tam} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <!-- El marco de la puerta y la flecha que entra -->
    <path d="M13 4 H20 V20 H13" />
    <path d="M3 12 H15 M11 8 L15 12 L11 16" />
  </svg>
{:else if herramienta === "decorado"}
  <svg width={tam} height={tam} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" aria-hidden="true">
    <g transform="rotate(-12 12 12)">
      <rect x="4" y="5" width="16" height="14" rx="1" />
      <path d="M4 17 L10 11 L14 15 L16 13 L20 17" />
      <circle cx="15.5" cy="9" r="1.6" />
    </g>
  </svg>
{:else}
  {icono}
{/if}
