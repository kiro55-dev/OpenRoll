// src/lib/enfocar.ts
// Acción de Svelte para un campo de texto que acaba de aparecer al editar un nombre: toma el foco y deja el texto seleccionado, así se
// puede escribir el nombre nuevo de una vez o tocar Enter para dejarlo como estaba.
export function enfocarYSeleccionar(el: HTMLInputElement) {
  el.focus();
  el.select();
}
