<!-- src/routes/componentes/comunes/DivisorPanel.svelte -->
<!-- El tirador del borde interior de una barra lateral: arrastrarlo cambia su ancho (se recuerda), doble clic lo devuelve al de serie. -->
<script lang="ts">
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { panelesLaterales, type LadoPanel } from "$lib/panelesLaterales.svelte";

  let { lado }: { lado: LadoPanel } = $props();

  function empezar(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const t = e.currentTarget as HTMLElement;
    const inicio = { x: e.clientX, ancho: panelesLaterales.ancho(lado) };
    // La izquierda crece al ir el ratón a la derecha; la derecha, al ir a la izquierda
    const signo = lado === "izquierdo" ? 1 : -1;
    t.setPointerCapture(e.pointerId);
    panelesLaterales.arrastrando = true;
    const mover = (ev: PointerEvent) => panelesLaterales.poner(lado, inicio.ancho + signo * (ev.clientX - inicio.x));
    const soltar = () => {
      panelesLaterales.arrastrando = false;
      panelesLaterales.poner(lado, panelesLaterales.ancho(lado), true);
      t.removeEventListener("pointermove", mover);
      t.removeEventListener("pointerup", soltar);
      t.removeEventListener("pointercancel", soltar);
    };
    t.addEventListener("pointermove", mover);
    t.addEventListener("pointerup", soltar);
    t.addEventListener("pointercancel", soltar);
  }
</script>

<div
  class="divisor {lado}"
  role="separator"
  aria-orientation="vertical"
  title={ayuda("Arrastrar: cambiar el ancho de la barra\nDoble clic: ancho original")}
  onpointerdown={empezar}
  ondblclick={() => panelesLaterales.restablecer(lado)}
></div>

<style>
  .divisor {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 6px;
    cursor: ew-resize;
    z-index: 5;
    touch-action: none;
  }
  /* Pegado al borde que da al tablero: la barra de la izquierda por su derecha y la de la derecha por su izquierda */
  .izquierdo { right: -3px; }
  .derecho { left: -3px; }
</style>
