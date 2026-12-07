<!-- src/routes/componentes/panel-derecho/ParametrosHerramienta.svelte -->
<!-- En el modo creador ocupa el sitio de «INSTANCIAS» (mientras se dibuja una mazmorra las fichas no importan): los parámetros de la
     herramienta elegida en la barra (color, opacidad, grosor, radio) o, con Selección, el estilo común de lo elegido (como el
     formato de un texto en Word: «varios» si no coincide). Arrastrar un control se ve al momento; al soltarlo se guarda, y la
     selección se queda para hacer otro cambio. Debajo, los ajustes de la mazmorra del mapa. Con la herramienta Decorado, el tamaño,
     el giro, la opacidad y el orden de los decorados elegidos y, debajo, el banco de decoraciones. -->
<script lang="ts">
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { partida } from "$lib/partida.svelte";
  import { HERRAMIENTAS, modoCreador } from "$lib/modoCreador.svelte";
  import { MAX_GROSOR_MURO, MAX_LADO_DECORADO, MAX_RADIO_LUZ, MIN_LADO_DECORADO, haySeleccion } from "$lib/mazmorra";
  import IconoHerramienta from "../comunes/IconoHerramienta.svelte";
  import BancoDecoraciones from "./BancoDecoraciones.svelte";
  import SelectorColor from "../comunes/SelectorColor.svelte";

  const herramienta = $derived(HERRAMIENTAS.find((h) => h.id === modoCreador.herramienta) ?? HERRAMIENTAS[0]);
  const controles = $derived(modoCreador.controles);
  const seleccion = $derived(modoCreador.seleccion);
  const hayElegido = $derived(haySeleccion(seleccion));
  const mazmorra = $derived(partida.mapaActual?.mazmorra ?? null);
  const explorado = $derived((mazmorra?.explorado ?? []).reduce((n, [, x0, x1]) => n + Math.max(0, x1 - x0 + 1), 0));
  const sinControles = $derived(!controles.ver.color && !controles.ver.opacidad && !controles.ver.grosor && !controles.ver.radio);

  const valorDe = (e: Event) => (e.currentTarget as HTMLInputElement).value;
  const numeroDe = (e: Event) => Number(valorDe(e));
  /** Un campo numérico vacío no es 0: no cambia nada. */
  const numeroODe = (e: Event) => (valorDe(e).trim() === "" ? NaN : numeroDe(e));
  const estiloDecorados = $derived(modoCreador.estiloDecorados);
  const nDecorados = $derived(seleccion.decorados.size);
</script>

