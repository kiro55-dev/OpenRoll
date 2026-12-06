<!-- src/routes/componentes/panel-derecho/ParametrosHerramienta.svelte -->
<!-- En el modo creador ocupa el sitio de «INSTANCIAS» (mientras se dibuja una mazmorra las fichas no importan): los parámetros de la
     herramienta elegida en la barra (color, opacidad, grosor, radio) o, con Selección, el estilo común de lo elegido (como el
     formato de un texto en Word: «varios» si no coincide). Arrastrar un control se ve al momento; al soltarlo se guarda, y la
     selección se queda para hacer otro cambio. Debajo, los ajustes de la mazmorra del mapa. -->
<script lang="ts">
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { partida } from "$lib/partida.svelte";
  import { HERRAMIENTAS, modoCreador } from "$lib/modoCreador.svelte";
  import { MAX_GROSOR_MURO, MAX_RADIO_LUZ, haySeleccion } from "$lib/mazmorra";
  import IconoHerramienta from "../comunes/IconoHerramienta.svelte";

  const herramienta = $derived(HERRAMIENTAS.find((h) => h.id === modoCreador.herramienta) ?? HERRAMIENTAS[0]);
  const controles = $derived(modoCreador.controles);
  const seleccion = $derived(modoCreador.seleccion);
  const hayElegido = $derived(haySeleccion(seleccion));
  const mazmorra = $derived(partida.mapaActual?.mazmorra ?? null);
  const explorado = $derived((mazmorra?.explorado ?? []).reduce((n, [, x0, x1]) => n + Math.max(0, x1 - x0 + 1), 0));
  const sinControles = $derived(!controles.ver.color && !controles.ver.opacidad && !controles.ver.grosor && !controles.ver.radio);

  const valorDe = (e: Event) => (e.currentTarget as HTMLInputElement).value;
  const numeroDe = (e: Event) => Number(valorDe(e));
</script>

<div class="parametros-herramienta">
  <div class="cabecera">
    <span class="titulo-mini">HERRAMIENTA</span>
  </div>

  <div class="contenido">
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
        {#if sec.tipo !== "oscuridad"}
          {@const tipo = sec.tipo}
          <div class="apartado-estilo">{sec.titulo.toUpperCase()} <span class="cantidad">{sec.cantidad}</span></div>
          {#if sec.ver.color}
            <div class="fila">
              <label for={`creador-${tipo}-color`}>Color</label>
              <input
                id={`creador-${tipo}-color`}
                type="color"
                class:varios={sec.color === null}
                value={sec.color ?? "#808080"}
                title={sec.color === null ? "Varios colores: elige uno para ponérselo a todo" : undefined}
                oninput={(e) => modoCreador.previsualizar("color", valorDe(e), tipo)}
                onchange={(e) => modoCreador.cambiar("color", valorDe(e), tipo)}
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
        <input id="creador-suelo-color" type="color" value={modoCreador.estiloSuelo.color} oninput={(e) => modoCreador.ponerEstiloDe("suelo", "color", valorDe(e))} />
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
        <input id="creador-muro-color" type="color" value={modoCreador.estiloMuro.color} oninput={(e) => modoCreador.ponerEstiloDe("muro", "color", valorDe(e))} />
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
        <input
          id="creador-color"
          type="color"
          class:varios={controles.color === null}
          value={controles.color ?? "#808080"}
          title={controles.color === null ? "Varios colores: elige uno para ponérselo a todo lo seleccionado" : undefined}
          oninput={(e) => modoCreador.previsualizar("color", valorDe(e))}
          onchange={(e) => modoCreador.cambiar("color", valorDe(e))}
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

    {#if sinControles && herramienta.id !== "seleccion"}
      <p class="pista">Esta herramienta no tiene parámetros.</p>
    {/if}

    {#if herramienta.id === "seleccion" && hayElegido}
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
</div>

<style>
  .parametros-herramienta { display: flex; flex-direction: column; height: 100%; min-height: 0; color: #d4d4d8; }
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
  input[type="color"].varios { background: repeating-linear-gradient(45deg, #52525b 0 4px, #27272a 4px 8px); }
  input[type="color"].varios::-webkit-color-swatch { opacity: 0; }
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
