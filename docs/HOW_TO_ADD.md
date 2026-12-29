# Cómo agregar cosas

Sólo está lo que el compilador y las pruebas no avisan. Para lo demás, sigue los errores.

## Una versión de nndsk-ro-proton

1. En [`descriptor.rs`](../crates/ro-launcher-app/src/tools/artifacts/descriptor.rs), deja el
   descriptor anterior con su propia constante y agrega el nuevo. `MANAGED_RUNNER_ID` y
   `MANAGED_RUNNER_LABEL` pasan a la nueva. Nunca reescribas uno publicado: su identidad da nombre a
   la carpeta donde están instalados los juegos.
2. Agrega su contenido esperado en `nndsk_release`
   ([`payload.rs`](../crates/ro-launcher-app/src/tools/artifacts/payload.rs)). Si falta, una prueba lo
   dice.
3. Suma la huella de la nueva a `every_managed_proton_keeps_the_prefix_identity_it_shipped_with`
   ([`identity.rs`](../crates/ro-launcher-app/src/tools/runtime/identity.rs)). Las anteriores no
   cambian: si una cambia, el error está en el código, no en la prueba.

Nadie avisa de esto:

- La URL y el SHA-256 que prueba el CI están escritos en
  [`runtime.yml`](../.github/workflows/runtime.yml).
- [`NNDSK_RO_PROTON.md`](NNDSK_RO_PROTON.md) describe la versión vigente.
- La versión nueva no hereda la compatibilidad con Gepard de la anterior. No la agregues a
  `observed_runtime_spec` sin una prueba real de esa versión.

## Otro runner administrado

El catálogo decide si se reconoce, se descarga, necesita 32 bits en el host y qué DXVK lleva. Aparte:

- Que esté en el catálogo no lo ofrece al jugador. Eso lo decide `OFFERED`, en
  [`discover.rs`](../crates/ro-launcher-app/src/tools/runners/discover.rs).
- Dos pruebas fijan la lista exacta del catálogo y la de runners ofrecidos. Fallan a propósito:
  actualízalas sólo si querías cambiar esas listas.

## Una herramienta de combate

Agrégala a `CombatTools`
([`launcher/combat.rs`](../crates/ro-launcher-app/src/tools/launcher/combat.rs)), a `CombatTool` y a
`ToolChanges`. El compilador pide entonces pararla al cerrar el juego o la app, contarla como activa y
actualizarla en vivo.

Nadie avisa de estos cinco lugares:

| Dónde                                                                              | Si se olvida                                                  |
| ---------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| `launches_like` en [`api/play.rs`](../crates/ro-launcher-app/src/api/play.rs)      | Editarla mientras abre el juego cancela el inicio             |
| `follow`, al cambiar de cliente, en [`combat.rs`][ventana]                         | Muestra el estado del cliente anterior                        |
| `follow`, la lista de herramientas, en [`combat.rs`][ventana]                      | Su interruptor no refleja si está activa                      |
| `any` en `running_changes`, en [`combat.rs`][ventana]                              | Sus cambios no llegan al juego abierto                        |
| `sync` en [`ui/combat/mod.rs`](../crates/ro-launcher-desktop/src/ui/combat/mod.rs) | Sus diales no se refrescan si el valor cambia desde otro lado |

[ventana]: ../crates/ro-launcher-desktop/src/launcher/combat.rs
