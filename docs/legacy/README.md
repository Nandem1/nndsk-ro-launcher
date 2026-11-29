# Documentación

> **Archivo histórico.** Esta carpeta conserva la documentación anterior a la reorganización con
> `living-architecture`. No se mantiene y puede estar desfasada; la documentación vigente empieza en
> [`../00-home.md`](../00-home.md).

Contenido histórico de esta carpeta:

- [`RO_RUNTIME_ARCHITECTURE_PLAN.md`](RO_RUNTIME_ARCHITECTURE_PLAN.md): arquitectura del runtime a
  2026-09-20, sustituida por las notas `00`–`07`.
- [`ENVIRONMENT_PREPARATION.md`](ENVIRONMENT_PREPARATION.md) y [`FIRST_RUN.md`](FIRST_RUN.md):
  registro de entregas e investigación de primer arranque de v0.2.x.
- [`features/DISCORD_RICH_PRESENCE_PLAN.md`](features/DISCORD_RICH_PRESENCE_PLAN.md): diseño original
  de Discord Rich Presence.
- [`LIFECYCLE_RACE_AUDIT.md`](LIFECYCLE_RACE_AUDIT.md), [`design-baseline.md`](design-baseline.md) y
  [`releases/`](releases/): auditorías, línea base visual y notas de release pasadas.
- [`adr/`](adr/): decisiones arquitectónicas y su justificación en el momento de tomarlas.

Salieron de esta carpeta porque siguen vigentes: el contrato del supervisor, las instalaciones
guiadas y el sistema de diseño (en [`../contracts/`](../contracts/)), y las guías del updater,
nndsk-ro-proton y Wine 7.16 (en [`../guides/`](../guides/)).

Los contratos de implementación de las fases 0–8 se retiraron después de completarse. Para una
investigación histórica deben consultarse mediante Git, no copiarse a documentos vigentes.

## ADR (registro histórico)

| ADR                                                 | Decisión                                   |
| --------------------------------------------------- | ------------------------------------------ |
| [001](adr/ADR-001-runtime-graphics-domain.md)       | Dominio cerrado de runtime y gráficos      |
| [002](adr/ADR-002-runtime-prefix-identity.md)       | Fingerprints, prefix v3 y migración legacy |
| [003](adr/ADR-003-runtime-artifact-catalog.md)      | Catálogo y receipts de artefactos          |
| [004](adr/ADR-004-runtime-compatibility-catalog.md) | Compatibilidad exacta basada en evidencia  |
| [005](adr/ADR-005-runtime-d7vk-deployment.md)       | D7VK `no-go`                               |
| [006](adr/ADR-006-runtime-benchmark-protocol.md)    | Protocolo reproducible de benchmark A/B    |
| [007](adr/ADR-007-official-tauri-updater.md)        | Updater oficial Tauri con lease en el host |
