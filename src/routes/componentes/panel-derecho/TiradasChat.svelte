<!-- src/routes/componentes/panel-derecho/TiradasChat.svelte -->
<!-- Tiradas y chat integrados en el mismo recuadro: la lista arriba y la caja de comandos abajo. -->
<script>
  import { ajustesVista, ayuda } from "$lib/ajustesVista.svelte";
  import ListaTiradas from "./ListaTiradas.svelte";
  import EntradaComando from "./EntradaComando.svelte";
  import { tiradas } from "$lib/tiradas.svelte";
  import { esJugador } from "$lib/modo";

  // Ctrl (o Cmd) + rueda sobre el chat cambia el tamaño de su texto (sin Ctrl, la rueda desplaza la lista como siempre). El
  // `preventDefault` evita además el zoom de la página que haría el navegador de un jugador. Ctrl + 0 lo deja como estaba.
  /** @param {WheelEvent} e */
  function alRueda(e) {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    if (e.deltaY !== 0) ajustesVista.cambiarEscalaChat(e.deltaY < 0 ? 1 : -1);
  }

  /** @param {KeyboardEvent} e */
  function alPulsarTecla(e) {
    if ((e.ctrlKey || e.metaKey) && e.key === "0") {
      e.preventDefault();
      ajustesVista.restablecerEscalaChat();
    }
  }
</script>

<div class="cabecera">
  <span class="titulo-mini">TIRADAS</span>
  <!-- En privado, las tiradas que haga no llegan a los demás jugadores (las ven el host y quien tira) -->
  <button
      type="button"
      class="filtro"
      class:activo={!tiradas.publica}
      aria-pressed={!tiradas.publica}
      data-conserva-foco
      title={ayuda(tiradas.publica
        ? esJugador ? "Los demás ven tus tiradas. Pulsa para tirar en privado" : "Los jugadores ven tus tiradas. Pulsa para tirar en privado"
        : esJugador ? "Solo tú y el host veis tus tiradas. Pulsa para que las vean todos" : "Solo tú ves tus tiradas. Pulsa para que las vean los jugadores")}
      onclick={() => (tiradas.publica = !tiradas.publica)}
    >
      {tiradas.publica ? "Tirada pública" : "Tirada privada"}
  </button>
</div>
<!-- data-conserva-foco: escribir o pulsar en el chat no quita el foco a la ficha (de ella salen las variables) -->
<div
  class="recuadro-chat-tiradas"
  data-conserva-foco
  role="group"
  style:--escala-chat={ajustesVista.escalaChat}
  onwheel={alRueda}
  onkeydown={alPulsarTecla}
>
  <ListaTiradas />
  <EntradaComando />
</div>

<style>
  .cabecera { display: flex; justify-content: space-between; align-items: center; margin-bottom: 3px; }
  .titulo-mini { font-size: 10px; font-weight: bold; color: #71717a; display: block; }
  .filtro {
    background: #1c1c1f;
    border: 1px solid #27272a;
    color: #a1a1aa;
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 3px;
    cursor: pointer;
    line-height: normal;
  }
  .filtro:hover { background: #27272a; color: #f4f4f5; }
  .filtro.activo { background: #27272a; color: #ffffff; border-color: #3f3f46; font-weight: bold; }
  .recuadro-chat-tiradas {
    flex: 1;
    background: #09090b;
    border: 1px solid #27272a;
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
</style>
