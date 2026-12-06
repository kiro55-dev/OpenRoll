<!-- src/routes/componentes/comunes/SelectorColor.svelte -->
<!-- El selector de color del programa (en lugar del `input type="color"` del navegador, cuyo desplegable HEX/RGB/HSL no se puede fijar):
     una muestra que abre una ventanita con el cuadro de saturación y brillo, la barra de tono y los valores R, G, B y HEX, que se pueden
     escribir por separado. Va con los mismos eventos que el input: `oninput` en cada cambio (mientras se arrastra o se teclea) y `onchange`
     una sola vez al soltar o al confirmar un campo. El valor es siempre `#rrggbb`. La ventana cuelga del <body> (ningún overflow la recorta)
     y se cierra con Escape o pulsando fuera. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { aHex, deHex } from "$lib/colorMarca";
  import { hsvDeRgb, rgbDeHsv, type Hsv } from "$lib/colorSelector";

  let {
    value = $bindable("#808080"),
    oninput,
    onchange,
    varios = false,
    disabled = false,
    id,
    titulo,
    etiqueta = "Color"
  }: {
    value?: string;
    oninput?: (hex: string) => void;
    onchange?: (hex: string) => void;
    /** Hay varios colores (una selección mixta): la muestra va a rayas hasta que se elige uno. */
    varios?: boolean;
    disabled?: boolean;
    id?: string;
    titulo?: string;
    etiqueta?: string;
  } = $props();

  const ANCHO = 236;
  const ALTO = 268;

  let boton: HTMLButtonElement | null = $state(null);
  let panel: HTMLDivElement | null = $state(null);
  let abierto = $state(false);
  let caja = $state({ left: 0, top: 0 });
  let hsv = $state<Hsv>({ h: 0, s: 0, v: 0.5 });
  let arrastrando = $state<"sv" | "tono" | null>(null);
  /** Hay un `input` emitido sin su `change` todavía. */
  let pendiente = false;
  let editandoHex = $state(false);
  let textoHex = $state("");

  const rgb = $derived(rgbDeHsv(hsv.h, hsv.s, hsv.v));
  const hex = $derived(aHex(rgb));

  // El valor que llega de fuera manda; un gris no tiene tono, así que solo se recalcula si de verdad es otro color
  $effect(() => {
    const c = deHex(value ?? "");
    if (c && aHex(c) !== untrack(() => hex)) hsv = hsvDeRgb(c[0], c[1], c[2]);
  });
  $effect(() => {
    if (!editandoHex) textoHex = hex.toUpperCase();
  });

  function emitir(tipo: "input" | "change") {
    if (tipo === "input") {
      pendiente = true;
      value = hex;
      oninput?.(hex);
    } else if (pendiente) {
      pendiente = false;
      onchange?.(hex);
    }
  }

  function aplicarRgb(c: readonly number[]) {
    const n = hsvDeRgb(c[0], c[1], c[2]);
    hsv = { h: n.s === 0 ? hsv.h : n.h, s: n.s, v: n.v };
  }

  function ponerCanal(i: number, texto: string) {
    if (texto.trim() === "") return;
    const n = Math.round(Number(texto));
    if (!Number.isFinite(n)) return;
    const c = [...rgb];
    c[i] = Math.min(255, Math.max(0, n));
    aplicarRgb(c);
    emitir("input");
  }

  function escribirHex(texto: string) {
    textoHex = texto;
    // En vivo solo con los 6 dígitos (con 3 se aplica al confirmar: «#ff8» es solo el camino a «#ff8800»)
    if (/^#?[0-9a-f]{6}$/i.test(texto.trim())) {
      aplicarRgb(deHex(texto)!);
      emitir("input");
    }
  }

  function confirmarHex() {
    editandoHex = false;
    const c = deHex(textoHex);
    if (c) {
      if (aHex(c) !== hex) {
        aplicarRgb(c);
        emitir("input");
      }
      emitir("change");
    }
    textoHex = hex.toUpperCase(); // uno que no vale vuelve al color de ahora
  }

  const limitar01 = (x: number) => Math.min(1, Math.max(0, x));

  function mover(e: PointerEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    if (arrastrando === "sv") {
      hsv = { ...hsv, s: limitar01((e.clientX - r.left) / r.width), v: 1 - limitar01((e.clientY - r.top) / r.height) };
    } else if (arrastrando === "tono") {
      hsv = { ...hsv, h: limitar01((e.clientX - r.left) / r.width) * 360 };
    } else return;
    emitir("input");
  }
  function pulsar(e: PointerEvent, que: "sv" | "tono") {
    if (e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    arrastrando = que;
    mover(e);
  }
  function soltar() {
    if (!arrastrando) return;
    arrastrando = null;
    emitir("change");
  }

  function abrir() {
    if (disabled || !boton) return;
    const r = boton.getBoundingClientRect();
    const left = Math.max(8, Math.min(window.innerWidth - ANCHO - 8, r.left));
    let top = r.bottom + 4;
    if (top + ALTO > window.innerHeight - 8) top = Math.max(8, r.top - ALTO - 4);
    caja = { left, top };
    abierto = true;
  }

  function cerrar() {
    if (!abierto) return;
    // Un campo a medio escribir se confirma antes (su `change` salta al perder el foco)
    if (panel?.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
    abierto = false;
    pendiente = false;
    boton?.focus({ preventScroll: true });
  }

  // Mientras está abierto: Escape cierra solo esto, y pulsar fuera también
  $effect(() => {
    if (!abierto) return;
    const alTeclear = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      cerrar();
    };
    const alPulsarFuera = (e: PointerEvent) => {
      const t = e.target as Node | null;
      if (t && (panel?.contains(t) || boton?.contains(t))) return;
      cerrar();
    };
    window.addEventListener("keydown", alTeclear, true);
    window.addEventListener("pointerdown", alPulsarFuera, true);
    return () => {
      window.removeEventListener("keydown", alTeclear, true);
      window.removeEventListener("pointerdown", alPulsarFuera, true);
    };
  });

  function enBody(nodo: HTMLElement) {
    document.body.appendChild(nodo);
    return { destroy: () => nodo.remove() };
  }

  const enter = (e: KeyboardEvent) => {
    if (e.key === "Enter") (e.currentTarget as HTMLElement).blur();
  };
</script>

<button
  {id}
  bind:this={boton}
  type="button"
  class="muestra"
  class:varios
  {disabled}
  aria-label={etiqueta}
  aria-haspopup="dialog"
  aria-expanded={abierto}
  title={ayuda(titulo)}
  style:--color={varios ? null : (value ?? hex)}
  onclick={() => (abierto ? cerrar() : abrir())}
></button>

{#if abierto}
  <div
    class="panel"
    use:enBody
    bind:this={panel}
    data-selector-color
    data-conserva-foco
    role="dialog"
    aria-label={etiqueta}
    style:left="{caja.left}px"
    style:top="{caja.top}px"
    style:width="{ANCHO}px"
  >
    <!-- Cuadro de saturación (a la derecha) y brillo (hacia arriba) del tono elegido -->
    <div
      class="sv"
      style:--tono="hsl({hsv.h} 100% 50%)"
      role="slider"
      tabindex="-1"
      aria-label="Saturación y brillo"
      aria-valuenow={Math.round(hsv.s * 100)}
      onpointerdown={(e) => pulsar(e, "sv")}
      onpointermove={mover}
      onpointerup={soltar}
      onpointercancel={soltar}
    >
      <span class="tirador" style:left="{hsv.s * 100}%" style:top="{(1 - hsv.v) * 100}%" style:background={hex}></span>
    </div>

    <div
      class="tono"
      role="slider"
      tabindex="-1"
      aria-label="Tono"
      aria-valuenow={Math.round(hsv.h)}
      onpointerdown={(e) => pulsar(e, "tono")}
      onpointermove={mover}
      onpointerup={soltar}
      onpointercancel={soltar}
    >
      <span class="tirador" style:left="{(hsv.h / 360) * 100}%" style:background="hsl({hsv.h} 100% 50%)"></span>
    </div>

    <div class="valores">
      {#each ["R", "G", "B"] as canal, i}
        <label class="campo">
          <span>{canal}</span>
          <input
            type="number"
            min="0"
            max="255"
            value={rgb[i]}
            aria-label={`Canal ${canal}`}
            oninput={(e) => ponerCanal(i, e.currentTarget.value)}
            onchange={() => emitir("change")}
            onkeydown={enter}
          />
        </label>
      {/each}
      <label class="campo hex">
        <span>HEX</span>
        <input
          type="text"
          spellcheck="false"
          maxlength="7"
          value={textoHex}
          aria-label="Código hexadecimal"
          onfocus={() => (editandoHex = true)}
          oninput={(e) => escribirHex(e.currentTarget.value)}
          onchange={confirmarHex}
          onblur={confirmarHex}
          onkeydown={enter}
        />
      </label>
    </div>
  </div>
{/if}

<style>
  .muestra {
    width: 26px; height: 20px; padding: 0; box-sizing: border-box; flex-shrink: 0; cursor: pointer;
    border: 1px solid #3f3f46; border-radius: 3px; background: var(--color, #808080);
  }
  .muestra:hover:not(:disabled) { border-color: #71717a; }
  .muestra:disabled { opacity: 0.5; cursor: default; }
  .muestra.varios { background: repeating-linear-gradient(45deg, #52525b 0 4px, #27272a 4px 8px); }

  .panel {
    position: fixed; z-index: 10000; box-sizing: border-box; padding: 10px;
    display: flex; flex-direction: column; gap: 10px;
    background: #18181b; border: 1px solid #3f3f46; border-radius: 6px; color: #e4e4e7;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.6); font-size: 12px; user-select: none;
  }
  .sv {
    position: relative; height: 140px; border-radius: 4px; cursor: crosshair; touch-action: none;
    background: linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, var(--tono));
  }
  .tono {
    position: relative; height: 12px; border-radius: 6px; cursor: pointer; touch-action: none;
    background: linear-gradient(to right, #f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00);
  }
  .tirador {
    position: absolute; width: 12px; height: 12px; box-sizing: border-box; border-radius: 50%;
    border: 2px solid #fff; box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.6); transform: translate(-50%, -50%); pointer-events: none;
  }
  .tono .tirador { top: 50%; }

  .valores { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px 6px; }
  .campo { display: flex; flex-direction: column; gap: 3px; color: #a1a1aa; font-size: 11px; }
  .campo.hex { grid-column: 1 / -1; }
  .campo input {
    width: 100%; box-sizing: border-box; padding: 3px 5px; background: #09090b; color: #fafafa;
    border: 1px solid #3f3f46; border-radius: 3px; font-size: 12px; font-family: inherit;
  }
  .campo input:focus { border-color: #3b82f6; outline: none; }
  .campo.hex input { text-transform: uppercase; }
</style>
