# Documentación

La documentación se divide por autoridad, no por la fase en que se implementó:

- [`RO_RUNTIME_ARCHITECTURE_PLAN.md`](RO_RUNTIME_ARCHITECTURE_PLAN.md): arquitectura y operación
  vigente del runtime.
- [`ENVIRONMENT_PREPARATION.md`](ENVIRONMENT_PREPARATION.md): diagnóstico por capacidades,
  asistencia al usuario y evolución de la preparación del entorno.
- [`PTRACE_SESSION_SUPERVISOR_PLAN.md`](PTRACE_SESSION_SUPERVISOR_PLAN.md): contrato detallado de
  `ro-sessiond`, memoria y lifecycle supervisado.
- [`NNDSK_RO_PROTON.md`](NNDSK_RO_PROTON.md) y [`WINE_716_RUNTIME.md`](WINE_716_RUNTIME.md): los dos
  runners que ofrece el launcher.
- [`FIRST_RUN.md`](FIRST_RUN.md): primer arranque, qué revisar si la preparación falla y su aceptación.
- [`HOW_TO_ADD.md`](HOW_TO_ADD.md): agregar un runner, una versión de nndsk-ro-proton o una herramienta de
  combate; sólo los pasos que nadie avisa.
- [`features/GAME_INSTALLERS.md`](features/GAME_INSTALLERS.md): instalar un juego desde su `.exe`.
- [`features/STORAGE.md`](features/STORAGE.md): qué entornos hay en disco, cuánto ocupan y cuáles
  siguen en uso.
- [`features/DISCORD_RICH_PRESENCE_PLAN.md`](features/DISCORD_RICH_PRESENCE_PLAN.md): diseño de la
  integración Discord Rich Presence.
- [`features/UPDATER.md`](features/UPDATER.md): firma, custodia de la clave y calificación del updater.
  El corte de versión lo hace `scripts/bump-version.mjs` y el skill `release-ro-launcher`.
- [`adr/`](adr/): decisiones arquitectónicas y su justificación.

Registros históricos, escritos cuando la ventana era de Tauri. Explican por qué algo es como es; no son
instrucciones:

- [`FINAL_HARDENING_PLAN.md`](FINAL_HARDENING_PLAN.md): origen de los identificadores `F-xx`. Se
  retira cuando se cierren sus pendientes externos (§12 y §14).
- [`LIFECYCLE_RACE_AUDIT.md`](LIFECYCLE_RACE_AUDIT.md) y
  [`SECURITY_REVIEW_2026-10-21.md`](SECURITY_REVIEW_2026-10-21.md): auditorías de octubre de 2026.

Los contratos de implementación de las fases 0–8 se retiraron después de completarse. Para una
investigación histórica deben consultarse mediante Git, no copiarse a documentos vigentes.

## ADR vigentes

| ADR                                                 | Decisión                                   |
| --------------------------------------------------- | ------------------------------------------ |
| [001](adr/ADR-001-runtime-graphics-domain.md)       | Dominio cerrado de runtime y gráficos      |
| [002](adr/ADR-002-runtime-prefix-identity.md)       | Fingerprints, prefix v3 y migración legacy |
| [003](adr/ADR-003-runtime-artifact-catalog.md)      | Catálogo y receipts de artefactos          |
| [004](adr/ADR-004-runtime-compatibility-catalog.md) | Compatibilidad exacta basada en evidencia  |
| [005](adr/ADR-005-runtime-d7vk-deployment.md)       | D7VK `no-go`                               |
| [007](adr/ADR-007-official-tauri-updater.md)        | Updater de Tauri (sustituido por el 008)   |
| [008](adr/ADR-008-backend-layers-and-ui-hosts.md)   | Capas del backend y ventana GPUI           |
