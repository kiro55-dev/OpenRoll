<!-- src/routes/componentes/Tablero.svelte -->
<script>
  import { ayuda } from "$lib/ajustesVista.svelte";
  import { onMount, untrack, onDestroy } from 'svelte';
  import { urlDeImagen } from '$lib/imagenes';
  import { conversionImagen } from "$lib/conversionImagen.svelte";
  import TextoConvirtiendo from "./comunes/TextoConvirtiendo.svelte";
  import {
    rejillaDe, pantallaAMundo, mundoAPantalla, casillaEn, casillaMasCercana, extenderRecorrido, origenAlSoltar,
    disposicionEnCuadricula, desplazarGrupo, ladosInstancia, rectanguloDe
  } from '$lib/tablero';
  import { esJugador } from '$lib/modo';
  import { partida, numeroDe, veParametro } from '$lib/partida.svelte';
  import { arrastre, baseDe, ladosDeEntidad, instanciasArrastradas } from '$lib/arrastreFicha.svelte';
  import { miniaturas } from '$lib/miniaturas.svelte';
  import { arrastreJugador } from '$lib/arrastreJugador.svelte';
  import { arrastreAjeno } from '$lib/arrastreAjeno.svelte';
  import {
    fichasDelMapa, fichaEnPunto, fichasEnRectangulo, dibujarFormas, rectanguloFicha, vistaFicha, fotoAnimada
  } from '$lib/fichasTablero';
  import FichaTablero from './FichaTablero.svelte';
  import { dibujarPing, dibujarRecorrido, pingVivo } from '$lib/marcasTablero';
  import { apuntarArea } from '$lib/apuntarArea.svelte';
  import { modoCreador } from '$lib/modoCreador.svelte';
  import { haySeleccion, puertaEn, tieneCandado } from '$lib/mazmorra';
  import { zonaSoltar, esImagenArrastrada } from '$lib/arrastreSO';
  import { dibujarMazmorra, dibujarSuelo } from '$lib/dibujoMazmorra';
  import { decoraciones } from '$lib/decoraciones.svelte';
  import { decoradoEnPx, ordenDeDibujo } from '$lib/mazmorra';
  import { vistaJugador, comoJugador } from '$lib/vistaJugador.svelte';
  import { dibujarZona } from '$lib/fichasTablero';
  import { extremosArea } from '$lib/tablero';
  import { ajustesVista } from '$lib/ajustesVista.svelte';
  import { RecorridosAjenos } from '$lib/recorridosAjenos';
  import { destinoDeLaFlecha, enterEsDelTablero } from '$lib/moverConFlecha';
  import {
    alRecibirAviso, enviarAviso, avisoPing, avisoRecorrido, avisoRecorridoBorrado, avisoArrastre, avisoArrastreFin
  } from '$lib/avisosTablero';

  /** @type {{ mapa?: any, rejilla?: any }} */
  let {
    mapa = { ancho: 1000, alto: 1000, url_imagen_fondo: '' },
    rejilla = { visible: true, tamano: 40, color: '#ffffff', grosor: 1, opacidad: 0.3 }
  } = $props();

  // Por debajo de este tamaño en pantalla (px) la rejilla no se dibuja: no se ve y solo molesta.
  const PASO_MIN_PX = 5;
  const ZOOM_MIN = 0.1;
  const ZOOM_MAX = 8;

  // Elementos del DOM (solo se usan desde funciones, no hace falta que sean reactivos)
  /** @type {HTMLDivElement} */
  let contenedor;
  /** @type {HTMLCanvasElement} */
  let canvasMazmorra;
  /** @type {HTMLCanvasElement} */
  let canvasSuelo;
  /** @type {HTMLCanvasElement} */
  let canvasRejilla;
  /** @type {HTMLCanvasElement} */
  let canvasFormas;
  /** @type {HTMLCanvasElement} */
  let canvasMarcas;

  // Tamaño visible del tablero (px CSS) y densidad de píxeles de la pantalla.
  let ancho = $state(0);
  let alto = $state(0);
  let dpr = $state(1);

  // Cámara: pantalla = mundo * zoom + (x, y). El "mundo" es el mapa en sus píxeles originales.
  // $state.raw: no se convierte en proxy; se actualiza sustituyendo el objeto entero.
  let cam = $state.raw({ x: 0, y: 0, zoom: 1 });

  // Un <img> del DOM no debe volverse proxy: $state.raw.
  /** @type {HTMLImageElement | null} */
  let imagenFondo = $state.raw(null);
  let urlActual = null;
  /** @type {number | null} */
  let idActual = null; // id del mapa mostrado
  let tokenCarga = 0;

  let panActivo = $state(false);
  let ultimo = { x: 0, y: 0 };

  // Recorrido medido con el botón derecho: casillas desde la de salida. Se queda dibujado al soltar
  // y desaparece con el siguiente clic, sea donde sea. Cada cambio se avisa (ver $lib/avisosTablero).
  /** @type {import("$lib/partida.svelte").Casilla[]} */
  let recorrido = $state.raw([]);
  let midiendo = false;
  // La ficha desde la que se dibujó la flecha (la pulsada con el botón derecho): Enter la pone en la casilla final.
  // Se ve marcada mientras dure la flecha y se pueda mover.
  /** @type {number | null} */
  let origenRecorrido = $state(null);
  // Las flechas de los demás (una por persona, cada una de su color), recibidas por aviso. `versionAjenos` avisa al
  // pintado de que cambiaron.
  const recorridosAjenos = new RecorridosAjenos();
  let versionAjenos = $state(0);

  // Pings en curso (clic central). No es reactivo: los anima el bucle de pintado mientras duren.
  /** @type {import("$lib/marcasTablero").Ping[]} */
  const pings = [];
  // Pulsación del botón central: si se suelta casi sin moverse es un ping; si no, era mover la vista.
  /** @type {{ x: number, y: number } | null} */
  let pulsacionCentral = null;
  const MOVIMIENTO_MAX_CLIC_PX = 5;

  // Clic derecho que empezó sobre una ficha: si se suelta sin salir de su casilla ni mover el ratón,
  // la ficha gira 90° a la derecha (con Ctrl pulsado, `espejo`, se pone en espejo). La flecha de recorrido
  // (y su casilla amarilla) solo aparece cuando el cursor sale de la casilla de salida.
  /** @type {{ x: number, y: number, idInstancia: number, salida: import("$lib/partida.svelte").Casilla, espejo: boolean } | null} */
  let derechoSobreFicha = null;
  // Pulsación izquierda en el fondo: si se suelta sin arrastrar, las fichas pierden el foco.
  /** @type {{ x: number, y: number } | null} */
  let pulsacionIzquierda = null;
  // Ctrl + arrastrar en el fondo: recuadro de selección (px del mapa) y dónde se pulsó (px de la ventana).
  // Al soltar, las fichas que toca se añaden a las que tienen el foco.
  /** @type {{ desde: { x: number, y: number }, hasta: { x: number, y: number }, inicio: { x: number, y: number } } | null} */
  let recuadro = $state.raw(null);

  // Instancias colocadas en el mapa abierto (en orden de dibujo: la última, encima)
  // «Vista jugador» (host): el mapa como lo ven los jugadores (`undefined` si no lo ven) y solo las fichas que tienen a la vista
  const mapaDeJugadores = $derived(vistaJugador.activa ? vistaJugador.mapa(mapa?.id) : undefined);
  const noLoVenLosJugadores = $derived(vistaJugador.activa && typeof mapa?.id === 'number' && !mapaDeJugadores);
  const fichas = $derived(
    noLoVenLosJugadores
      ? []
      : fichasDelMapa(
          vistaJugador.activa ? partida.instanciasOrdenadas.filter((i) => vistaJugador.instancias.has(i.id_instancia)) : partida.instanciasOrdenadas,
          typeof mapa?.id === 'number' ? mapa.id : null
        )
  );

  /** @param {import("$lib/partida.svelte").Instancia} i */
  const casillaDe = (i) => (typeof i.coordenadas === 'object' ? i.coordenadas.Casilla : null);

  const clamp = (v, min, max) => Math.min(max, Math.max(min, v));

  // Tamaño del mapa en unidades de mundo: el que guarda Rust (el de su imagen de fondo), así las
  // casillas son las mismas aquí que allí. La imagen se estira a ese tamaño.
  function dimsMundo() {
    return { w: mapa?.ancho || 1000, h: mapa?.alto || 1000 };
  }

  // ---------------------------------------------------------------------------
  // Carga del fondo: se repite cuando cambia el mapa
  // ---------------------------------------------------------------------------
  $effect(() => {
    const url = mapa?.url_imagen_fondo || '';
    const id = mapa?.id ?? null;
    untrack(() => cargarFondo(url, id));
  });

  // La memoria solo se destruye al cerrar el tablero, no en cada cambio de mapa
  onDestroy(() => {
    liberarMemoriaImagen();
    finArrastreEnVivo();
    arrastreAjeno.limpiar();
  });

  function liberarMemoriaImagen() {
    if (imagenFondo) {
      // Desvincular eventos primero para evitar bucle infinito de onerror en WebView2
      imagenFondo.onload = null;
      imagenFondo.onerror = null;
      imagenFondo.src = '';
      imagenFondo = null;
    }
  }

  /**
   * @param {string} url
   * @param {number | null} id
   */
  function cargarFondo(url, id) {
    const cambioDeMapa = id !== idActual;
    idActual = id;

    // Mismo fondo (ya cargado, o sin imagen): no se recarga nada. La cámara solo se recentra si es
    // OTRO mapa; si no, guardar la rejilla o renombrar mapas la devolvería al centro cada vez.
    if (url === urlActual && (imagenFondo || !url)) {
      if (cambioDeMapa) ajustarVista();
      return;
    }

    urlActual = url;
    const mio = ++tokenCarga;

    // Liberamos la imagen anterior limpiando sus listeners
    liberarMemoriaImagen();

    if (!url) {
      ajustarVista();
      return;
    }

    const img = new Image();
    img.decoding = 'async';

    img.onload = async () => {
      if (mio !== tokenCarga) {
        img.onload = null;
        img.onerror = null;
        img.src = '';
        return;
      }
      try {
        await img.decode();
      } catch {
        // Ignorar si decode() ya terminó
      }
      if (mio !== tokenCarga) {
        img.onload = null;
        img.onerror = null;
        img.src = '';
        return;
      }
      imagenFondo = img;
      ajustarVista();
    };

    img.onerror = () => {
      if (mio !== tokenCarga) return;
      img.onload = null;
      img.onerror = null;
      imagenFondo = null;
      ajustarVista();
    };

    img.src = urlDeImagen(url); // `url` es la ruta relativa guardada en el mapa
  }

  // ---------------------------------------------------------------------------
  // Cámara
  // ---------------------------------------------------------------------------
  function ajustarVista() {
    if (!ancho || !alto) return;
    const { w, h } = dimsMundo();
    const zoom = clamp(Math.min(ancho / w, alto / h) * 0.95, ZOOM_MIN, 1);
    cam = { zoom, x: (ancho - w * zoom) / 2, y: (alto - h * zoom) / 2 };
  }

  function alRueda(e) {
    e.preventDefault(); // en Svelte 5 onwheel no es pasivo, así que esto funciona
    const r = contenedor.getBoundingClientRect();
    const px = e.clientX - r.left;
    const py = e.clientY - r.top;
    const zoom = clamp(cam.zoom * Math.exp(-e.deltaY * 0.0015), ZOOM_MIN, ZOOM_MAX);
    const k = zoom / cam.zoom;
    // El punto del mundo bajo el cursor se queda bajo el cursor.
    cam = { zoom, x: px - (px - cam.x) * k, y: py - (py - cam.y) * k };
  }

  // Punto del mapa (px del mapa) bajo un evento del ratón
  /** @param {PointerEvent} e */
  function puntoDelMapa(e) {
    const r = contenedor.getBoundingClientRect();
    return pantallaAMundo(cam, e.clientX - r.left, e.clientY - r.top);
  }

  // Botones:
  //  * izquierdo: sobre una ficha, clic = foco (con Ctrl, añadirla o quitarla) y arrastrar = moverla
  //    (si tiene el foco, junto con las demás que lo tienen); en el fondo, arrastrar mueve la vista
  //    (con Ctrl, recuadro que añade al foco) y un clic quita el foco.
  //  * central: clic = ping; arrastrar también mueve la vista.
  //  * derecho: arrastrar mide un recorrido por casillas; sobre una ficha sin arrastrar, la gira.
  /** @param {PointerEvent} e */
  function alPresionar(e) {
    // Apuntando el AREA de una macro: el clic izquierdo fija su centro y el derecho cancela la macro (nada más se hace con el ratón)
    if (apuntarArea.actual) {
      e.preventDefault();
      e.stopPropagation();
      if (e.button === 0) {
        const q = puntoDelMapa(e);
        const c = casillaEn(casillas, q.x, q.y);
        if (c) apuntarArea.confirmar(c);
      } else if (e.button === 2) {
        apuntarArea.cancelar();
      }
      return;
    }
    // Modo creador (solo el host): los botones izquierdo y derecho son de la herramienta; el central sigue moviendo la vista
    if (modoCreador.activo && !esJugador && (e.button === 0 || e.button === 2)) {
      e.preventDefault();
      if (modoCreador.presionar(puntoDelMapa(e), casillas, e.button, e.ctrlKey || e.metaKey, e.shiftKey)) {
        contenedor.setPointerCapture(e.pointerId);
        return;
      }
    }
    const p = puntoDelMapa(e);
    const casillaPulsada = casillaEn(casillas, p.x, p.y);
    // Por el rectángulo de la ficha y no por la casilla: una que quedó fuera del mapa (tras agrandar la
    // rejilla, hasta que Rust la reencaja) también se puede coger
    const ficha = fichaEnPunto(fichas, casillas, p.x, p.y);
    const ctrl = e.ctrlKey || e.metaKey; // Ctrl: selección múltiple, igual que en el banco

    if (e.button === 0 && ficha) {
      e.preventDefault();
      // Punto por el que se coge, para que la ficha no salte bajo el cursor al arrastrarla
      const r = rectanguloFicha(cam, casillas, { instancia: ficha, casilla: casillaDe(ficha) ?? { x: 0, y: 0 } });
      const caja = contenedor.getBoundingClientRect();
      const agarre = { x: (e.clientX - caja.left - r.x) / r.w, y: (e.clientY - caja.top - r.y) / r.h };
      // Si tiene el foco, se arrastra con todas las de este mapa que lo tienen
      const grupo = partida.estaSeleccionada(ficha.id_instancia)
        ? fichas.filter((f) => partida.estaSeleccionada(f.instancia.id_instancia)).map((f) => f.instancia)
        : [];
      arrastre.preparar(
        e,
        { instancia: ficha, desde: 'tablero', grupo: grupo.length > 1 ? grupo : undefined },
        () => partida.seleccionarInstancia(ficha, ctrl),
        agarre
      );
      return;
    }

    if (e.button === 0 && ctrl) {
      e.preventDefault();
      recuadro = { desde: p, hasta: p, inicio: { x: e.clientX, y: e.clientY } };
      contenedor.setPointerCapture(e.pointerId);
      return;
    }

    if (e.button === 2) {
      e.preventDefault();
      const salida = casillaPulsada;
      if (!salida) return; // se empieza a medir solo desde dentro del mapa
      // Sin señalar (lo quita el host a los jugadores) no hay flecha; sobre una ficha sigue valiendo el clic derecho para girarla
      if (!partida.puedeSenalar && !ficha) return;
      midiendo = true;
      if (ficha) {
        // Sobre una ficha aún no se marca nada: puede ser un giro
        derechoSobreFicha = { x: e.clientX, y: e.clientY, idInstancia: ficha.id_instancia, salida, espejo: ctrl };
      } else {
        derechoSobreFicha = null;
        origenRecorrido = null;
        cambiarRecorrido([salida]);
      }
      contenedor.setPointerCapture(e.pointerId);
      return;
    }
    if (e.button !== 0 && e.button !== 1) return;
    e.preventDefault();
    panActivo = true;
    ultimo = { x: e.clientX, y: e.clientY };
    pulsacionCentral = e.button === 1 ? { x: e.clientX, y: e.clientY } : null;
    pulsacionIzquierda = e.button === 0 ? { x: e.clientX, y: e.clientY } : null;
    contenedor.setPointerCapture(e.pointerId);
  }

  /** @param {PointerEvent} e */
  function alMover(e) {
    // Dónde se pega con Ctrl+V
    if (modoCreador.activo) modoCreador.punteroMapa = puntoDelMapa(e);
    if (apuntarArea.actual) {
      const q = puntoDelMapa(e);
      apuntarArea.puntero = casillaEn(casillas, q.x, q.y);
      return;
    }
    if (modoCreador.pintando) {
      modoCreador.mover(puntoDelMapa(e), casillas, e.shiftKey);
      return;
    }
    if (recuadro) {
      recuadro = { ...recuadro, hasta: puntoDelMapa(e) };
      return;
    }
    if (midiendo) {
      if (!partida.puedeSenalar) return;
      const p = puntoDelMapa(e);
      const aqui = casillaMasCercana(casillas, p.x, p.y);
      if (recorrido.length === 0) {
        // Clic derecho sobre una ficha: la flecha empieza al salir de su casilla
        const d = derechoSobreFicha;
        if (!d || (aqui.x === d.salida.x && aqui.y === d.salida.y)) return;
        origenRecorrido = d.idInstancia; // la flecha sale de una ficha: Enter la moverá hasta el final
        // El botón derecho no mueve el foco del teclado: si antes se pulsó un botón, una fila del banco o el chat, seguiría
        // ahí y el Enter sería SUYO (no movería la ficha, y activaría ese botón: abrir una ficha, tirar...). Se suelta.
        if (document.activeElement instanceof HTMLElement && document.activeElement !== document.body) document.activeElement.blur();
        cambiarRecorrido(extenderRecorrido([d.salida], aqui));
        return;
      }
      const siguiente = extenderRecorrido(recorrido, aqui);
      if (siguiente.length !== recorrido.length || siguiente.at(-1) !== recorrido.at(-1)) cambiarRecorrido(siguiente);
      return;
    }
    if (!panActivo) return;
    if (
      pulsacionCentral &&
      Math.hypot(e.clientX - pulsacionCentral.x, e.clientY - pulsacionCentral.y) > MOVIMIENTO_MAX_CLIC_PX
    ) {
      pulsacionCentral = null; // ya es un arrastre, no un clic
    }
    if (
      pulsacionIzquierda &&
      Math.hypot(e.clientX - pulsacionIzquierda.x, e.clientY - pulsacionIzquierda.y) > MOVIMIENTO_MAX_CLIC_PX
    ) {
      pulsacionIzquierda = null;
    }
    cam = { ...cam, x: cam.x + e.clientX - ultimo.x, y: cam.y + e.clientY - ultimo.y };
    ultimo = { x: e.clientX, y: e.clientY };
  }

  /** @param {PointerEvent} e */
  function alSoltar(e) {
    if (modoCreador.pintando && (e.button === 0 || e.button === 2)) {
      void modoCreador.soltar(puntoDelMapa(e), casillas, e.shiftKey);
      if (contenedor?.hasPointerCapture?.(e.pointerId)) contenedor.releasePointerCapture(e.pointerId);
      return;
    }
    if (recuadro && e.button === 0) {
      const r = recuadro;
      recuadro = null;
      // Un Ctrl+clic sin arrastrar no hace nada (ni quita el foco)
      if (Math.hypot(e.clientX - r.inicio.x, e.clientY - r.inicio.y) > MOVIMIENTO_MAX_CLIC_PX) {
        const ids = fichasEnRectangulo(fichas, casillas, r.desde, puntoDelMapa(e)).map((i) => i.id_instancia);
        partida.seleccionarInstancias(ids, true);
      }
    }
    if (midiendo && e.button === 2) {
      midiendo = false; // el recorrido se queda dibujado hasta el siguiente clic
      enviarRecorridoPendiente(); // y los demás reciben ya su estado definitivo
      // Clic derecho sin arrastrar sobre una ficha: gira 90° a la derecha; con Ctrl, la pone en espejo
      const d = derechoSobreFicha;
      if (d && recorrido.length === 0 && Math.hypot(e.clientX - d.x, e.clientY - d.y) <= MOVIMIENTO_MAX_CLIC_PX) {
        const instancia = partida.instancias.find((i) => i.id_instancia === d.idInstancia);
        // El jugador solo gira y espeja las suyas (el host lo vuelve a comprobar)
        if (instancia && partida.controla(instancia) && partida.puedeAccionVisual) {
          void (d.espejo ? partida.espejarInstancia(d.idInstancia) : partida.rotarInstancia(d.idInstancia));
        }
      }
      derechoSobreFicha = null;
    }
    if (pulsacionIzquierda && e.button === 0) {
      // Un clic en una puerta o en una casilla de al lado la abre o la cierra; en otro sitio quita el foco
      // (un jugador solo recibe las puertas que tiene a la vista; el host vuelve a comprobar que la ve con sus fichas)
      const puerta = partida.puedeAccionVisual ? puertaEn(mapa?.mazmorra, casillas, puntoDelMapa(e)) : null;
      if (puerta) {
        // Con candado solo el host la toca (se lo quita): un jugador ni lo intenta
        if (esJugador && tieneCandado(mapa?.mazmorra, puerta)) partida.avisar('La puerta tiene candado');
        else void partida.alternarPuerta(puerta);
      } else partida.seleccionarInstancia(null);
    }
    pulsacionIzquierda = null;
    if (pulsacionCentral && e.button === 1) {
      const p = puntoDelMapa(e);
      const casilla = casillaEn(casillas, p.x, p.y);
      if (casilla && partida.puedeSenalar) {
        lanzarPing(casilla, ajustesVista.colorFlecha);
        if (idMapa() !== null) enviarAviso(avisoPing(idMapa(), casilla, ajustesVista.colorFlecha));
      }
    }
    pulsacionCentral = null;
    panActivo = false;
    if (contenedor?.hasPointerCapture?.(e.pointerId)) contenedor.releasePointerCapture(e.pointerId);
  }

  // Un pointercancel (p. ej. la ventana pierde el foco) no debe dejar un ping ni una medida a medias
  /** @param {PointerEvent} e */
  function alCancelar(e) {
    modoCreador.cancelar();
    recuadro = null;
    midiendo = false;
    derechoSobreFicha = null;
    pulsacionIzquierda = null;
    pulsacionCentral = null;
    panActivo = false;
    if (contenedor?.hasPointerCapture?.(e.pointerId)) contenedor.releasePointerCapture(e.pointerId);
  }

  // Id del mapa abierto (null si no hay uno guardado aún): los avisos van ligados a un mapa
  function idMapa() {
    return typeof mapa?.id === 'number' ? mapa.id : null;
  }

  // El recorrido propio se manda como mucho cada MIN_ENTRE_RECORRIDOS_MS, pero SIEMPRE se acaba mandando el último
  // estado (al terminar el intervalo y, sin esperar, al soltar el botón): si el último se perdiera o se retrasara, los
  // demás se quedarían con una flecha vieja. Los pasos intermedios que se saltan no importan: cada aviso es la flecha entera.
  const MIN_ENTRE_RECORRIDOS_MS = 40;
  /** @type {import("$lib/avisosTablero").AvisoTablero | null} */
  let recorridoPendiente = null;
  /** @type {ReturnType<typeof setTimeout> | null} */
  let relojRecorrido = null;
  let ultimoEnvioRecorrido = 0;

  // Manda ya lo último que quedaba por mandar (si hay algo)
  function enviarRecorridoPendiente() {
    if (relojRecorrido) clearTimeout(relojRecorrido);
    relojRecorrido = null;
    const aviso = recorridoPendiente;
    recorridoPendiente = null;
    if (!aviso) return;
    ultimoEnvioRecorrido = performance.now();
    enviarAviso(aviso);
  }

  // Descarta lo pendiente sin mandarlo (al cambiar de mapa: ya no tiene sentido)
  function cancelarRecorridoPendiente() {
    if (relojRecorrido) clearTimeout(relojRecorrido);
    relojRecorrido = null;
    recorridoPendiente = null;
  }

  // Cambia el recorrido propio y avisa. `[]` = quitarlo (eso sí se manda enseguida).
  /** @param {import("$lib/partida.svelte").Casilla[]} casillas */
  function cambiarRecorrido(casillas) {
    recorrido = casillas;
    if (!casillas.length) origenRecorrido = null; // sin flecha, no hay ficha marcada
    const id = idMapa();
    if (id === null) return;
    recorridoPendiente = casillas.length ? avisoRecorrido(id, casillas, ajustesVista.colorFlecha) : avisoRecorridoBorrado(id);
    if (!casillas.length) return enviarRecorridoPendiente();
    if (relojRecorrido) return; // ya hay un envío programado: llevará el último estado
    const espera = Math.max(0, MIN_ENTRE_RECORRIDOS_MS - (performance.now() - ultimoEnvioRecorrido));
    relojRecorrido = setTimeout(enviarRecorridoPendiente, espera);
  }

  // Enter con la flecha dibujada desde una ficha: la pone en la casilla final (como arrastrarla hasta allí). Los mismos
  // permisos que al moverla a mano: la pantalla comprueba `partida.controla` y el host vuelve a comprobarlo.
  /** @param {KeyboardEvent} e */
  function alPulsarEnter(e) {
    if (!enterEsDelTablero(e)) return;
    // Sin flecha: Enter pasa el turno de la batalla (si hay una y quien pulsa controla la ficha que lo tiene)
    if (origenRecorrido === null) {
      if (partida.pasarTurnoConEnter()) e.preventDefault();
      return;
    }
    const id = origenRecorrido;
    const destino = destinoDeLaFlecha({
      recorrido,
      instancia: partida.instancias.find((i) => i.id_instancia === id),
      idMapa: idMapa(),
      controla: (i) => partida.controla(i)
    });
    if (!destino) return;
    e.preventDefault();
    midiendo = false; // por si aún se tiene el botón pulsado
    derechoSobreFicha = null;
    cambiarRecorrido([]); // la flecha se quita (y los demás lo saben)
    void partida.moverInstancia(id, destino);
  }

  // Un aviso de otro jugador (llega por el evento "aviso-tablero"; ver $lib/avisosTablero)
  /** @param {import("$lib/avisosTablero").AvisoTablero} aviso */
  function alLlegarAviso(aviso) {
    if ('Ping' in aviso) {
      if (aviso.Ping.id_mapa === idMapa()) lanzarPing(aviso.Ping.casilla, aviso.Ping.color);
    } else if ('Recorrido' in aviso || 'RecorridoBorrado' in aviso) {
      if (recorridosAjenos.recibir(aviso, idMapa())) versionAjenos++;
    } else if ('Arrastre' in aviso || 'ArrastreFin' in aviso) {
      arrastreAjeno.recibir(aviso); // solo se dibuja la de este mapa (`arrastreAjeno.de`)
    }
    // `Foco` lo atiende +page.svelte (lo ven también «Fichas activas» y la lista de parámetros)
  }

  /**
   * @param {import("$lib/partida.svelte").Casilla} casilla
   * @param {import("$lib/colorMarca").ColorMarca} [color] el de quien lo hizo
   */
  function lanzarPing(casilla, color) {
    pings.push({ casilla, inicio: performance.now(), color });
    marcasPendientes = true;
    programar();
  }

  // Cualquier clic, en el tablero o fuera de él, borra el recorrido que quedó dibujado.
  // Va en fase de captura: si el clic es otro botón derecho, se borra antes de empezar el nuevo.
  function alPulsarEnLaVentana() {
    if (!midiendo && recorrido.length) cambiarRecorrido([]);
  }

  // ---------------------------------------------------------------------------
  // Arrastre en vivo: los demás ven por dónde pasa lo que arrastras. Es un aviso efímero (como el recorrido): la
  // posición real se guarda solo al soltar. Se envía cuando cambia alguna casilla (con un mínimo entre envíos y un
  // latido mientras dura, para que los demás no den la ficha por abandonada).
  const MIN_ENTRE_ENVIOS_MS = 50;
  const LATIDO_MS = 3000;
  /** @type {{ clave: string, piezas: { id_instancia: number, casilla: any }[], mapa: number } | null} */
  let arrastreEnviado = null;
  /** @type {{ clave: string, piezas: { id_instancia: number, casilla: any }[] } | null} */
  let arrastrePendiente = null;
  /** @type {ReturnType<typeof setTimeout> | null} */
  let temporizadorArrastre = null;
  /** @type {ReturnType<typeof setInterval> | null} */
  let latidoArrastre = null;
  let ultimoEnvioArrastre = 0;

  // Las casillas por las que pasan ahora las fichas que se arrastran (null si no se arrastra nada sobre este mapa)
  function piezasArrastradas() {
    const a = arrastre.actual;
    if (!a || a.zona !== 'tablero' || !('instancia' in a.origen)) return null;
    const destino = arrastre.casillaActual();
    if (!destino || destino.id_mapa !== idMapa()) return null;
    const grupo = instanciasArrastradas(a.origen);
    if (grupo.length <= 1) return [{ id_instancia: a.origen.instancia.id_instancia, casilla: destino.casilla }];
    // Un grupo: todas se desplazan lo mismo que la cogida (lo mismo que dibuja el amarillo y hará Rust)
    const casillaCogida = casillaDe(a.origen.instancia);
    if (!casillaCogida) return null;
    const items = grupo.flatMap((i) => (casillaDe(i) ? [{ instancia: i, casilla: /** @type {any} */ (casillaDe(i)) }] : []));
    const destinos = desplazarGrupo(
      casillas,
      items.map((f) => ({ casilla: f.casilla, lados: ladosInstancia(f.instancia) })),
      destino.casilla.x - casillaCogida.x,
      destino.casilla.y - casillaCogida.y
    );
    return items.map((f, k) => ({ id_instancia: f.instancia.id_instancia, casilla: destinos[k] }));
  }

  function actualizarArrastreEnVivo() {
    const piezas = piezasArrastradas();
    if (!piezas) return finArrastreEnVivo();
    const clave = JSON.stringify(piezas.map((p) => [p.id_instancia, p.casilla.x, p.casilla.y]));
    if (arrastreEnviado?.clave === clave) {
      arrastrePendiente = null;
      return;
    }
    arrastrePendiente = { clave, piezas };
    if (temporizadorArrastre) return;
    const espera = Math.max(0, MIN_ENTRE_ENVIOS_MS - (performance.now() - ultimoEnvioArrastre));
    temporizadorArrastre = setTimeout(() => {
      temporizadorArrastre = null;
      const p = arrastrePendiente;
      arrastrePendiente = null;
      if (p) enviarArrastre(p);
    }, espera);
  }

  /** @param {{ clave: string, piezas: { id_instancia: number, casilla: any }[] }} p */
  function enviarArrastre(p) {
    const mapaId = idMapa();
    if (mapaId === null) return;
    arrastreEnviado = { clave: p.clave, piezas: p.piezas, mapa: mapaId };
    ultimoEnvioArrastre = performance.now();
    enviarAviso(avisoArrastre(mapaId, p.piezas));
    latidoArrastre ??= setInterval(() => {
      if (arrastreEnviado) enviarAviso(avisoArrastre(arrastreEnviado.mapa, arrastreEnviado.piezas));
    }, LATIDO_MS);
  }

  // Se soltó, se canceló o se salió del tablero: los demás dejan de ver el arrastre
  function finArrastreEnVivo() {
    if (temporizadorArrastre) clearTimeout(temporizadorArrastre);
    if (latidoArrastre) clearInterval(latidoArrastre);
    temporizadorArrastre = latidoArrastre = null;
    arrastrePendiente = null;
    if (arrastreEnviado) {
      enviarAviso(avisoArrastreFin(arrastreEnviado.mapa, arrastreEnviado.piezas.map((p) => p.id_instancia)));
      arrastreEnviado = null;
    }
  }

  $effect(() => {
    void [arrastre.actual, cam, casillas, ancho, alto];
    untrack(actualizarArrastreEnVivo);
  });

  // Cuando la posición de verdad de lo que otro soltó ya está aquí, su «fantasma» sobra
  $effect(() => {
    const posiciones = new Map(fichas.map((f) => [f.instancia.id_instancia, f.casilla]));
    untrack(() => arrastreAjeno.alLlegarPosiciones(posiciones));
  });

  // Pintado: cada capa se redibuja solo cuando cambia lo suyo, y como mucho 1 vez por frame.
  // Los efectos solo anotan "qué hay que pintar"; el pintado real ocurre en requestAnimationFrame.
  // ---------------------------------------------------------------------------
  /** @type {{ rejilla: any }} */
  const pendiente = { rejilla: null };
  // Al abrir otro mapa, las marcas del anterior no tienen sentido: se quitan (y se avisa del recorrido propio).
  /** @type {number | null} */
  let mapaDeLasMarcas = null;
  $effect(() => {
    const id = idMapa();
    untrack(() => {
      if (id === mapaDeLasMarcas) return;
      cancelarRecorridoPendiente(); // lo pendiente era del mapa anterior
      if (recorrido.length && mapaDeLasMarcas !== null) enviarAviso(avisoRecorridoBorrado(mapaDeLasMarcas));
      mapaDeLasMarcas = id;
      arrastreAjeno.limpiar();
      recorrido = [];
      origenRecorrido = null;
      recorridosAjenos.limpiar();
      versionAjenos++;
      pings.length = 0;
      midiendo = false;
    });
  });

  // El host quita a los jugadores el señalar: las flechas que había de ellos se van en ese momento (en la pantalla del host, en la de los
  // demás jugadores y la propia de quien la tenía dibujada). La del host se queda.
  $effect(() => {
    const quitado = partida.restriccion !== 'Ninguna';
    untrack(() => {
      if (!quitado) return;
      if (recorridosAjenos.quitarDeJugadores()) versionAjenos++;
      if (!partida.puedeSenalar && (recorrido.length || midiendo)) {
        cancelarRecorridoPendiente();
        recorrido = [];
        origenRecorrido = null;
        midiendo = false;
        derechoSobreFicha = null;
      }
    });
  });

  // Capa de marcas (pings y recorrido): se repinta si cambia algo suyo o mientras haya pings animándose
  let marcasPendientes = true;
  let rafId = 0;

  function programar() {
    if (!rafId) rafId = requestAnimationFrame(pintar);
  }

  // El fondo del mapa y las fichas no se pintan en lienzos: son elementos de la página (un <img> del fondo y uno por ficha) dentro de
  // capas «del mundo», en px del mapa, a las que se aplica la cámara con un transform de CSS. Mover o acercar la vista solo cambia ese
  // transform (no se repinta ni se recoloca nada) y el navegador anima solo una imagen animada (GIF o WebP animado), sin tener que
  // saber si lo es. `--zoom` deja a las fichas medir el borde y el contorno en px de pantalla.
  const transformCamara = $derived(`translate(${cam.x}px, ${cam.y}px) scale(${cam.zoom})`);

  // Casillas del mapa (lo mismo que calcula Rust en tablero.rs). Se usa el tamaño que se está
  // editando, aunque aún no se haya guardado, para ver el cambio al momento.
  // Sin ningún mapa (no hay uno creado o se borraron todos) no se dibuja rejilla y se enseña «Crea un mapa»
  const hayMapa = $derived(typeof mapa?.id === 'number');

  const casillas = $derived.by(() => {
    const { w, h } = dimsMundo();
    return rejillaDe(w, h, rejilla.tamano);
  });

  // Depende de la cámara, del tamaño del tablero, y de los ajustes de la rejilla.
  $effect(() => {
    pendiente.rejilla = {
      cam, ancho, alto, dpr, casillas,
      estilo: {
        visible: rejilla.visible && hayMapa,
        color: rejilla.color,
        grosor: rejilla.grosor,
        opacidad: rejilla.opacidad
      }
    };
    programar();
  });

  // Capa de la mazmorra: el suelo y los muros y, en el modo creador, sus ayudas (oscuridad, zona inicial, luces), lo seleccionado y
  // lo que se está pintando. Va entre el fondo y la rejilla.
  let mazmorraPendiente = true;
  // En el modo creador, mientras se arrastra un control de estilo, se dibuja su vista previa
  // En «Vista jugador», la de los jugadores (con su niebla)
  const mazmorraVista = $derived(
    vistaJugador.activa ? mapaDeJugadores?.mazmorra : modoCreador.activo && !esJugador ? (modoCreador.vistaPrevia ?? mapa?.mazmorra) : mapa?.mazmorra
  );
  $effect(() => {
    void [mazmorraVista, modoCreador.activo, modoCreador.version, modoCreador.seleccion, modoCreador.herramienta, cam, ancho, alto, dpr, casillas];
    void Object.values(modoCreador.ver);
    mazmorraPendiente = true;
    programar();
  });

  function pintarMazmorra() {
    const creador = modoCreador.activo && !esJugador && !vistaJugador.activa;
    // El suelo, en su canvas, debajo de los decorados
    const suelo = prepararCanvas(canvasSuelo, ancho, alto, dpr);
    suelo.setTransform(dpr, 0, 0, dpr, 0, 0);
    dibujarSuelo(suelo, cam, casillas, mazmorraVista, { creador, ver: modoCreador.ver });
    // Lo demás, encima de los decorados
    const ctx = prepararCanvas(canvasMazmorra, ancho, alto, dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0); // en px de pantalla
    dibujarMazmorra(ctx, cam, casillas, mazmorraVista, {
      creador,
      jugador: comoJugador(),
      ver: modoCreador.ver,
      seleccion: creador ? modoCreador.seleccion : null,
      trazo: creador ? modoCreador.vistaTrazo(casillas) : null,
      asasDecorado: creador && modoCreador.marcasDecorados.asas ? { separacion: modoCreador.separacionAsa } : null
    });
  }

  // Los decorados de la mazmorra: un <img> por decorado (el navegador anima los animados), en px del mapa, entre el suelo y lo demás.
  // Se esconden en el modo creador si se quita la capa «Decorados».
  const decoradosDibujados = $derived.by(() => {
    const creador = modoCreador.activo && !esJugador && !vistaJugador.activa;
    if (creador && !modoCreador.ver.decorados) return [];
    return ordenDeDibujo(mazmorraVista?.decorados ?? []).map((d) => {
      const { cx, cy, w, h, rot } = decoradoEnPx(d, casillas);
      return { id: d.id, src: urlDeImagen(d.ruta), x: cx - w / 2, y: cy - h / 2, w, h, rot, sx: d.espejo_x ? -1 : 1, sy: d.espejo_y ? -1 : 1, opacidad: d.opacidad / 255 };
    });
  });
  // Las asas de los decorados miden lo mismo en pantalla a cualquier zoom
  $effect(() => {
    modoCreador.zoom = cam.zoom;
  });

  // Lo seleccionado o a medio pintar en el modo creador es del mapa abierto: al cambiar de mapa se suelta. Depende solo del
  // NÚMERO del mapa (un $derived de un número solo avisa si cambia): cada edición de la mazmorra trae un objeto `mapa` nuevo y
  // no debe soltar la selección.
  const idMapaAbierto = $derived(idMapa());
  $effect(() => {
    void idMapaAbierto;
    untrack(() => {
      modoCreador.cancelar();
      modoCreador.vaciarSeleccion();
    });
  });

  // Capa de las formas de los parámetros de las fichas con el foco (debajo de todas las fichas): depende de las instancias del mapa,
  // la selección, sus valores, la cámara y el tamaño del tablero.
  let formasPendientes = true;
  $effect(() => {
    void [fichas, partida.idsSeleccionados, partida.definiciones, cam, ancho, alto, dpr, casillas];
    void Object.values(partida.valoresPendientes); // los radios siguen a la rueda
    void Object.values(partida.valoresEnVuelo).map((e) => e.valor); // y a lo que está en camino hacia el host
    formasPendientes = true;
    programar();
  });

  // Se quedan donde estaba la ficha aunque se esté arrastrando: así se ve hasta dónde puede llegar.
  function pintarFormas() {
    const ctx = prepararCanvas(canvasFormas, ancho, alto, dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0); // en px de pantalla
    for (const f of fichas) {
      if (!partida.estaSeleccionada(f.instancia.id_instancia)) continue;
      const base = f.instancia.base;
      dibujarFormas(
        ctx, cam, casillas, f, partida.definiciones.filter((d) => veParametro(f.instancia, d.id)),
        (d) => (d.tiene_maximo ? partida.valorMostrado(f.instancia, d.id) : numeroDe(base, d.id)),
        (d) => numeroDe(base, d.id)
      );
    }
  }

  // Las miniaturas de las fichas del tablero se piden aquí (y se leen, para que al llegar se vean)
  $effect(() => {
    const a = arrastre.actual;
    const bases = fichas.map((f) => f.instancia.base);
    if (a) bases.push(baseDe(a.origen));
    for (const b of bases) if (!fotoAnimada(b.foto_url)) miniaturas.asegurarFicha(b);
  });

  // La imagen de una ficha en el tablero, la que conviene: su miniatura (la propia, encuadrada en el editor, o la automática; la misma
  // que ven el banco y «Fichas activas») o, si la foto es una animación (WebP animado, que Rust ya redujo al importar y marcó), la foto
  // misma, que el navegador anima, con el encuadre de la ficha por CSS.
  /** @param {import("$lib/partida.svelte").Entidad} base */
  const fotoDe = (base) => {
    const animada = fotoAnimada(base.foto_url);
    return {
      url: !base.foto_url ? '' : animada ? urlDeImagen(base.foto_url) : miniaturas.deFicha(base),
      foto: animada
    };
  };
  // Las que se están arrastrando, como texto: así mover el ratón durante el arrastre no rehace las demás fichas (un $derived de un texto
  // solo avisa si cambia)
  const arrastradas = $derived(
    arrastre.actual ? fichas.filter((f) => arrastre.arrastrando(f.instancia.id_instancia)).map((f) => f.instancia.id_instancia).join(',') : ''
  );

  // Las fichas del mapa en su sitio, en orden de dibujo (la última, encima). La que se arrastra no está: va bajo el cursor (`enArrastre`)
  const dibujadas = $derived.by(() => {
    const id = idMapa();
    const fuera = new Set(arrastradas.split(','));
    return fichas.flatMap((f) => {
      const i = f.instancia;
      if (fuera.has(String(i.id_instancia))) return [];
      // Si otro la está arrastrando, se ve por donde pasa (su posición real no cambia hasta que la suelte)
      const porDondePasa = arrastreAjeno.de(i.id_instancia, id);
      const enTransito = !!porDondePasa && (porDondePasa.x !== f.casilla.x || porDondePasa.y !== f.casilla.y);
      const imagen = fotoDe(i.base);
      const v = vistaFicha(casillas, enTransito ? { instancia: i, casilla: /** @type {any} */ (porDondePasa) } : f, imagen.url, {
        foto: imagen.foto,
        seleccionada: partida.estaSeleccionada(i.id_instancia),
        marcadaParaMover: origenRecorrido === i.id_instancia && partida.controla(i),
        focoAjeno: partida.idsFocoAjeno.includes(i.id_instancia),
        apagada: partida.estaCaida(i),
        oculta: !!i.oculto,
        fantasma: enTransito
      });
      return [{ clave: i.id_instancia, v }];
    });
  });

  // Lo que se arrastra sobre el tablero (px del mapa): dónde caerá (amarillo) y la ficha "cogida" bajo el cursor, con las demás del grupo
  const enArrastre = $derived.by(() => {
    const a = arrastre.actual;
    if (!a || a.zona !== 'tablero' || !contenedor) return null;
    const destino = arrastre.casillaActual();
    const instancia = 'instancia' in a.origen ? a.origen.instancia : fichaDeEntidad(baseDe(a.origen));
    // Las demás del grupo (si se arrastran varias del tablero), con su casilla de ahora
    const otras = instanciasArrastradas(a.origen)
      .filter((i) => i.id_instancia !== instancia.id_instancia)
      .flatMap((i) => (casillaDe(i) ? [{ instancia: i, casilla: /** @type {any} */ (casillaDe(i)) }] : []));
    const casillaCogida = casillaDe(instancia);

    /** @type {{ x: number, y: number, w: number, h: number }[]} */
    let destinos = [];
    if (destino && destino.id_mapa === idMapa()) {
      if ('entidades' in a.origen) {
        // Varias fichas del banco: dónde caerá cada una (la misma cuadrícula que hará Rust)
        const lados = a.origen.entidades.map(ladosDeEntidad);
        destinos = disposicionEnCuadricula(casillas, destino.casilla, lados).map((c, k) => rectanguloDe(casillas, c, lados[k]));
      } else if (otras.length > 0 && casillaCogida) {
        // Un grupo del tablero: todas se desplazan lo mismo que la cogida (lo mismo que hará Rust)
        const grupo = [{ instancia, casilla: casillaCogida }, ...otras].map((f) => ({ casilla: f.casilla, lados: ladosInstancia(f.instancia) }));
        const dx = destino.casilla.x - casillaCogida.x;
        const dy = destino.casilla.y - casillaCogida.y;
        destinos = desplazarGrupo(casillas, grupo, dx, dy).map((c, k) => rectanguloDe(casillas, c, grupo[k].lados));
      } else {
        destinos = [rectanguloDe(casillas, destino.casilla, a.lados)];
      }
    }

    // La esquina de la cogida, para que el punto por el que se cogió quede bajo el cursor
    const caja = contenedor.getBoundingClientRect();
    const p = pantallaAMundo(cam, a.x - caja.left, a.y - caja.top);
    const agarre = a.agarre ?? { x: 0.5, y: 0.5 };
    const en = { x: p.x - agarre.x * a.lados[0] * casillas.anchoCasilla, y: p.y - agarre.y * a.lados[1] * casillas.altoCasilla };
    const cogidas = [];
    // Las demás del grupo van "cogidas" con ella, a la misma distancia que tienen en el tablero
    if (casillaCogida) {
      const origen = rectanguloDe(casillas, casillaCogida, ladosInstancia(instancia));
      for (const f of otras) {
        const r = rectanguloDe(casillas, f.casilla, ladosInstancia(f.instancia));
        cogidas.push({
          clave: f.instancia.id_instancia,
          v: conFoto(f, { en: { x: en.x + r.x - origen.x, y: en.y + r.y - origen.y }, sombra: true, oculta: !!f.instancia.oculto })
        });
      }
    }
    cogidas.push({
      clave: instancia.id_instancia,
      v: conFoto({ instancia, casilla: { x: 0, y: 0 } }, { en, sombra: true, oculta: a.oculto || !!instancia.oculto })
    });
    return { destinos, cogidas };
  });

  /**
   * @param {{ instancia: import("$lib/partida.svelte").Instancia, casilla: import("$lib/partida.svelte").Casilla }} f
   * @param {import("$lib/fichasTablero").OpcionesFicha} opciones
   */
  function conFoto(f, opciones) {
    const imagen = fotoDe(f.instancia.base);
    return vistaFicha(casillas, f, imagen.url, { ...opciones, foto: imagen.foto });
  }

  // Una ficha del banco aún sin instancia, para poder dibujarla igual que una instancia
  /** @param {import("$lib/partida.svelte").Entidad} entidad */
  function fichaDeEntidad(entidad) {
    return /** @type {import("$lib/partida.svelte").Instancia} */ ({
      id_instancia: -1, id_mapa: null, base: entidad, valores_actuales: [], coordenadas: 'NoPuesto', rotacion: 0, orden: 0
    });
  }

  // Depende de la cámara, del tamaño del tablero, de las casillas y del recorrido.
  $effect(() => {
    void [cam, ancho, alto, dpr, casillas, recorrido, versionAjenos, ajustesVista.colorFlecha, recuadro, apuntarArea.actual, apuntarArea.puntero];
    marcasPendientes = true;
    programar();
  });

  // Si se cambia de mapa mientras se apunta un AREA, la macro se cancela (el área es del mapa de la ficha)
  $effect(() => {
    const a = apuntarArea.actual;
    const id = idMapa();
    if (a && a.idMapa !== id) untrack(() => apuntarArea.cancelar());
  });

  function pintarMarcas() {
    const ctx = prepararCanvas(canvasMarcas, ancho, alto, dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0); // en px de pantalla
    for (const f of recorridosAjenos.lista()) dibujarRecorrido(ctx, cam, casillas, f.casillas, f.color);
    dibujarRecorrido(ctx, cam, casillas, recorrido, ajustesVista.colorFlecha);
    if (recuadro) dibujarRecuadro(ctx, recuadro.desde, recuadro.hasta);
    // El AREA de una macro que se está apuntando: las ya fijadas, tenues; la que toca, bajo el puntero (con mi color de flecha)
    const apuntado = apuntarArea.actual;
    if (apuntado) {
      const color = [...ajustesVista.colorFlecha, 255];
      apuntado.centros.forEach((c, i) => {
        const a = apuntado.areas[i];
        if (a) dibujarZona(ctx, cam, casillas, a.forma, extremosArea(c, a.lados), color, 0.12);
      });
      const actual = apuntarArea.areaActual;
      if (actual && apuntarArea.puntero) dibujarZona(ctx, cam, casillas, actual.forma, extremosArea(apuntarArea.puntero, actual.lados), color, 0.28);
    }

    const ahora = performance.now();
    for (let i = pings.length - 1; i >= 0; i--) {
      if (!pingVivo(pings[i], ahora)) pings.splice(i, 1);
    }
    for (const ping of pings) dibujarPing(ctx, cam, casillas, ping, ahora);
  }

  /**
   * El recuadro de selección (Ctrl + arrastrar), con sus esquinas en px del mapa
   * @param {CanvasRenderingContext2D} ctx
   * @param {{ x: number, y: number }} desde
   * @param {{ x: number, y: number }} hasta
   */
  function dibujarRecuadro(ctx, desde, hasta) {
    const a = mundoAPantalla(cam, desde.x, desde.y);
    const b = mundoAPantalla(cam, hasta.x, hasta.y);
    const x = Math.min(a.x, b.x);
    const y = Math.min(a.y, b.y);
    const w = Math.abs(a.x - b.x);
    const h = Math.abs(a.y - b.y);
    ctx.save();
    ctx.fillStyle = 'rgba(250, 250, 250, 0.08)';
    ctx.fillRect(x, y, w, h);
    ctx.strokeStyle = 'rgba(250, 250, 250, 0.85)';
    ctx.lineWidth = 1;
    ctx.setLineDash([5, 4]);
    ctx.strokeRect(Math.round(x) + 0.5, Math.round(y) + 0.5, Math.round(w), Math.round(h));
    ctx.restore();
  }

  function pintar() {
    rafId = 0;
    if (!canvasMazmorra || !canvasRejilla || !canvasFormas || !canvasMarcas) return;

    if (mazmorraPendiente && ancho && alto) {
      mazmorraPendiente = false;
      pintarMazmorra();
    }

    const r = pendiente.rejilla;
    if (r && r.ancho && r.alto) {
      pendiente.rejilla = null;
      const ctx = prepararCanvas(canvasRejilla, r.ancho, r.alto, r.dpr);
      ctx.setTransform(r.dpr, 0, 0, r.dpr, 0, 0); // la rejilla se dibuja en px de pantalla
      dibujarRejilla(ctx, r.cam, r.casillas, r.ancho, r.alto, r.estilo);
    }

    if (formasPendientes && ancho && alto) {
      formasPendientes = false;
      pintarFormas();
    }

    if ((marcasPendientes || pings.length) && ancho && alto) {
      marcasPendientes = false;
      pintarMarcas();
      if (pings.length) programar(); // siguiente fotograma de la animación
    }
  }

  // Ajusta el tamaño real del canvas a la pantalla (nítido en HiDPI) y lo limpia.
  function prepararCanvas(canvas, anchoCss, altoCss, densidad) {
    const w = Math.round(anchoCss * densidad);
    const h = Math.round(altoCss * densidad);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const ctx = canvas.getContext('2d');
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    return ctx;
  }

  /**
   * Dibuja la rejilla en coordenadas de pantalla, solo dentro del mapa y solo las líneas visibles.
   * Las líneas van en los bordes de las casillas (i · anchoCasilla), incluidos los del mapa.
   * Coste: nº de líneas en pantalla (nunca más de ~ancho/PASO_MIN_PX por eje), da igual el tamaño del mapa.
   */
  function dibujarRejilla(ctx, cam, casillas, vistaW, vistaH, estilo) {
    if (!estilo || estilo.visible === false) return;

    // Si el grosor es 0 o menor, no dibuja la rejilla
    const grosor = Number(estilo.grosor);
    if (!(grosor > 0)) return;

    const opacidad = clamp(Number(estilo.opacidad) || 0, 0, 1);
    if (opacidad <= 0) return;

    const pasoX = casillas.anchoCasilla * cam.zoom;
    const pasoY = casillas.altoCasilla * cam.zoom;
    if (Math.min(pasoX, pasoY) < PASO_MIN_PX) return;

    // Rectángulo del mapa en pantalla, recortado a lo que se ve.
    const izq = cam.x;
    const arriba = cam.y;
    const x0 = Math.max(izq, 0);
    const x1 = Math.min(izq + casillas.ancho * cam.zoom, vistaW);
    const y0 = Math.max(arriba, 0);
    const y1 = Math.min(arriba + casillas.alto * cam.zoom, vistaH);
    if (x0 >= x1 || y0 >= y1) return;

    // Con grosor impar, la línea va al centro del píxel para que no salga borrosa.
    const medio = Math.round(grosor) % 2 === 1 ? 0.5 : 0;

    ctx.save();
    ctx.strokeStyle = estilo.color;
    ctx.lineWidth = grosor;
    ctx.globalAlpha = opacidad;
    ctx.beginPath();

    // Índices de la primera y la última línea visibles en cada eje (hay columnas + 1 líneas).
    const iMin = Math.max(0, Math.ceil((x0 - izq) / pasoX));
    const iMax = Math.min(casillas.columnas, Math.floor((x1 - izq) / pasoX + 1e-9));
    for (let i = iMin; i <= iMax; i++) {
      const x = Math.round(izq + i * pasoX) + medio;
      ctx.moveTo(x, y0);
      ctx.lineTo(x, y1);
    }

    const jMin = Math.max(0, Math.ceil((y0 - arriba) / pasoY));
    const jMax = Math.min(casillas.filas, Math.floor((y1 - arriba) / pasoY + 1e-9));
    for (let j = jMin; j <= jMax; j++) {
      const y = Math.round(arriba + j * pasoY) + medio;
      ctx.moveTo(x0, y);
      ctx.lineTo(x1, y);
    }

    ctx.stroke();
    ctx.restore();
  }

  onMount(() => {
    const observador = new ResizeObserver(([entrada]) => {
      const primera = !ancho;
      dpr = window.devicePixelRatio || 1;
      ancho = Math.floor(entrada.contentRect.width);
      alto = Math.floor(entrada.contentRect.height);
      if (primera) ajustarVista();
    });
    observador.observe(contenedor);
    window.addEventListener('pointerdown', alPulsarEnLaVentana, true);
    const dejarDeEscuchar = alRecibirAviso(alLlegarAviso);
    // Cómo pasa el cursor a una casilla del mapa abierto, para soltar fichas (ver $lib/arrastreFicha)
    // Con `agarre` (el punto por el que se cogió la ficha), lo que cuenta es dónde queda el centro
    // de la ficha, no el cursor: así cae donde se ve.
    const dejarDeResolver = arrastre.registrarTablero((clientX, clientY, lados, agarre) => {
      const id = idMapa();
      if (id === null) return null;
      const r = contenedor.getBoundingClientRect();
      const p = pantallaAMundo(cam, clientX - r.left, clientY - r.top);
      if (p.x < 0 || p.y < 0 || p.x >= casillas.ancho || p.y >= casillas.alto) return null;
      const w = lados[0] * casillas.anchoCasilla;
      const h = lados[1] * casillas.altoCasilla;
      const centro = agarre ? { x: p.x + (0.5 - agarre.x) * w, y: p.y + (0.5 - agarre.y) * h } : p;
      return { id_mapa: id, casilla: origenAlSoltar(casillas, centro.x, centro.y, lados) };
    });

    // Qué ficha hay bajo el cursor, para soltar encima a un jugador (ver $lib/arrastreJugador)
    const dejarDeResolverJugador = arrastreJugador.registrarTablero((clientX, clientY) => {
      const r = contenedor.getBoundingClientRect();
      const p = pantallaAMundo(cam, clientX - r.left, clientY - r.top);
      return fichaEnPunto(fichas, casillas, p.x, p.y)?.base.id ?? null;
    });

    // Dónde cae una decoración arrastrada desde el banco (ver $lib/modoCreador, `soltarDecoracionEn`)
    modoCreador.registrarTablero((clientX, clientY) => {
      if (idMapa() === null) return null;
      const r = contenedor.getBoundingClientRect();
      if (clientX < r.left || clientX > r.right || clientY < r.top || clientY > r.bottom) return null;
      const p = pantallaAMundo(cam, clientX - r.left, clientY - r.top);
      if (p.x < 0 || p.y < 0 || p.x > casillas.ancho || p.y > casillas.alto) return null;
      return { p, r: casillas };
    });

    return () => {
      observador.disconnect();
      window.removeEventListener('pointerdown', alPulsarEnLaVentana, true);
      dejarDeEscuchar();
      dejarDeResolver();
      dejarDeResolverJugador();
      modoCreador.registrarTablero(null);
      cancelAnimationFrame(rafId);
    };
  });
