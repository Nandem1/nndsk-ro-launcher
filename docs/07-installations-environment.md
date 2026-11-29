# Instalaciones, entorno, dependencias y herramientas de servidor

Antes de jugar, un servidor necesita un runner descargado, un prefix preparado y un cliente instalado.
Esta nota cubre esas operaciones previas. Todas las que ejecutan Wine/Proton pasan por `ro-sessiond`
([03](03-sessions-memory.md)) y por los guards de operación ([05](05-data.md)).

```mermaid
flowchart TB
    DIAG["check_dependencies<br/>diagnóstico de solo lectura"] --> UI[Diálogo de entorno]
    UI -- prepare --> SETUP[setup_prefix / reset_prefix]
    UI -- hostGuide --> PKG[Nombres de paquetes para el usuario]
    SETUP --> PRE[Preflight del host]
    PRE --> RT[Descargar o verificar runtime]
    RT --> PFX["Provisionar prefix<br/>transaccional, guard exclusivo"]
    INST[Instalación guiada desde .exe] --> PFX
    INST --> CONF[Confirmar cliente → ServerConfig]
    PFX --> TOOLS[OpenSetup · patcher · panel dgVoodoo]
    CONF --> TOOLS
```

## Diagnóstico del entorno

`check_dependencies` es de solo lectura: devuelve el estado legacy (Wine, winetricks, DXVK, audio,
permisos de input) más una `EnvironmentAssessment` estructurada. El frontend actúa sobre acciones
tipadas, nunca sobre el texto del error:

| Acción     | Efecto                                                           |
| ---------- | ---------------------------------------------------------------- |
| `recheck`  | Vuelve a diagnosticar; no instala ni lanza nada                  |
| `prepare`  | Abre la preparación del entorno (setup del prefix)               |
| `hostGuide`| Muestra nombres de paquetes curados por familia de distro; el usuario los instala |

- Las ausencias de herramientas de provisioning (cabextract, unzip, descargador, winetricks) bloquean
  preparar o rearmar, pero no invalidan el runner ni impiden jugar con un prefix ya preparado.
- Las capacidades de ejecución, como el loader ELF32 que exige Wine 7.16, sí bloquean el lanzamiento.
- Los permisos de uinput/evdev solo deshabilitan la automatización; no impiden lanzar el juego.
- Nunca se ejecutan instalaciones privilegiadas ni se cambia la política del host.

Código: [`commands/deps.rs`](../src-tauri/src/commands/deps.rs), [`tools/deps/`](../src-tauri/src/tools/deps/),
[`tools/environment/`](../src-tauri/src/tools/environment/) (`host.rs`, `assessment.rs`, `guidance.rs`),
[`models/environment.rs`](../src-tauri/src/models/environment.rs), UI en
[`src/features/environment/`](../src/features/environment/).

## Preparación del prefix

`setup_prefix` y `reset_prefix` recomprueban el host en el backend antes de descargar o tocar el prefix
(`ensure_selected_runtime_for_preparation` → `preflight_preparation`), así que llamar al IPC directamente
no se salta el control. Después aseguran el runtime seleccionado, concilian una transacción interrumpida
y provisionan bajo el guard exclusivo `prefix`. Un prefix custom no se resetea ni se adopta.