{#snippet controlesDecorados()}
  {@const est = estiloDecorados}
  <div class="apartado-estilo">DECORADOS <span class="cantidad">{nDecorados}</span></div>
  <div class="fila">
    <label for="creador-deco-ancho">Ancho</label>
    <input
      id="creador-deco-ancho" type="number" min={MIN_LADO_DECORADO} max={MAX_LADO_DECORADO} step="0.1"
      value={est.ancho ?? ""} placeholder="varios"
      oninput={(e) => modoCreador.previsualizarDecorado("ancho", numeroODe(e))}
      onchange={(e) => modoCreador.cambiarDecorado("ancho", numeroODe(e))}
    />
    <span class="unidad">casillas</span>
  </div>
  <div class="fila">
    <label for="creador-deco-alto">Alto</label>
    <input
      id="creador-deco-alto" type="number" min={MIN_LADO_DECORADO} max={MAX_LADO_DECORADO} step="0.1"
      value={est.alto ?? ""} placeholder="varios"
      oninput={(e) => modoCreador.previsualizarDecorado("alto", numeroODe(e))}
      onchange={(e) => modoCreador.cambiarDecorado("alto", numeroODe(e))}
    />
    <span class="unidad">casillas</span>
  </div>
  <label class="casilla" title={ayuda("Al cambiar el ancho, el alto lo acompaña (y al revés), también con las asas del mapa. Con Mayús pulsado se mantiene solo mientras arrastras")}>
    <input type="checkbox" bind:checked={modoCreador.proporcionFija} /> Mantener la proporción
  </label>
  <div class="fila">
    <label for="creador-deco-giro">Rotación</label>
    <input
      id="creador-deco-giro" type="number" min="0" max="359.9" step="1"
      value={est.rotacion ?? ""} placeholder="varios"
      oninput={(e) => modoCreador.previsualizarDecorado("rotacion", numeroODe(e))}
      onchange={(e) => modoCreador.cambiarDecorado("rotacion", numeroODe(e))}
    />
    <button class="mini" title={ayuda("Girar 90° a la izquierda")} onclick={() => modoCreador.girarDecorados(-90)}>⟲</button>
    <button class="mini" title={ayuda("Girar 90° a la derecha")} onclick={() => modoCreador.girarDecorados(90)}>⟳</button>
  </div>
  <div class="fila">
    <label for="creador-deco-opacidad">Opacidad</label>
    <input
      id="creador-deco-opacidad" type="range" min="0" max="1" step="0.05"
      value={est.opacidad === null ? 1 : est.opacidad / 255}
      oninput={(e) => modoCreador.previsualizarDecorado("opacidad", numeroDe(e))}
      onchange={(e) => modoCreador.cambiarDecorado("opacidad", numeroDe(e))}
    />
    <span class="porcentaje">{est.opacidad === null ? "varios" : `${Math.round((est.opacidad / 255) * 100)}%`}</span>
  </div>
  <div class="fila botones">
    <button class="olvidar" title={ayuda("Encima de los demás decorados")} onclick={() => modoCreador.ordenarDecorados(true)}>Al frente</button>
    <button class="olvidar" title={ayuda("Debajo de los demás decorados")} onclick={() => modoCreador.ordenarDecorados(false)}>Al fondo</button>
  </div>
{/snippet}

<div class="parametros-herramienta">
  <div class="cabecera">
    <span class="titulo-mini">HERRAMIENTA</span>
  </div>

  <div class="contenido" class:compacto={herramienta.id === "decorado"}>
    <div class="nombre">
      <span class="icono"><IconoHerramienta herramienta={herramienta.id} icono={herramienta.icono} tam={20} /></span>
      <span>{herramienta.nombre}</span>
    </div>
    <p class="ayuda-herramienta">{herramienta.ayuda}</p>

    {#if herramienta.id === "seleccion"}
      {#if !hayElegido}
        <p class="pista">Elige muros, puertas, luces o casillas de suelo u oscuras para cambiar su estilo. Clic derecho sobre lo elegido para moverlo.</p>
      {/if}
      <!-- Una sección por cada tipo de cosa elegida: cada una cambia solo lo suyo -->
      {#each modoCreador.secciones as sec (sec.tipo)}
        {#if sec.tipo === "decorados"}
          {@render controlesDecorados()}
        {:else if sec.tipo !== "oscuridad"}
          {@const tipo = sec.tipo}
          <div class="apartado-estilo">{sec.titulo.toUpperCase()} <span class="cantidad">{sec.cantidad}</span></div>
          {#if sec.ver.color}
            <div class="fila">
              <label for={`creador-${tipo}-color`}>Color</label>
              <SelectorColor
                id={`creador-${tipo}-color`}
                varios={sec.color === null}
                value={sec.color ?? "#808080"}
                titulo={sec.color === null ? "Varios colores: elige uno para ponérselo a todo" : undefined}
                oninput={(hex) => modoCreador.previsualizar("color", hex, tipo)}
                onchange={(hex) => modoCreador.cambiar("color", hex, tipo)}
              />
              {#if sec.color === null}<span class="varios-texto">varios</span>{/if}
            </div>
          {/if}
          {#if sec.ver.opacidad}
            <div class="fila">
              <label for={`creador-${tipo}-opacidad`}>Opacidad</label>
              <input
                id={`creador-${tipo}-opacidad`}
                type="range"
                min="0"
                max="1"
                step="0.05"
                value={sec.opacidad ?? 1}
                oninput={(e) => modoCreador.previsualizar("opacidad", numeroDe(e), tipo)}
                onchange={(e) => modoCreador.cambiar("opacidad", numeroDe(e), tipo)}
              />
              <span class="porcentaje">{sec.opacidad === null ? "varios" : `${Math.round(sec.opacidad * 100)}%`}</span>
            </div>
          {/if}
          {#if sec.ver.grosor}
            <div class="fila">
              <label for={`creador-${tipo}-grosor`}>Grosor</label>
              <input
                id={`creador-${tipo}-grosor`}
                type="number"
                min="1"
                max={MAX_GROSOR_MURO}
                value={sec.grosor ?? ""}
                placeholder="varios"
                oninput={(e) => modoCreador.previsualizar("grosor", numeroDe(e), tipo)}
                onchange={(e) => modoCreador.cambiar("grosor", numeroDe(e), tipo)}
              />
              <span class="unidad">px</span>
            </div>
          {/if}
          {#if sec.ver.radio}
            <div class="fila">
              <label for={`creador-${tipo}-radio`}>Radio</label>
              <input
                id={`creador-${tipo}-radio`}
                type="number"
                min="1"
                max={MAX_RADIO_LUZ}
                value={sec.radio ?? ""}
                placeholder="varios"
                oninput={(e) => modoCreador.previsualizar("radio", numeroDe(e), tipo)}
                onchange={(e) => modoCreador.cambiar("radio", numeroDe(e), tipo)}
              />
              <span class="unidad" title={ayuda("Una casilla es un metro")}>m</span>
            </div>
          {/if}
        {:else}
          <div class="apartado-estilo">{sec.titulo.toUpperCase()} <span class="cantidad">{sec.cantidad}</span></div>
          <p class="pista">Las casillas oscuras no tienen estilo: se pueden mover o borrar.</p>
        {/if}
      {/each}
    {/if}

    {#if modoCreador.dosEstilos}
      <div class="apartado-estilo">SUELO</div>
      <div class="fila">
        <label for="creador-suelo-color">Color</label>
        <SelectorColor id="creador-suelo-color" value={modoCreador.estiloSuelo.color} oninput={(hex) => modoCreador.ponerEstiloDe("suelo", "color", hex)} />
      </div>
      <div class="fila">
        <label for="creador-suelo-opacidad">Opacidad</label>
        <input
          id="creador-suelo-opacidad"
          type="range"
          min="0"
          max="1"
          step="0.05"
          value={modoCreador.estiloSuelo.opacidad}
          title={ayuda("Con transparencia se ve la imagen del mapa debajo. Los muros siempre son opacos")}
          oninput={(e) => modoCreador.ponerEstiloDe("suelo", "opacidad", numeroDe(e))}
        />
        <span class="porcentaje">{Math.round(modoCreador.estiloSuelo.opacidad * 100)}%</span>
      </div>
      <div class="apartado-estilo">MUROS</div>
      <div class="fila">
        <label for="creador-muro-color">Color</label>
        <SelectorColor id="creador-muro-color" value={modoCreador.estiloMuro.color} oninput={(hex) => modoCreador.ponerEstiloDe("muro", "color", hex)} />
      </div>
      <div class="fila">
        <label for="creador-muro-grosor">Grosor</label>
        <input
          id="creador-muro-grosor"
          type="number"
          min="1"
          max={MAX_GROSOR_MURO}
          value={modoCreador.estiloMuro.grosor}
          oninput={(e) => modoCreador.ponerEstiloDe("muro", "grosor", numeroDe(e))}
        />
        <span class="unidad">px</span>
      </div>
    {:else if herramienta.id !== "seleccion"}
    {#if controles.ver.color}
      <div class="fila">
        <label for="creador-color">Color</label>
        <SelectorColor
          id="creador-color"
          varios={controles.color === null}
          value={controles.color ?? "#808080"}
          titulo={controles.color === null ? "Varios colores: elige uno para ponérselo a todo lo seleccionado" : undefined}
          oninput={(hex) => modoCreador.previsualizar("color", hex)}
          onchange={(hex) => modoCreador.cambiar("color", hex)}
        />
        {#if controles.color === null}<span class="varios-texto">varios</span>{/if}
      </div>
    {/if}
    {#if controles.ver.opacidad}
      <div class="fila">
        <label for="creador-opacidad">Opacidad</label>
        <input
          id="creador-opacidad"
          type="range"
          min="0"
          max="1"
          step="0.05"
          value={controles.opacidad ?? 1}
          title={ayuda("Solo del suelo: con transparencia se ve la imagen del mapa debajo. Los muros siempre son opacos")}
          oninput={(e) => modoCreador.previsualizar("opacidad", numeroDe(e))}
          onchange={(e) => modoCreador.cambiar("opacidad", numeroDe(e))}
        />
        <span class="porcentaje">{controles.opacidad === null ? "varios" : `${Math.round(controles.opacidad * 100)}%`}</span>
      </div>
    {/if}
    {#if controles.ver.grosor}
      <div class="fila">
        <label for="creador-grosor">Grosor</label>
        <input
          id="creador-grosor"
          type="number"
          min="1"
          max={MAX_GROSOR_MURO}
          value={controles.grosor ?? ""}
          placeholder="varios"
          oninput={(e) => modoCreador.previsualizar("grosor", numeroDe(e))}
          onchange={(e) => modoCreador.cambiar("grosor", numeroDe(e))}
        />
        <span class="unidad">px</span>
      </div>
    {/if}
    {#if controles.ver.radio}
      <div class="fila">
        <label for="creador-radio">Radio</label>
        <input
          id="creador-radio"
          type="number"
          min="1"
          max={MAX_RADIO_LUZ}
          value={controles.radio ?? ""}
          placeholder="varios"
          oninput={(e) => modoCreador.previsualizar("radio", numeroDe(e))}
          onchange={(e) => modoCreador.cambiar("radio", numeroDe(e))}
        />
        <span class="unidad" title={ayuda("Una casilla es un metro")}>m</span>
      </div>
    {/if}
    {/if}

    {#if herramienta.id === "decorado"}
      {#if nDecorados}
        {@render controlesDecorados()}
      {:else}
        <p class="pista">Haz clic en un decorado del mapa para cambiar su tamaño, giro u opacidad.</p>
      {/if}
    {:else if sinControles && herramienta.id !== "seleccion"}
      <p class="pista">Esta herramienta no tiene parámetros.</p>
    {/if}

    {#if (herramienta.id === "seleccion" && hayElegido) || (herramienta.id === "decorado" && nDecorados)}
      <button class="borrar" title={ayuda("Atajo: Supr")} onclick={() => modoCreador.borrarSeleccion()}>Borrar selección</button>
    {/if}

    <div class="apartado">MAPA</div>
    <label
      class="casilla"
      title={ayuda("Lo que no es mazmorra se ve negro, como si no existiera. Dentro, el suelo con transparencia deja ver la imagen del mapa")}
    >
      <input type="checkbox" checked={mazmorra?.ocultar_fuera ?? false} onchange={(e) => modoCreador.cambiarOcultarFuera((e.currentTarget as HTMLInputElement).checked)} />
      Fuera de la mazmorra, negro
    </label>
    <div class="fila-explorado">
      <span class="pista">Explorado: {explorado} casillas</span>
      <button
        class="olvidar"
        disabled={explorado === 0}
        title={ayuda("Los jugadores vuelven a ver solo la zona inicial y lo que ven ahora sus fichas (Ctrl+Z lo deshace)")}
        onclick={() => modoCreador.olvidarExplorado()}>Olvidar lo explorado</button
      >
    </div>
  </div>
  {#if herramienta.id === "decorado"}
    <BancoDecoraciones />
  {/if}
</div>

<style>
  .parametros-herramienta { display: flex; flex-direction: column; gap: 6px; height: 100%; min-height: 0; color: #d4d4d8; }
  /* Con el banco de decoraciones debajo: los parámetros ocupan lo justo (como mucho la mitad) y el banco el resto */
  .contenido.compacto { flex: 0 1 auto; max-height: 55%; }
  .botones { gap: 6px; }
  .mini {
    background: #27272a; color: #d4d4d8; border: 1px solid #3f3f46; border-radius: 4px; padding: 0 6px; cursor: pointer; font-size: 13px;
  }
  .cabecera { display: flex; justify-content: space-between; align-items: center; margin-bottom: 3px; }
  .titulo-mini { font-size: 10px; font-weight: bold; color: #71717a; display: block; }
  .contenido {
    flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 7px;
    background: #18181b; border: 1px solid #27272a; border-radius: 6px; padding: 8px;
  }
  .nombre { display: flex; align-items: center; gap: 10px; font-size: 13px; font-weight: 600; color: #f4f4f5; }
  /* Con el mismo recuadro que su botón de la barra, para que no parezca una caja de colisión */
  .icono {
    width: 36px; height: 34px; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center; font-size: 19px;
    background: #18181b; color: #e4e4e7; border: 1px solid #3f3f46; border-radius: 4px;
  }
  .ayuda-herramienta { margin: 0; font-size: 11px; line-height: 1.35; color: #a1a1aa; }
  .fila { display: flex; align-items: center; gap: 6px; }
  .fila label { width: 74px; flex-shrink: 0; color: #a1a1aa; }
  .fila input[type="range"] { flex: 1; min-width: 0; }
  .fila input[type="number"] {
    width: 58px; background: #0f0f11; color: white; border: 1px solid #52525b; border-radius: 4px; padding: 2px 4px;
  }
  .porcentaje { min-width: 36px; text-align: right; }
  .unidad, .varios-texto { color: #a1a1aa; }
  .apartado-estilo { font-size: 10px; font-weight: bold; color: #71717a; margin-top: 2px; }
  .cantidad { margin-left: 4px; background: #1e3a5f; border: 1px solid #38bdf8; border-radius: 10px; padding: 0 6px; color: #e0f2fe; font-weight: normal; }
  .pista { margin: 0; font-size: 11px; color: #71717a; }
  /* Varios colores seleccionados: la muestra sale rayada, sin ningún color concreto */
  .borrar {
    align-self: flex-start; background: #3f1d1d; color: #fecaca; border: 1px solid #7f1d1d; border-radius: 4px;
    padding: 3px 10px; cursor: pointer; font-size: 12px;
  }
  .borrar:hover { background: #5b2323; }
  .apartado { margin-top: 4px; padding-top: 6px; border-top: 1px solid #27272a; font-size: 10px; font-weight: bold; color: #71717a; }
  .casilla { display: flex; align-items: center; gap: 5px; cursor: pointer; }
  .fila-explorado { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
  .olvidar {
    background: #27272a; color: #d4d4d8; border: 1px solid #3f3f46; border-radius: 4px; padding: 2px 8px; cursor: pointer; font-size: 11px;
  }
  .olvidar:disabled { opacity: 0.45; cursor: default; }
</style>