</script>

<svelte:window onkeydown={alPulsarEnter} onkeydowncapture={(e) => {
  // Esc mientras se apunta el AREA de una macro: se cancela la macro (y nada más: no cierra ventanas)
  if (apuntarArea.actual && e.key === 'Escape') {
    e.preventDefault();
    e.stopPropagation();
    apuntarArea.cancelar();
    return;
  }
  // Modo creador: Ctrl+C / Ctrl+V copian y pegan lo elegido (Selección y Decorado)
  if (modoCreador.activo && !esJugador && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (e.key === 'c' || e.key === 'v') && modoCreador.puedeCopiarPegar) {
    const t = /** @type {HTMLElement | null} */ (e.target);
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable || t.closest?.('[data-selector-color]'))) return;
    if (e.key === 'c') {
      // Sin nada elegido, Ctrl+C no hace nada (ni se traga la tecla)
      if (!modoCreador.copiar()) return;
    } else {
      if (!modoCreador.portapapeles) return;
      void modoCreador.pegar(casillas);
    }
    e.preventDefault();
    e.stopPropagation();
    return;
  }
  // Modo creador: Supr borra lo seleccionado de la mazmorra y Esc lo suelta (antes que nada: Supr no borra fichas)
  if (modoCreador.activo && !esJugador && (e.key === 'Delete' || e.key === 'Escape')) {
    const t = /** @type {HTMLElement | null} */ (e.target);
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable || t.closest?.('[data-selector-color]'))) return;
    if (e.key === 'Escape' && modoCreador.pintando) modoCreador.cancelar();
    else if (e.key === 'Escape' && decoraciones.armada) decoraciones.armar(null);
    else if (!haySeleccion(modoCreador.seleccion)) return;
    else if (e.key === 'Delete') void modoCreador.borrarSeleccion();
    else modoCreador.vaciarSeleccion();
    e.preventDefault();
    e.stopPropagation();
  }
}} />

