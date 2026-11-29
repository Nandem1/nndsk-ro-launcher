# Runtime y lanzamiento

El launcher no "ejecuta Wine": resuelve un runner efectivo, deriva un prefix aislado por servidor +
identidad del runner, y construye **un** entorno coherente para cada invocación. Esa decisión se toma
antes del spawn y no se reevalúa durante él.

```mermaid
flowchart TB
    SEL[Runner efectivo<br/>server.runner → global → Proton por defecto] --> CTX[Contexto Wine + prefix aislado]
    CTX --> VAL[Validar manifest del prefix y componentes]
    VAL --> PLAN[RuntimeProfile → RuntimePlan]
    PLAN --> COMPAT[Evaluar compatibilidad Gepard por hash]
    PLAN --> ENV[Entorno por InvocationTarget]
    ENV --> OP[RunnerOperation: lease + ro-sessiond]
    OP --> SPAWN[Spawn controlador]
    SPAWN --> ID[Observar juego por pid + start_time]
    ID --> REG[Registrar cliente: lease de memoria, Presence, tarea de salida]
```

## Selección de runner

Tres fuentes en orden fijo: `server.runner` no vacío, setting global, Proton-CachyOS administrado
(vía UMU). Un valor vacío no tapa el siguiente nivel. El catálogo nuevo ofrece solo nndsk-ro-proton y
el artefacto Wine 7.16 Staging/TkG; rutas fuera del catálogo se conservan como selecciones legacy sin
adoptarlas.

Código: [`tools/runners/`](../src-tauri/src/tools/runners/), [`utils/runner.rs`](../src-tauri/src/utils/runner.rs).

## Prefix

- La unidad de aislamiento es servidor + runner. El **manifest** (`.ro-launcher-prefix.json`) es la
  autoridad de identidad, no el nombre del directorio ni la etiqueta de UI.
- Un directorio no vacío desconocido no se adopta; un prefix custom no se migra, reescribe ni borra.
- Un rebuild administrado es transaccional: se conserva el prefix anterior hasta que el reemplazo
  termina y se restaura si falla, también tras la muerte del proceso.
- Nombre administrado v3: `prefixes/<server-token>-v3-<24 hex del PrefixFingerprint>`; v2 solo se
  reutiliza si coincide exactamente.

Código: [`tools/prefix/`](../src-tauri/src/tools/prefix/), [`tools/runtime/`](../src-tauri/src/tools/runtime/)
(`fingerprint.rs`, `identity.rs`). Justificación histórica: [ADR-002](legacy/adr/ADR-002-runtime-prefix-identity.md).
Catálogo de runners vigente: [nndsk-ro-proton](guides/NNDSK_RO_PROTON.md) y
[Wine 7.16](guides/WINE_716_RUNTIME.md).

## RuntimePlan y gráficos

`RuntimePlan` agrega runner, perfil gráfico, binding del prefix y requisito de WebView2. Las topologías
permitidas son variantes cerradas (`Dxvk`, `DgVoodooDxvk`), no un grafo genérico de capas.

| Runner / perfil      | DXVK efectivo                                            |
| -------------------- | -------------------------------------------------------- |
| Proton administrado  | Incluido en el runner                                    |
| Wine 7.16 compatible | 2.6.2 administrado dentro del prefix                     |
| Otro Wine            | Receta legacy winetricks (sin versión fijada)            |
| dgVoodoo             | Wrappers verificados en el directorio del juego → D3D11 → DXVK |

Game, patchers, OpenSetup y panel gráfico derivan su entorno del mismo plan (`InvocationTarget`). El
overlay dgVoodoo vive en el directorio del juego con manifest propio, no en el manifest del prefix.

## Compatibilidad por evidencia

El hash exacto de `gepard.dll` se compara contra un catálogo curado (SakuraRO → Wine 7.16 old-WoW64 +
DXVK 2.6.2; HoneyRO → Proton administrado). Un hash desconocido produce `Unknown` y, como mucho, una
recomendación; nunca cambia runner, prefix o entorno por sí solo. El launcher no modifica ni elude
Gepard/GameGuard.