El progreso lleva `operationId`; la UI ignora eventos de otras operaciones. La transacción tiene tarea
propia, de modo que cancelar el IPC no abandona el rollback. Detalle del ciclo de fallo y recuperación:
[02](02-runtime-launch.md#prefix) y [contrato del supervisor](contracts/PTRACE_SESSION_SUPERVISOR_PLAN.md).

Código: [`commands/prefix.rs`](../src-tauri/src/commands/prefix.rs), [`tools/prefix/`](../src-tauri/src/tools/prefix/),
[`tools/runners/managed.rs`](../src-tauri/src/tools/runners/managed.rs).

## Instalaciones guiadas

Un instalador `.exe` se ejecuta dentro de un prefix exclusivo para una instalación nueva, con el runner
fijado en ese momento. El resultado no es un servidor hasta que el usuario confirma el ejecutable.

```mermaid
stateDiagram-v2
    [*] --> Pending: create_installation
    Pending --> Preparing: start_installation
    Failed --> Preparing: start_installation
    Interrupted --> Preparing: start_installation
    AwaitingClient --> Preparing: reabrir el instalador
    Preparing --> Running: entorno listo, instalador lanzado
    Running --> AwaitingClient: código 0 y sin programas del prefix
    Running --> Failed: código distinto de 0
    Preparing --> Stopping: cancel_installation
    Running --> Stopping: cancel_installation
    Stopping --> Interrupted: cancelación completada
    Preparing --> Failed: error de la operación
    Running --> Interrupted: tarea abortada o reinicio del launcher
    AwaitingClient --> Completed: confirm_installation
```

`Preparing`, `Running` y `Stopping` son los estados activos. Al recargar el registro tras un reinicio, o
si la tarea termina sin cerrar el estado, cualquier activo pasa a `Interrupted`. Solo `Pending`,
`Failed`, `Interrupted` y `AwaitingClient` admiten volver a ejecutar (`can_restart`).

- `start_installation` reserva el draft y despacha el trabajo con `tauri::async_runtime::spawn`: la
  operación pertenece al backend y sigue aunque se cierre el modal.
- El draft vive en `installations.json`, separado de `servers.json`; el id de servidor final es
  `installed-<uuid>`.
- El recibo `.ro-launcher-installation.json` dentro del prefix bloquea cualquier reconstrucción
  destructiva de ese prefix.
- Cerrar el launcher cierra la admisión y pide cancelación (`request_shutdown`).
- Tras salir el controlador, la espera continúa hasta que terminan los programas del prefix, para seguir
  a los hijos del asistente. Un código cero no prueba que se haya instalado el cliente: por eso existe
  `AwaitingClient`.

Reglas completas (búsqueda acotada de candidatos, bindings, reparación y preservación de datos):
[contrato de instalaciones](contracts/GAME_INSTALLERS.md).

Código: [`commands/installations.rs`](../src-tauri/src/commands/installations.rs),
[`tools/installations/`](../src-tauri/src/tools/installations/),
[`models/installation.rs`](../src-tauri/src/models/installation.rs).

## Herramientas de servidor

`scan_server_tools` inspecciona el directorio del juego: OpenSetup, patcher, estado de dgVoodoo y la
huella de Gepard (con la recomendación por hash de [02](02-runtime-launch.md#compatibilidad-por-evidencia)).
`launch_server_tool` ejecuta una herramienta bajo una `RunnerOperation` supervisada:

| `ToolKind`  | `InvocationTarget`     | Guard `prefix` | Guard `dgvoodoo` |
| ----------- | ---------------------- | -------------- | ---------------- |
| `OpenSetup` | `OpenSetup`            | exclusivo      | compartido       |
| `Patcher`   | `MaintenancePatcher`   | exclusivo      | ninguno          |
| `DgVoodoo`  | `GraphicsControlPanel` | exclusivo      | exclusivo        |

Como un juego en curso mantiene el guard `prefix` compartido, una herramienta de servidor no puede
abrirse sobre un prefix con clientes activos. `install_dgvoodoo`/`uninstall_dgvoodoo` toman el guard
exclusivo `dgvoodoo` y mantienen un manifest y backups propios en el directorio del juego
(`.ro-launcher-dgvoodoo-backup`).

Código: [`commands/server_tools.rs`](../src-tauri/src/commands/server_tools.rs),
[`tools/server_tools/`](../src-tauri/src/tools/server_tools/) (`session.rs`, `dgvoodoo.rs`, `gepard.rs`, `scan.rs`).

## Guías operacionales vigentes

- [nndsk-ro-proton](guides/NNDSK_RO_PROTON.md): catálogo, descarga e importación offline (`--import-runtime`).
- [Wine 7.16 Staging/TkG](guides/WINE_716_RUNTIME.md): artefacto, gate de arquitectura PE y regresión real.
- Diagnóstico de procesos, prefix y entorno: sección "Diagnose from evidence" de [`AGENTS.md`](../AGENTS.md).

La investigación de primer arranque de v0.2.x y el registro de entregas de la preparación del entorno
quedan como contexto histórico en [`legacy/FIRST_RUN.md`](legacy/FIRST_RUN.md) y
[`legacy/ENVIRONMENT_PREPARATION.md`](legacy/ENVIRONMENT_PREPARATION.md).