<div
  class="tablero"
  class:arrastrando={panActivo}
  class:apuntando={!!apuntarArea.actual}
  class:creando={modoCreador.activo && !esJugador}
  bind:this={contenedor}
  data-destino="tablero"
  use:zonaSoltar={{ acepta: (a) => !esJugador && hayMapa && !vistaJugador.activa && a.some((x) => esImagenArrastrada(x, 'mapa')) }}
  data-conserva-foco
  role="application"
  aria-label="Tablero de juego"
  title={ayuda(modoCreador.activo && !esJugador ? "Modo edición\nClic central (arrastrar): mover el mapa\nRueda del ratón: cambiar zoom\nClic izquierdo: acción principal según herramienta seleccionada\nClic derecho: acción secundaría según herramienta seleccionada" : 
                                                  "Rueda del ratón: cambiar zoom\nClic izq sobre instancia: seleccionar instancia/s (si se mantiene pulsado ctrl puedes seleccionar varias)\nClic izq sobre instancia/s (arrastrar): mover instancias\nClic izq sobre tablero (arrastrar): mover tablero\nClick derecho (arrastrar): Dibujar una flecha\nClic central: hacer ping\nEnter cuando el origen de una flecha está sobre una instancia: mover la instancia\nEnter (en una batalla): pasar el turno\nCtrl+clic izq (arrastrar) en el fondo: área de selección\nDoble clic: centrar\nClic der (sobre una instancia): rotar\nCtrl+clic derecho (sobre una ficha): rotar espejo")}
  onwheel={alRueda}
  onpointerdown={alPresionar}
  onpointermove={alMover}
  onpointerup={alSoltar}
  onpointercancel={alCancelar}
  onpointerleave={() => (modoCreador.punteroMapa = null)}
  oncontextmenu={(e) => e.preventDefault()}
  ondblclick={() => ajustarVista()}
