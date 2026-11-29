# Arquitectura y límites

Una aplicación Tauri (frontend React + backend Rust) lanza y supervisa procesos Wine/Proton y dos
sidecars empaquetados. El WebView es una capa de presentación; todo efecto sobre el host ocurre en el
backend Rust.

```mermaid
flowchart TB
    subgraph UI[WebView · src/]
        FE[features/* + shared/api.ts]
    end
    subgraph HOST[Proceso ro-launcher · src-tauri/]
        CMD[commands/ IPC fino]
        ST[state/ GameState]
        TL[tools/ orquestación]
        UT[utils/ infraestructura]
    end
    subgraph CR[Crates del workspace]
        CORE[ro-tools-core contratos]
        LIN[ro-tools-linux /proc · memoria · uinput]
        PROTO[ro-session-protocol]
    end
    SD[ro-sessiond subreaper]
    ID[ro-inputd evdev triggers]
    WINE[Wine/Proton · ragexe.exe]

    FE -- invoke --> CMD
    CMD --> TL
    TL --> ST
    TL --> UT
    TL --> CORE
    TL --> LIN
    TL -- NDJSON stdin/stdout --> SD
    TL -- JSON stdout --> ID
    SD --> WINE
    SD -.usa.-> PROTO
    TL -.usa.-> PROTO
    LIN -- process_vm_readv --> WINE
```

## Responsabilidades

| Capa                     | Responsabilidad                                                    | Código                                                   |
| ------------------------ | ------------------------------------------------------------------ | -------------------------------------------------------- |
| Frontend                 | UI y stores Zustand por dominio; IPC vía `shared/api.ts` (salvo `show_main_window`) | [`src/`](../src/)                                        |
| `commands/`              | Frontera IPC delgada: valida payload y delega                       | [`commands/`](../src-tauri/src/commands/)                |
| `models/`                | Modelos serializados y su validación                                | [`models/`](../src-tauri/src/models/)                    |
| `state/`                 | `GameState`: registro de clientes de juego y handles de servicios   | [`state/`](../src-tauri/src/state/)                      |
| `tools/`                 | Comportamiento: runtime, prefix, launcher, sesiones, herramientas   | [`tools/`](../src-tauri/src/tools/)                      |
| `utils/`                 | Almacenamiento, runner/Wine, procesos, diagnóstico, WebView         | [`utils/`](../src-tauri/src/utils/)                      |
| `ro-tools-core`          | Contratos neutrales de plataforma (puertos `MemoryReader`, `KeyPressWriter`…) | [`crates/ro-tools-core`](../crates/ro-tools-core/)       |
| `ro-tools-linux`         | Adaptadores Linux: `ProcessIdentity`, lectura de memoria, uinput   | [`crates/ro-tools-linux`](../crates/ro-tools-linux/)     |
| `ro-session-protocol`    | Tipos y límites del protocolo launcher ↔ `ro-sessiond`              | [`crates/ro-session-protocol`](../crates/ro-session-protocol/) |
| `ro-sessiond`            | Subreaper por prefix; dueño de los procesos Wine                    | [`crates/ro-sessiond`](../crates/ro-sessiond/)           |
| `ro-inputd`              | Escucha teclas disparadoras (evdev) y las emite como JSON           | [`crates/ro-inputd`](../crates/ro-inputd/)               |

## Estado compartido y arranque

- Una sola instancia de escritorio por raíz de datos (`with_desktop_instance`); la que pierde sale sin
  inicializar Tauri.
- `GameState` agrupa: proceso de juego, `tool_lifecycle` (mutex), handles de AutoPot/AutoBuff/Spammer/
  Presence, `InputGateway`, `RunnerSessionRegistry`, `MemorySessionRegistry` e `InstallationManager`.
- AutoPot, AutoBuff y Presence reciben el **mismo** `MemorySessionRegistry`: comparten lectores de memoria.
- Cierre (`RunEvent::Exit`): `shutdown_launcher_services` detiene presence, herramientas y todas las
  sesiones, y al final el input. Es el único lugar donde se apaga el supervisor de forma global.

## Invariantes de límites

- Los commands no contienen lógica de negocio; el comportamiento vive en `tools/`.
- Lo compartido sube a `utils/` o `src/shared/` solo si dos dominios lo usan.
- El WebView no recibe permisos del updater (`updater:deny-*` en
  [`capabilities/default.json`](../src-tauri/capabilities/default.json)).
- Identidad de proceso = `(pid, start_time)` en todo el stack (`ProcessIdentity`).
- Variables de AppImage se sanean antes de lanzar Wine, Proton, UMU o un sidecar.

Los límites anteriores son convención del repo más tests; no hay enforcement de compilador entre
`commands/` y `tools/`.
