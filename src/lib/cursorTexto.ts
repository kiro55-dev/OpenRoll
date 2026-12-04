// Dónde está el cursor de un <textarea> en la ventana (el navegador no lo dice): se pinta una copia invisible del texto hasta el cursor
// con las mismas letras y márgenes y se mide dónde acaba. Sirve para poner junto al cursor la lista del autocompletado.
export interface PuntoCursor {
  izquierda: number;
  arriba: number;
  abajo: number;
}

const ESTILOS = [
  "boxSizing", "width", "height", "overflowX", "overflowY", "borderTopWidth", "borderRightWidth", "borderBottomWidth", "borderLeftWidth",
  "paddingTop", "paddingRight", "paddingBottom", "paddingLeft", "fontStyle", "fontVariant", "fontWeight", "fontStretch", "fontSize",
  "lineHeight", "fontFamily", "textAlign", "textTransform", "textIndent", "letterSpacing", "wordSpacing", "tabSize"
] as const;

export function puntoDelCursor(ta: HTMLTextAreaElement, posicion: number): PuntoCursor {
  const caja = ta.getBoundingClientRect();
  const estilo = getComputedStyle(ta);
  const copia = document.createElement("div");
  for (const k of ESTILOS) copia.style[k] = estilo[k];
  Object.assign(copia.style, { position: "fixed", visibility: "hidden", left: "-9999px", top: "0", whiteSpace: "pre-wrap", overflowWrap: "break-word", overflow: "hidden" });
  copia.textContent = ta.value.slice(0, posicion);
  const marca = document.createElement("span");
  marca.textContent = ta.value.slice(posicion) || ".";
  copia.appendChild(marca);
  document.body.appendChild(copia);
  const alto = parseFloat(estilo.lineHeight) || marca.offsetHeight || 16;
  const izquierda = caja.left + marca.offsetLeft - ta.scrollLeft;
  const arriba = caja.top + marca.offsetTop - ta.scrollTop;
  copia.remove();
  // Sin salirse del cuadro (si el cursor queda fuera por el desplazamiento)
  const y = Math.min(Math.max(arriba, caja.top), caja.bottom - alto);
  return { izquierda: Math.min(Math.max(izquierda, caja.left), caja.right), arriba: y, abajo: y + alto };
}