>
  <!-- El fondo: su imagen (ya cargada) o, sin imagen, un gris del tamaño del mapa -->
  <div class="capa-mundo" style:transform={transformCamara}>
    {#if imagenFondo}
      <img class="fondo" alt="" draggable="false" src={imagenFondo.src} style:width="{mapa?.ancho || 1000}px" style:height="{mapa?.alto || 1000}px" />
    {:else}
      <div class="fondo vacio" style:width="{mapa?.ancho || 1000}px" style:height="{mapa?.alto || 1000}px"></div>
    {/if}
  </div>
  <canvas bind:this={canvasSuelo}></canvas>
  <!-- Los decorados de la mazmorra: sobre el suelo y bajo la niebla, lo negro de fuera y los muros -->
  {#if decoradosDibujados.length}
    <div class="capa-mundo" style:transform={transformCamara}>
      {#each decoradosDibujados as d (d.id)}
        <img
          class="decorado" alt="" draggable="false" src={d.src}
          style:left="{d.x}px" style:top="{d.y}px" style:width="{d.w}px" style:height="{d.h}px"
          style:transform="rotate({d.rot}deg) scale({d.sx}, {d.sy})" style:opacity={d.opacidad}
        />
      {/each}
    </div>
  {/if}
  <canvas bind:this={canvasMazmorra}></canvas>
  <canvas bind:this={canvasRejilla}></canvas>
  <canvas bind:this={canvasFormas}></canvas>
  <!-- Las fichas, en orden de dibujo, y encima lo que se arrastra: dónde caerá (amarillo) y las fichas cogidas -->
  <div class="capa-mundo" style:transform={transformCamara} style:--zoom={cam.zoom}>
    {#each dibujadas as d (d.clave)}
      <FichaTablero v={d.v} />
    {/each}
    {#if enArrastre}
      {#each enArrastre.destinos as r, k (k)}
        <div class="destino" style:left="{r.x}px" style:top="{r.y}px" style:width="{r.w}px" style:height="{r.h}px"></div>
      {/each}
      {#each enArrastre.cogidas as d (d.clave)}
        <FichaTablero v={d.v} />
      {/each}
    {/if}
  </div>
  <canvas bind:this={canvasMarcas}></canvas>
  {#if apuntarArea.actual}
    <div class="aviso-apuntar">
      Elige dónde va el área{apuntarArea.actual.areas.length > 1 ? ` ${apuntarArea.actual.centros.length + 1} de ${apuntarArea.actual.areas.length}` : ''} (clic) · Esc o clic derecho para cancelar
    </div>
  {/if}
  {#if !hayMapa}
    <!-- Solo el host crea mapas: un jugador espera a que haga público alguno -->
    <div class="sin-mapa">{esJugador ? 'Espere a que el host haga público un mapa' : 'Crea un mapa'}</div>
  {:else if conversionImagen.convierte(mapa.id)}
    <div class="sin-mapa convirtiendo"><TextoConvirtiendo /></div>
  {:else if noLoVenLosJugadores}
    <div class="sin-mapa tapa">Los jugadores no ven este mapa</div>
  {/if}
  {#if vistaJugador.activa}
    <div class="rotulo-vista-jugador">VISTA JUGADOR</div>
  {/if}
</div>

<style>
  .rotulo-vista-jugador {
    position: absolute; top: 8px; left: 50%; transform: translateX(-50%); pointer-events: none; z-index: 3;
    background: rgba(30, 58, 95, 0.85); border: 1px solid #38bdf8; color: #e0f2fe; border-radius: 10px;
    padding: 1px 10px; font-size: 11px; font-weight: 600; letter-spacing: 0.06em;
  }
  .tablero {
    position: relative;
    width: 100%;
    height: 100%;
    overflow: hidden;
    background-color: #121212;
    cursor: grab;
    touch-action: none;
  }
  .sin-mapa.convirtiendo { color: #a1a1aa; font-size: 20px; background: rgba(18, 18, 18, 0.6); }
  .tablero.apuntando, .tablero.creando { cursor: crosshair; }
  .aviso-apuntar {
    position: absolute; top: 8px; left: 50%; transform: translateX(-50%); pointer-events: none;
    background: rgba(9, 9, 11, 0.85); border: 1px solid #3f3f46; border-radius: 6px; padding: 4px 10px; color: #e4e4e7; font-size: 12px;
  }
  /* Sin mapa: un mensaje gris centrado de fondo (no recoge el ratón) */
  .sin-mapa {
    position: absolute; inset: 0; display: flex; align-items: center; justify-content: center;
    color: #3f3f46; font-size: 28px; font-weight: 600; pointer-events: none; user-select: none;
  }
  .sin-mapa.tapa { background: #18181b; color: #52525b; font-size: 22px; z-index: 2; }
  .tablero.arrastrando {
    cursor: grabbing;
  }
  /* Capas en px del mapa: la cámara (posición y zoom) es su transform. No recogen el ratón: los eventos los gestiona el contenedor */
  .capa-mundo {
    position: absolute; left: 0; top: 0; width: 0; height: 0; transform-origin: 0 0; pointer-events: none; user-select: none;
  }
  .fondo { position: absolute; left: 0; top: 0; max-width: none; display: block; }
  .fondo.vacio { background: #1e1e1e; }
  .decorado { position: absolute; max-width: none; display: block; transform-origin: 50% 50%; object-fit: fill; }
  /* Dónde caerá la ficha que se arrastra (el borde mide 2 px en pantalla con cualquier zoom) */
  .destino {
    position: absolute; box-sizing: border-box; background: rgba(250, 204, 21, 0.18);
    border: calc(2px / var(--zoom)) solid rgba(250, 204, 21, 0.9);
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none; /* los eventos los gestiona el contenedor */
  }
</style>