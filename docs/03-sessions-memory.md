# Supervisión de sesiones y memoria

Wine puede reparentar `wineserver` y el cliente a systemd. Con `kernel.yama.ptrace_scope=1` el launcher
dejaría de ser ancestro y la lectura de memoria fallaría con `EPERM`. `ro-sessiond` evita eso sin
`sudo` ni cambios al host: es un hijo del launcher con `PR_SET_CHILD_SUBREAPER` que adopta a los
huérfanos del prefix.

```mermaid
flowchart TB
    L[ro-launcher] --> S["ro-sessiond (uno por prefix canónico)"]
    S --> WS[wineserver]
    S --> P[patcher / setup / tools]
    S --> G[ragexe.exe]
    L -. "lectura de memoria" .-> G
```

`ro-sessiond` es **obligatorio**: si no arranca o no completa el handshake, la operación falla y no
hay spawn directo alternativo. La recuperación de una release es reinstalar el AppImage anterior.

## Protocolo launcher ↔ sidecar

NDJSON sobre stdin/stdout heredados (sin socket público). Primer mensaje `Hello`; luego `Launch` y
`Shutdown`; eventos `Ready`, `LaunchAccepted` (con `controllerPid` y `controllerStartTime`),
`ControllerExited`, `Idle`, `Stopped`, `Error`. Límites: mensaje 1 MiB, 4096 argumentos, 32 launches
simultáneos, handshake 5 s. Un error de framing, EOF o versión incompatible falla la sesión y despierta
a todos los waiters. Tipos y límites: [`ro-session-protocol`](../crates/ro-session-protocol/src/lib.rs).

El spec de proceso lleva un delta de entorno explícito (`Set`/`Unset`) y exactamente un `WINEPREFIX`
canónicamente igual al prefix poseído; el sidecar parte de un entorno base ya saneado.

## Leases

```mermaid
stateDiagram-v2
    [*] --> Libre
    Libre --> Activa: begin_operation (OperationLease)
    Activa --> Activa: ClientLease por juego · MemoryLease por identidad
    Activa --> Idle: contadores en cero
    Idle --> Libre: shutdown programado (revalidado por generación)
    Idle --> Activa: nuevo lease invalida el timer
    Activa --> Cerrando: shutdown_all
    Cerrando --> Libre: wineserver → TERM → KILL → reap hasta ECHILD
```

| Owner            | Protege                                                  |
| ---------------- | -------------------------------------------------------- |
| `OperationLease` | setup, patcher, herramienta o lanzamiento en curso       |
| request activo   | controlador aceptado hasta `ControllerExited`            |
| `ClientLease`    | un juego vivo (varios clientes por prefix)               |
| `MemoryLease`    | sesión de lectura de una identidad `(pid, start_time)`   |

El registry se indexa por prefix canónico y fija runner + `plan_id`. Otro runner se rechaza sin matar
la sesión; otro plan solo se acepta cuando la sesión está libre (se cierra antes de crear la nueva).
Parar un cliente libera solo sus leases: no apaga input, supervisor ni prefix mientras queden owners.
Arranque, adquisición de leases y cierre comparten un lock por prefix, y el cierre tiene tarea propia
que sobrevive a la cancelación del caller.

Código: [`tools/runner_sessions/`](../src-tauri/src/tools/runner_sessions/) (`registry.rs`, `client.rs`,
`bootstrap.rs`), [`ro-sessiond`](../crates/ro-sessiond/src/).

## Bootstrap de un prefix existente

Bajo el guard `prefix`, antes de crear el supervisor: sin procesos → seguir; solo restos identificables →
pedir shutdown y revalidar; juego registrado o proceso no clasificable → rechazar. Con el prefix quieto
se concilian preparaciones o resets interrumpidos; si la evidencia no permite una acción segura, la
operación se rechaza sin modificar nada. Nunca se mata un proceso por inferencia débil.

## Lectura de memoria

`MemorySessionRegistry` mantiene **una sesión por `ProcessIdentity`**, no por PID. Abre un
`ProcMemoryReader` y hace un preflight; los estados posibles son `processVmReadv`, `procMem` (fallback),
`yamaDenied`, `outsideSupervisor`, `noReadableWritableRegion`, `processExitedOrReused` y `backendError`.
AutoPot, AutoBuff y Presence comparten el lector por lease. Cada lectura revalida la identidad antes y
después; la generación del registry impide que un lease viejo borre una sesión nueva con la misma clave.

El launcher solo **lee** memoria del proceso del propio usuario; no escribe ni elude anti-cheat.

Código: [`tools/memory_sessions/`](../src-tauri/src/tools/memory_sessions/),
[`ro-tools-linux`](../crates/ro-tools-linux/src/) (`proc_memory.rs`, `wine_process.rs`).

## Invariantes

- Toda operación que pueda crear o reutilizar Wine/Proton pasa por el registry; descargas y hashes no.
- `ptrace_scope=1` es el entorno de aceptación; `0` es solo diagnóstico.
- Un kill de limpieza alcanza únicamente descendientes del supervisor con identidad revalidada.
- Un handoff de patcher reemplaza la identidad del juego sin tocar a otros clientes.

Contrato detallado vigente: [`contracts/PTRACE_SESSION_SUPERVISOR_PLAN.md`](contracts/PTRACE_SESSION_SUPERVISOR_PLAN.md).