## Flujo de `launch_game`

Orden observado en [`tools/launcher/session.rs`](../src-tauri/src/tools/launcher/session.rs):

1. asegurar runtime seleccionado y resolver contexto/prefix; rechazar si faltan componentes;
2. renderizar argumentos y elegir ejecutable (directo o patcher);
3. capturar la línea base de procesos de juego existentes;
4. resolver `RuntimePlan` y `SessionAnchor`;
5. `RunnerOperation::begin` (sesión supervisada) y guards compartidos `prefix` y `dgvoodoo`;
6. revalidar dgVoodoo y prefix bajo los guards; Gecko y audio;
7. construir la invocación y aplicar el entorno gráfico; `op.spawn`;
8. marcar el controlador y esperar al proceso de juego nuevo (timeouts distintos para patcher/directo);
9. registrar el lease de memoria y de cliente, marcar `Running` con su `(pid, start_time)`, registrar el
   cliente en Presence y delegar en `spawn_exit_task`, que conserva los guards `prefix`/`dgvoodoo` y el
   controlador hasta que el juego termina; si era el último cliente, detiene las herramientas de
   combate ([04](04-tools-input.md#ciclo-de-vida-con-varios-clientes)). AutoPot, AutoBuff y Spammer no
   se inician aquí: los arranca el usuario con sus propios comandos.

## Cancelación

`stop_game` sobre un cliente en `Launching` marca `stop_requested` y envía TERM al controlador si ya
existe. El lanzamiento lo observa en tres puntos:

```mermaid
flowchart TB
    STOP[stop_game: stop_requested = true] --> A{¿Dónde está launch_game?}
    A -- antes del spawn --> PRE[Error sin crear procesos]
    A -- esperando al juego --> WAIT["wait_for_game_process devuelve error<br/>→ spawned.terminate()"]
    A -- juego detectado --> MARK["mark_running rechaza la reserva<br/>→ terminate + drop de PendingGameProcess (TERM al juego)"]
    PRE --> CLEAN[Drop de PendingLaunchGuard, guards y OperationLease]
    WAIT --> CLEAN
    MARK --> CLEAN
```

- `terminate_processes` señala por `(pid, start_time)` revalidado: TERM y, si la misma instancia sigue
  viva a los 2 s, KILL. Nunca mata por nombre.
- Detección y promoción están separadas a propósito: si el registro falla o se cancela después de detectar
  el juego, `PendingGameProcess` termina el cliente Windows aunque el controlador UMU ya haya salido.
- Un lanzamiento que no llega a `Running` registra una observación clasificada (cancelado, timeout o
  fallo de espera) cuando las observaciones están activas.

Código: [`tools/launcher/session.rs`](../src-tauri/src/tools/launcher/session.rs) (`launch_game`,
`wait_for_game_process`, `terminate_processes`), [`state/game_process.rs`](../src-tauri/src/state/game_process.rs)
(`request_stop`, `mark_running`).

## Flags de rollback (verificados en código)

`RO_LAUNCHER_RUNTIME_{SHADOW,GRAPHICS,COMPAT,OBSERVE,BENCHMARK}` y `RO_LAUNCHER_PREFIX_V3` conservan
rutas legacy; solo el valor `0` desactiva. El flag del supervisor (`RO_LAUNCHER_SESSION_SUPERVISOR`)
fue retirado: solo queda en un test. Existe un plan de hardening que propone retirar los demás; no
está implementado.

## Observaciones y benchmarks

Registros locales de diagnóstico (`observations/`, `benchmarks/`) del plan efectivo y del outcome. Son
evidencia local: no modifican el catálogo ni eligen perfiles. Formato y retención en
[`observation_store.rs`](../src-tauri/src/tools/runtime/observation_store.rs) y
[`benchmark_store.rs`](../src-tauri/src/tools/runtime/benchmark_store.rs); el protocolo A/B tiene su
justificación histórica en [ADR-006](legacy/adr/ADR-006-runtime-benchmark-protocol.md).
