// src-tauri/src/lib.rs
mod red;
mod tablero_general;

use tauri::{Emitter, Manager};

use red::comandos::{
    abrir_sala, asignar_propietario, cerrar_sala, comprobar_version_web, estado_sala, eliminar_jugador, expulsar_jugador, guardar_config_red, obtener_config_red,
    obtener_jugadores, poner_contrasena, quitar_propietario, regenerar_enlace,
};

use tablero_general::almacen::Almacen;
use tablero_general::conjuntos::{
    anadir_conjunto_de_serie, anadir_de_biblioteca, crear_conjunto_vacio, borrar_conjunto, borrar_de_biblioteca, guardar_en_biblioteca,
    importar_conjunto, listar_biblioteca_conjuntos, obtener_conjunto_activo, obtener_conjuntos_parametros, renombrar_conjunto, usar_conjunto,
};
use tablero_general::archivos_defecto::{guardar_archivos_texto_defecto, obtener_archivos_texto_defecto};
use tablero_general::escalas::{guardar_escala_resultado, obtener_ejemplos_escala, obtener_escala_resultado};
use tablero_general::rangos::{borrar_lista_rangos, crear_lista_rangos, modificar_lista_rangos, obtener_listas_rangos};
use tablero_general::batalla::{
    borrar_grupo_batalla, crear_grupo_batalla, empezar_batalla, fusionar_grupos_batalla, mover_a_grupo_batalla, pasar_turno,
    renombrar_grupo_batalla, terminar_batalla,
};
use tablero_general::dados::{limpiar_chat, tirar_dado};
use tablero_general::macros::{
    asociar_macro, borrar_macro, desasociar_macro, ejecutar_macro, guardar_macro, importar_macros_ficha, obtener_asociaciones_macro, obtener_macros, preparar_macro,
    validar_macro,
};
use tablero_general::plantilla::{guardar_plantilla, importar_imagen_base64, leer_plantilla};
use tablero_general::estado;
use tablero_general::partidas;
use tablero_general::partida::{
    corregir_tamanos_mapas, migrar_fondos_antiguos, cancelar_borrador_entidad_en,
    AppState, abrir_archivo_en_sistema, avisar_tablero, borrar_entidad, borrar_mapa, cancelar_borrador_entidad,
    borrar_definicion_parametro, modificar_definicion_parametro, crear_definicion_parametro, reordenar_definiciones_parametros,
    obtener_definiciones_variables, crear_definicion_variable, modificar_definicion_variable, mover_variable_a_grupo, borrar_definicion_variable,
    reordenar_definiciones_variables, ocultar_instancia, poner_paso_valor,
    obtener_grupos_variables, crear_grupo_variables, renombrar_grupo_variables, borrar_grupo_variables,
    crear_documento_texto, crear_entidad, crear_mapa, crear_zona,
    descartar_archivos_borrador, eliminar_zona, guardar_archivo_texto, importar_archivo, adjuntar_imagen_base64,
    importar_imagen, iniciar_autoguardado, iniciar_borrador_entidad, leer_archivo_texto,
    abrir_partida, borrar_partida, crear_partida, obtener_partidas, renombrar_partida,
    modificar_entidad, modificar_mapa, modificar_zona, obtener_banco_entidades, obtener_definiciones_parametros,
    obtener_dir_datos,
    obtener_historial_personal, obtener_historial_tiradas, obtener_instancias_activas,
    instanciar_entidad, instanciar_entidades, borrar_entidades, restaurar_papelera, cerrar_partida, mover_instancia, mover_instancias, asignar_instancias_a_mapa, borrar_instancia, modificar_valor_actual, rotar_instancia, espejar_instancia, poner_luz, poner_luz_ficha,
    reordenar_instancias, compartir_mapa, abrir_mapa, editar_mazmorra, deshacer_mazmorra, rehacer_mazmorra, leer_mapa_de_imagen, cargar_mapa_de_imagen, exportar_mapa, exportar_zona, importar_zona, obtener_vista_jugadores, alternar_puerta, poner_restriccion_jugadores, obtener_restriccion_jugadores,
    obtener_mapas_zona, obtener_miniatura, guardar_miniatura_ficha, obtener_zonas, renombrar_archivo_adjunto,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Todo se guarda en el directorio de datos de la app, nunca en el directorio de trabajo.
            // Cada partida es una carpeta dentro de `<raiz>/partidas/`.
            let raiz = app.path().app_data_dir()?;
            std::fs::create_dir_all(&raiz)?;

            // Una sola partida suelta en la raíz (formato antiguo) pasa a ser «Partida 1»
            if partidas::migrar_formato_antiguo(&raiz)? {
                eprintln!("[partida] datos antiguos movidos a «{}»", partidas::PRIMERA);
            }
            let (nombre, recien_creada) = partidas::elegir_inicial(&raiz)?;
            partidas::guardar_ultima(&raiz, &nombre);
            let dir = partidas::ruta_partida(&raiz, &nombre);
            let almacen = Almacen::abrir(&dir)?;

            // Solo en desarrollo: trae los archivos que el sistema antiguo dejaba en src-tauri/.
            // Solo a una partida recién creada: en una existente (o una nueva que crees luego)
            // mezclaría datos viejos con los tuyos.
            #[cfg(debug_assertions)]
            {
                if let (true, Ok(cwd)) = (recien_creada, std::env::current_dir()) {
                    let copiados = almacen.migrar_desde(&cwd);
                    if !copiados.is_empty() {
                        eprintln!("[partida] migrados desde {}: {:?}", cwd.display(), copiados);
                    }
                }
            }
            #[cfg(not(debug_assertions))]
            let _ = recien_creada;

            let (mut estado_inicial, informe) = match estado::cargar(&almacen) {
                Ok(r) => r,
                Err(e) => {
                    // Sin esto la app se cerraría sin decir por qué (p. ej. una partida de una versión más nueva)
                    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                    app.dialog().message(e.clone()).title("OpenRoll no puede abrir la partida").kind(MessageDialogKind::Error).blocking_show();
                    return Err(e.into());
                }
            };
            eprintln!("[partida] datos en {} · {:?}", dir.display(), informe);
            migrar_fondos_antiguos(&mut estado_inicial, &almacen);
            corregir_tamanos_mapas(&mut estado_inicial, &almacen);

            // Consolida los deltas pendientes en el snapshot al arrancar (mantiene corto el log).
            if informe.conviene_compactar() {
                if let Err(e) = estado::compactar(&almacen, &estado_inicial) {
                    eprintln!("[partida] {e}");
                }
            }

            let state = AppState::nuevo(estado_inicial, almacen, raiz);
            // La sala avisa al front de cada cambio (abrir, progreso, conectados...) y recibe los deltas
            let avisador = app.handle().clone();
            state.red.al_cambiar(move || {
                let _ = avisador.emit("sala-cambiada", ());
            });
            // Lo que el jugador pide al host se ejecuta con las mismas funciones que los comandos de Tauri, y la
            // pantalla del host se entera (relee, o pinta el ping de un jugador)
            let emisor = app.handle().clone();
            state.red.poner_emisor(move |evento, payload| {
                let _ = emisor.emit(evento, payload);
            });
            let (handle, red) = (app.handle().clone(), state.red.clone());
            state.red.poner_ejecutor(move |jugador, peticion| red::peticiones::ejecutar(&handle, &red, jugador, peticion));
            // Si un jugador se va con una ficha nueva a medias (sala cerrada, expulsado...), se anula su borrador
            let limpiador = app.handle().clone();
            state.red.poner_limpiador(move |ids| {
                let estado = limpiador.state::<AppState>();
                for id in ids {
                    cancelar_borrador_entidad_en(id, vec![], &estado);
                }
            });
            red::instalar(state.red.clone());
            app.manage(state);
            iniciar_autoguardado(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Cerrar la ventana (la única) cierra la aplicación: se vacía la papelera y se guarda.
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                cerrar_partida(&window.state::<AppState>());
            }
        })
        .invoke_handler(tauri::generate_handler![
            tirar_dado,
            obtener_macros,
            obtener_asociaciones_macro,
            validar_macro,
            guardar_macro,
            borrar_macro,
            asociar_macro,
            desasociar_macro,
            ejecutar_macro,
            preparar_macro,
            importar_macros_ficha,
            limpiar_chat,
            guardar_plantilla,
            leer_plantilla,
            importar_imagen_base64,
            adjuntar_imagen_base64,
            empezar_batalla,
            terminar_batalla,
            pasar_turno,
            crear_grupo_batalla,
            renombrar_grupo_batalla,
            borrar_grupo_batalla,
            mover_a_grupo_batalla,
            fusionar_grupos_batalla,
            obtener_zonas,
            obtener_definiciones_parametros,
            crear_definicion_parametro,
            borrar_definicion_parametro,
            modificar_definicion_parametro,
            reordenar_definiciones_parametros,
            obtener_definiciones_variables,
            crear_definicion_variable,
            modificar_definicion_variable,
            mover_variable_a_grupo,
            borrar_definicion_variable,
            reordenar_definiciones_variables,
            ocultar_instancia,
            poner_paso_valor,
            obtener_grupos_variables,
            crear_grupo_variables,
            renombrar_grupo_variables,
            borrar_grupo_variables,
            obtener_conjuntos_parametros,
            anadir_conjunto_de_serie,
            crear_conjunto_vacio,
            usar_conjunto,
            obtener_escala_resultado,
            tablero_general::conjuntos::obtener_huella_conjunto,
            obtener_listas_rangos,
            crear_lista_rangos,
            modificar_lista_rangos,
            borrar_lista_rangos,
            guardar_escala_resultado,
            obtener_archivos_texto_defecto,
            guardar_archivos_texto_defecto,
            obtener_ejemplos_escala,
            renombrar_conjunto,
            borrar_conjunto,
            obtener_conjunto_activo,
            importar_conjunto,
            listar_biblioteca_conjuntos,
            guardar_en_biblioteca,
            anadir_de_biblioteca,
            borrar_de_biblioteca,
            obtener_partidas,
            crear_partida,
            abrir_partida,
            borrar_partida,
            renombrar_partida,
            obtener_mapas_zona,
            obtener_banco_entidades,
            obtener_instancias_activas,
            instanciar_entidad,
            instanciar_entidades,
            mover_instancia,
            mover_instancias,
            asignar_instancias_a_mapa,
            borrar_instancia,
            modificar_valor_actual,
            rotar_instancia,
            espejar_instancia,
            poner_luz,
            poner_luz_ficha,
            reordenar_instancias,
            compartir_mapa,
            abrir_mapa,
            editar_mazmorra,
            deshacer_mazmorra,
            rehacer_mazmorra,
            leer_mapa_de_imagen,
            cargar_mapa_de_imagen,
            exportar_mapa,
            exportar_zona,
            importar_zona,
            tablero_general::decoraciones::obtener_decoraciones,
            tablero_general::decoraciones::importar_decoraciones,
            tablero_general::decoraciones::renombrar_decoracion,
            tablero_general::decoraciones::borrar_decoracion,
            obtener_vista_jugadores,
            alternar_puerta,
            poner_restriccion_jugadores,
            obtener_restriccion_jugadores,
            estado_sala,
            abrir_sala,
            cerrar_sala,
            obtener_config_red,
            guardar_config_red,
            comprobar_version_web,
            regenerar_enlace,
            poner_contrasena,
            expulsar_jugador,
            eliminar_jugador,
            obtener_jugadores,
            asignar_propietario,
            quitar_propietario,
            obtener_historial_tiradas,
            obtener_historial_personal,
            crear_zona,
            eliminar_zona,
            modificar_zona,
            crear_mapa,
            modificar_mapa,
            borrar_mapa,
            obtener_dir_datos,
            importar_imagen,
            avisar_tablero,
            crear_entidad,
            borrar_entidad,
            borrar_entidades,
            restaurar_papelera,
            modificar_entidad,
            importar_archivo,
            guardar_archivo_texto,
            leer_archivo_texto,
            crear_documento_texto,
            renombrar_archivo_adjunto,
            abrir_archivo_en_sistema,
            descartar_archivos_borrador,
            iniciar_borrador_entidad,
            cancelar_borrador_entidad,
            obtener_miniatura,
            guardar_miniatura_ficha,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
