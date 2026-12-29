# ADR-008: capas del backend y ventana reemplazable

| Campo                 | Valor                                                                     |
| --------------------- | ------------------------------------------------------------------------- |
| Estado                | Backend aceptado e implementado; el host GPUI es un plan, no una decisión |
| Fecha                 | 2026-12-28                                                                |
| Decisión              | Un solo crate de backend, un solo dueño del estado y límites comprobados  |
| Autoridad relacionada | [`AGENTS.md`](../../AGENTS.md)                                            |

## Contexto

El backend vivía dentro de `src-tauri`, así que probar otra interfaz obligaba a tocar todo. Además, 18
módulos dependían unos de otros en círculo: cambiar uno arrastraba a los demás. No había un dueño único
del estado, y un aviso fallido a la ventana podía dar por fallida una preparación que había terminado
bien.

## Decisión

1. `crates/ro-launcher-app` contiene la lógica de backend y no conoce Tauri ni otra interfaz. `src-tauri`
   se queda con la ventana, la descarga firmada de actualizaciones y el reinicio. Parte del flujo sigue
   en TypeScript; abajo está lo que falta por mover.
2. Un host crea un `Application` y llama a `api`. No accede a repositorios, sesiones ni
   leases; sólo conserva el permiso de reinicio que `api` le entrega.
3. Los avisos a la ventana son de mejor esfuerzo: no cambian el resultado de una operación.
4. El almacenamiento y la recuperación de prefixes (`prefix_store`) quedan debajo de las sesiones; la
   preparación (`prefix`) queda encima. El protocolo de locks, leases y recuperación no cambió.
5. [`tests/architecture.rs`](../../crates/ro-launcher-app/tests/architecture.rs) falla si una capa usa
   algo prohibido o si aparece un ciclo entre áreas. Es una barrera sobre el código fuente, no una
   garantía para cualquier forma posible de escribir una dependencia.

## Lo que se evita a propósito

- Repartir el backend en varios crates, un framework de inyección o repositorios genéricos.
- Convertir todos los errores de texto en enums: sólo donde quien llama actúe distinto.
- Cambiar locks, leases, recuperación, fingerprints o selección de runner a la vez que se mueve código.
- Mantener dos implementaciones de la misma lógica.

## Plan para GPUI

Primero, un binario aparte en Linux con un recorrido completo: arrancar, cargar servidores y settings,
resolver runner, comprobar, preparar, lanzar, observar, detener y cerrar. Tauri sigue siendo lo que se
publica hasta decidir con ese resultado.

Con ese recorrido pasa de TypeScript a Rust la lógica que ambas ventanas necesitan:

- protección contra copias antiguas al guardar servidores (`servers.store.ts`), lo más urgente;
- comprobar, preparar y volver a comprobar antes de jugar (`useLaunchGame.ts`);
- orden de escritura de settings (`settings.store.ts`);
- selección del runner efectivo (`resolveRunner.ts`);
- orden entre snapshot y eventos de clientes (`launcher.store.ts`).

Reglas para ese host: el backend corre en Tokio y la interfaz recibe resultados en su propio executor;
los logs tienen límite, el progreso se agrupa por operación, el estado conserva sólo lo último. Hoy
cualquier evento puede perderse, así que la vida de un cliente se entrega en orden o se concilia con el
estado que devuelve `api`; las operaciones síncronas que bloquean se sacan del hilo de la
interfaz. El updater se porta al final.
