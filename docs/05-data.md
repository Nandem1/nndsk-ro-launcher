# Datos y ownership

Toda la persistencia es local y vive bajo `~/.local/share/ro-launcher/` (`app_data_dir()` deriva de
`$HOME`; `XDG_DATA_HOME` no la cambia). No hay base de datos ni servicio remoto propio.

```mermaid
flowchart TB
    FE[Frontend] -- IPC --> CMD[commands/]
    CMD --> REPO[ServerRepository · SettingsRepository · InstallationManager]
    REPO --> FILES[(settings.json · servers.json · installations.json)]
    TL[tools/prefix · artifacts · runtime] --> PFX[(prefixes/ · cache/ · locks/)]
    TL --> EV[(observations/ · benchmarks/)]
    UT[utils/diagnostics] --> LOG[(diagnostics.log)]
    GAME[(Directorio del juego, del usuario)] -.dgVoodoo overlay.-> TL
```

## Superficies y reglas de mutación

| Superficie                            | Autoridad / dueño                  | Regla                                                         |
| ------------------------------------- | ---------------------------------- | ------------------------------------------------------------- |
| `settings.json`, `servers.json`       | Configuración del usuario          | Escritura atómica, compatible hacia atrás; avisos vía `StorageNotices` |
| `installations.json`                  | `InstallationManager`              | Repositorio propio; el updater no lo cancela                  |
| `prefixes/<…>` (administrados)        | Provisioning del launcher          | Solo bajo guard exclusivo; transaccional                      |
| `.ro-launcher-prefix.json`            | Identidad y componentes del prefix | Única autoridad del runner efectivo                           |
| `.ro-launcher-provisioning`, `.ro-launcher-commit-pending`, `.<prefix>.reset-backup`, `.ro-launcher-removing-*` | Marcadores de la transacción | Solo la recuperación los interpreta; nunca autorizan borrar un prefix custom |
| `.ro-launcher-runtime.json` (receipt) | Catálogo de artefactos             | Instalación/elevación bajo lock `runtime`; schema futuro no se toca |
| `.ro-launcher-dgvoodoo.json`          | Overlay en el directorio del juego | Instalar/restaurar transaccional bajo guard `dgvoodoo`        |
| `observations/`, `benchmarks/`        | Evidencia local                    | Retención (200 / 100 registros, 90 días), redacción, borrado explícito |
| `diagnostics.log`                     | `utils::diagnostics`               | Acotado y rotado una vez; también va a stderr y al panel de logs |
| Prefix / directorio custom del usuario | El usuario                        | Nunca se adopta, migra ni borra                               |

## Locks y orden

Los guards de operación (`OperationGuard`, namespaces `runtime`, `prefix`, `dgvoodoo`) se toman en modo
compartido durante un lanzamiento y exclusivo en setup/reset. Los locks síncronos se mantienen cortos y
no cruzan un `.await`; tras esperar un lock se revalida el estado en disco. El bootstrap del
supervisor adquiere y suelta el guard `prefix` por dentro; setup/reset lo retoman al volver.

## Lo que no se persiste

Credenciales, línea de comandos completa, contenido de memoria, rutas personales en exportaciones y
configuración del host. Los exports tokenizan identificadores y redactan rutas sensibles.

Código: [`utils/`](../src-tauri/src/utils/) (`paths.rs`, `settings.rs`, `servers.rs`,
`operation_lock.rs`, `diagnostics.rs`), [`tools/artifacts/`](../src-tauri/src/tools/artifacts/),
[`tools/prefix/`](../src-tauri/src/tools/prefix/).
