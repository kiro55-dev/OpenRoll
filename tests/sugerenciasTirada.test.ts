// Autocompletado de la caja de tiradas (src/lib/sugerenciasTirada.ts).
import { describe, expect, it } from "vitest";
import { aplicarSugerencia, sugerencias, terminoEnCursor } from "$lib/sugerenciasTirada";

const param = (id: number, clave: string, tipo: "Numero" | "Texto" = "Numero", tiene_maximo = false): any => ({
  id, clave, tiene_maximo, valor_por_defecto: tipo === "Numero" ? { Numero: 5 } : { Texto: "x" }, representar_mapa: null, visibilidad: "Variable"
});
const variable = (id: number, nombre: string, abreviatura = ""): any => ({ id, nombre, abreviatura });

const parametros = [param(1, "Vida", "Numero", true), param(2, "Armadura"), param(3, "Velocidad"), param(4, "Rango arma"), param(5, "Raza", "Texto")];
const variables = [variable(1, "Fuerza", "f"), variable(2, "Destreza", "des"), variable(3, "Conocimiento arcano", "arc"), variable(4, "Acrobacia")];

const termino = (texto: string, cursor = texto.length) => terminoEnCursor(texto, cursor);
const etiquetas = (texto: string) => {
  const t = termino(texto);
  return t ? sugerencias(t, parametros, variables).map((s) => s.etiqueta) : null;
};

describe("terminoEnCursor", () => {
  it("un @ empieza un parámetro; letras sueltas, una variable", () => {
    expect(termino("1d20 + @ve")).toMatchObject({ inicio: 7, consulta: "ve", tipo: "parametro" });
    expect(termino("2d6 + fu")).toMatchObject({ inicio: 6, consulta: "fu", tipo: "variable" });
    expect(termino("des")).toMatchObject({ inicio: 0, consulta: "des", tipo: "variable" });
  });

  it("el nombre de un parámetro y el de una variable admiten espacios", () => {
    expect(termino("1d20 + @rango ar")).toMatchObject({ consulta: "rango ar", tipo: "parametro" });
    expect(termino("1d20 + conocimiento ar")).toMatchObject({ consulta: "conocimiento ar", tipo: "variable" });
  });

  it("dados, números y lo vacío no sugieren nada", () => {
    expect(termino("")).toBeNull();
    expect(termino("1d20")).toBeNull();
    expect(termino("1d20 + 3")).toBeNull();
    expect(termino("1d20 + ")).toBeNull();
    expect(termino("1d20adv")).toBeNull();
  });

  it("después de un operador de comparación o de «vs» empieza otro término", () => {
    expect(termino("1d100 <= ac")).toMatchObject({ consulta: "ac", tipo: "variable" });
    expect(termino("1d100 vs ac")).toMatchObject({ consulta: "ac", tipo: "variable" });
    expect(termino("1d20 >= @v")).toMatchObject({ consulta: "v", tipo: "parametro" });
    // «vs» pegado a letras es solo un nombre
    expect(termino("vsa")).toMatchObject({ consulta: "vsa" });
  });

  it("la palabra «Batalla» del principio no es un término", () => {
    expect(termino("batalla @ve")).toMatchObject({ inicio: 8, consulta: "ve", tipo: "parametro" });
    expect(termino("Batalla 1d20 + @ve")).toMatchObject({ consulta: "ve", tipo: "parametro" });
    expect(termino("BATALLA des")).toMatchObject({ consulta: "des", tipo: "variable" });
    expect(termino("batalla ")).toBeNull();
    expect(termino("batalla")).toMatchObject({ consulta: "batalla", tipo: "variable" });
  });

  it("mira solo hasta el cursor", () => {
    expect(termino("1d20 + fu + 3", 9)).toMatchObject({ consulta: "fu" });
  });

  it("los espacios finales no entran en el término", () => {
    expect(termino("1d20 + fu  ")).toMatchObject({ inicio: 7, fin: 9, consulta: "fu" });
  });
});

describe("sugerencias", () => {
  it("con @ solo salen parámetros numéricos, y los que tienen máximo también con .max", () => {
    expect(etiquetas("@")).toEqual(["@Vida", "@Vida.max", "@Armadura", "@Velocidad", "@Rango arma"]);
  });

  it("filtra por nombre sin mirar mayúsculas ni acentos, empezando por los que empiezan igual", () => {
    expect(etiquetas("@ve")).toEqual(["@Velocidad"]);
    expect(etiquetas("@ARMA")).toEqual(["@Armadura", "@Rango arma"]);
    expect(etiquetas("@vida.m")).toEqual(["@Vida.max"]);
    expect(etiquetas("@rango  ar")).toEqual(["@Rango arma"]);
  });

  it("un texto o un parámetro inexistente no sugiere nada", () => {
    expect(etiquetas("@raza")).toEqual([]);
    expect(etiquetas("@zzz")).toEqual([]);
  });

  it("una variable solo sale si su abreviatura (o su nombre, si no tiene) EMPIEZA como lo escrito", () => {
    expect(etiquetas("acro")).toEqual(["Acrobacia"]);
    expect(etiquetas("d")).toEqual(["des"]);
    // Su nombre no cuenta si tiene abreviatura, ni lo que solo contiene el texto
    expect(etiquetas("fu")).toEqual([]);
    expect(etiquetas("conoc")).toEqual([]);
    expect(etiquetas("rc")).toEqual([]);
    // «co»: las de abreviatura com y con, no «Conocimiento arcano» (arc) ni «Salvación de Constitución» (scon)
    const defs = [variable(1, "Competencia", "com"), variable(2, "Conocimiento arcano", "arc"), variable(3, "Salvación de Constitución", "scon"), variable(4, "Constitución", "con"), variable(5, "Éxitos contra la muerte")];
    expect(sugerencias(termino("co")!, parametros, defs).map((s) => s.etiqueta)).toEqual(["com", "con"]);
    expect(sugerencias(termino("exi")!, parametros, defs).map((s) => s.etiqueta)).toEqual(["Éxitos contra la muerte"]);
    // La que se escribe exactamente igual, primero
    const dos = [variable(1, "Constitución", "cons"), variable(2, "Con algo", "con")];
    expect(sugerencias(termino("con")!, parametros, dos).map((s) => s.etiqueta)).toEqual(["con", "cons"]);
  });

  it("si lo escrito ya es la única opción completa, no se ofrece nada", () => {
    expect(etiquetas("des")).toEqual([]);
    expect(etiquetas("@velocidad")).toEqual([]);
    expect(etiquetas("f")).toEqual([]);
  });
});

describe("aplicarSugerencia", () => {
  it("sustituye el término y conserva lo de antes y lo de después del cursor", () => {
    const texto = "1d20 + @ve + 3";
    const t = terminoEnCursor(texto, 10)!;
    expect(aplicarSugerencia(texto, t, "@Velocidad")).toEqual({ texto: "1d20 + @Velocidad + 3", cursor: 17 });
    const v = terminoEnCursor("2d6 + fu", 8)!;
    expect(aplicarSugerencia("2d6 + fu", v, "f")).toEqual({ texto: "2d6 + f", cursor: 7 });
  });
});
