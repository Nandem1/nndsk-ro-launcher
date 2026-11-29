# Herramientas de juego e input

AutoPot, AutoBuff, Spammer y Discord Rich Presence actúan sobre un cliente ya `Running`. Leen memoria
por la sesión compartida (ver [03](03-sessions-memory.md)) y escriben input a través de un único
worker uinput priorizado.

```mermaid
flowchart TB
    MS[MemorySessionRegistry] --> AP[AutoPot]
    MS --> AB[AutoBuff]
    MS --> PR[Presence worker]
    PR -- IPC local --> DC[Discord]
    ID["ro-inputd (evdev, triggers)"] -- JSON --> SP[Spammer loop]
    AP --> GW[InputGateway]
    AB --> GW
    SP --> GW
    GW --> UW["Worker uinput<br/>colas alta/normal"]
    UW --> OS[Dispositivo virtual uinput]
```

## Responsabilidades

| Herramienta | Qué hace                                                       | Código                                                |
| ----------- | -------------------------------------------------------------- | ----------------------------------------------------- |
| AutoPot     | Lee HP/SP y envía teclas de poción; incluye asistentes de scan de direcciones | [`tools/autopot/`](../src-tauri/src/tools/autopot/)   |
| AutoBuff    | Reaplica buffs según reglas sobre estados leídos               | [`tools/autobuff/`](../src-tauri/src/tools/autobuff/) |
| Spammer     | Ciclos tecla+clic activados por teclas físicas                 | [`tools/spammer/`](../src-tauri/src/tools/spammer/)   |
| Presence    | Lee snapshot del personaje y publica actividad en Discord      | [`tools/presence/`](../src-tauri/src/tools/presence/) |
| Input       | Gateway y worker uinput compartidos                            | [`tools/input/`](../src-tauri/src/tools/input/)       |

La lógica pura (perfiles, reglas, temporización) vive en [`ro-tools-core`](../crates/ro-tools-core/src/)
detrás de puertos (`MemoryReader`, `KeyPressWriter`, `HeldKeyWriter`, `SpamCycleWriter`); los adaptadores
Linux están en [`ro-tools-linux`](../crates/ro-tools-linux/src/).

## Input

- Hay **un** worker uinput persistente con colas acotadas (alta prioridad 8, normal 32). Las
  herramientas piden un `GatewayWriter` por fuente (`InputSource`); el spammer usa un writer con
  temporización propia de ciclo.
- `ro-inputd` es un sidecar **separado** que solo escucha teclas disparadoras vía evdev y las emite como
  JSON por stdout; lo lanza el loop del Spammer con `--triggers … --json` y `kill_on_drop`. No comparte
  privilegios, protocolo ni lifecycle con `ro-sessiond`.
- El `InputGateway` y su worker no se apagan al detener clientes ni herramientas; solo
  `shutdown_launcher_services` lo hace, en `RunEvent::Exit`.

## Ciclo de vida con varios clientes

AutoPot, AutoBuff y Spammer son **globales**, no por cliente: hay un handle de cada uno en `GameState`.
Para que nunca actúen sobre un cliente equivocado, se detienen en cada cambio del conjunto de clientes:

```mermaid
stateDiagram-v2
    [*] --> SinClientes
    SinClientes --> UnCliente: launch_game
    UnCliente --> VariosClientes: launch_game (detiene)
    VariosClientes --> VariosClientes: launch_game (detiene)
    VariosClientes --> UnCliente: sale uno (no detiene)
    UnCliente --> SinClientes: sale o stop del último (detiene)
```

"(detiene)" significa que se detienen AutoPot, AutoBuff y Spammer; en `UnCliente` el usuario puede
iniciarlas y detenerlas libremente.

- **Abrir otro cliente:** `commands/launcher.rs` toma `tool_lifecycle`, comprueba si ya había clientes y,
  si los había, reserva el lanzamiento y detiene AutoPot, AutoBuff y Spammer antes de lanzar. Si la
  detención falla, el lanzamiento se rechaza y la reserva se libera.
- **`stop_game`:** detiene las herramientas solo si el cliente era el único (`was_only_client`).
  `stop_all_games` siempre las detiene.
- **Salida espontánea del juego:** la tarea de salida toma `tool_lifecycle` y las detiene cuando
  `remaining_clients == 0`, en la misma sección crítica que la admisión de un cliente nuevo.
- Presence es independiente: cada cliente se registra al pasar a `Running` y se desregistra al salir;
  no se detiene por la llegada de otro cliente.

Código: [`commands/launcher.rs`](../src-tauri/src/commands/launcher.rs),
[`tools/launcher/session.rs`](../src-tauri/src/tools/launcher/session.rs) (`stop_game`,
`stop_combat_tools`, `spawn_exit_task`).

## Discord Rich Presence

Desactivado por defecto: lo habilita `rich_presence_enabled` en la configuración. Muestrea cada 2 s, exige
dos muestras estables y tolera hasta tres inválidas antes de limpiar la actividad. Los perfiles de memoria
vienen de [`resources/presence_profiles.json`](../src-tauri/resources/presence_profiles.json) y los nombres
de mapa de `map_names.json`; las direcciones pueden sobrescribirse desde la configuración de AutoPot.

El Application ID se resuelve en este orden, y el primero no vacío gana
([`transport.rs`](../src-tauri/src/tools/presence/transport.rs), `from_environment`):

1. variable de entorno `RO_LAUNCHER_DISCORD_APPLICATION_ID` en ejecución;
2. variable de entorno `DISCORD_APPLICATION_ID` en ejecución;
3. `RO_LAUNCHER_DISCORD_APPLICATION_ID` embebida al compilar (la release la toma de una variable del
   entorno `release` de GitHub);
4. `DISCORD_APPLICATION_ID` embebida al compilar.

Sin ID se usa `UnavailableTransport`: limpiar la actividad no hace nada, pero publicarla falla con
"Discord Application ID no configurado". El worker reporta cada error distinto una sola vez en
`diagnostics.log` y reintenta cada 5 s; el juego y las herramientas no se ven afectados. Diseño original
(histórico): [`legacy/features/DISCORD_RICH_PRESENCE_PLAN.md`](legacy/features/DISCORD_RICH_PRESENCE_PLAN.md).

## Invariantes

- Solo lectura de memoria; el input se emite como dispositivo virtual, nunca inyectando en el cliente.
- Cada lectura revalida `(pid, start_time)`; una identidad obsoleta invalida el acceso.
- Todo task de fondo tiene dueño, condición de término y limpieza. `GameState.tool_lifecycle` serializa
  el arranque y la parada de herramientas con la admisión de clientes y la limpieza del último cliente.
- Una herramienta de combate nunca sobrevive a un cambio del conjunto de clientes salvo cuando sale uno
  de varios; el usuario la vuelve a iniciar para el cliente que corresponda.
