# Empaquetado, entrega y actualizaciones

El producto se distribuye como un AppImage que incluye el launcher y dos sidecars. Lo que solo existe
en el artefacto ensamblado (sidecars embebidos, entorno saneado) no queda probado por los tests
unitarios.

```mermaid
flowchart TB
    SRC[Código] --> CI["ci.yml (main + PR): lint, fmt, clippy, tests"]
    CI --> TAG[Tag vX.Y.Z]
    TAG --> BUILD["release.yml build: sidecars → AppImage sin firmar → smoke"]
    BUILD --> SIGN["sign: único job con TAURI_SIGNING_PRIVATE_KEY"]
    SIGN --> PUB["publish: draft + latest.json (sin la clave)"]
    PUB -. publicación manual del usuario .-> USERS[AppImages instalados]
    USERS --> UPD["UpdateLease → plugin oficial verifica minisign"]
```

## Empaquetado

- `tauri.conf.json` declara `externalBin`: `ro-inputd` y `ro-sessiond`, y como recurso
  `resources/dgvoodoo/`. Los sidecars se compilan **antes** del bundle (orden verificado por
  `scripts/release-sidecar-order.mjs`).
- `scripts/smoke-release-artifact.sh` extrae el AppImage, comprueba los tres ejecutables, el protocolo
  JSON de `ro-inputd` y el fixture de reparenting contra el `ro-sessiond` embebido bajo Yama=1.
- `npm run install:nndsk` ([`scripts/install-nndsk.mjs`](../scripts/install-nndsk.mjs)) instala el AppImage
  local; es la vía para inspeccionar el árbol de procesos instalado.

## Release

La versión es un único `X.Y.Z` escrito en cinco archivos mediante `npm run version:bump`; no se edita a
mano ni se usa `npm version`. `release.yml` exige un run verde de `ci.yml` en `main` para el commit
etiquetado, y termina en un **draft**. Publicar el draft es lo que hace visible `latest.json` a los
AppImages instalados, y es una acción del usuario. Procedimiento: skill
[`release-ro-launcher`](../.cursor/skills/release-ro-launcher/SKILL.md) y
[`guides/UPDATER.md`](guides/UPDATER.md).

Gates estáticos: `scripts/check-release-invariants.mjs` (drift de versión, endpoint y pubkey del updater,
aislamiento de la firma, actions fijadas por SHA, sin `continue-on-error`/opt-out de Yama) y
`scripts/dependency-audit-policy.mjs` (npm moderate+, cualquier crítico, toda vulnerabilidad RustSec).
`runtime.yml` califica semanalmente el runtime Wine 7.16.

## Updater

`UpdateLease` (host) es la máquina de estados; el WebView solo ve `UpdateSnapshot` y cuatro comandos
sin argumentos de confianza. `tauri-plugin-updater` es el único verificador de firma. Se atestigua que
no haya clientes activos antes de descargar y de nuevo antes de reemplazar el AppImage; instalar no
apaga servicios y el reinicio es explícito (`readyToRestart`). En desarrollo (sin AppImage) el estado
es `unavailable`. Código: [`tools/updater/`](../src-tauri/src/tools/updater/). Decisión:
[ADR-007](legacy/adr/ADR-007-official-tauri-updater.md) (histórico).

## Qué no verifica la documentación

No se ejecutó ningún workflow ni build para escribir esta nota; el flujo describe la configuración
leída en el repo. La activación atómica del AppImage tiene límites documentados en
[`guides/UPDATER.md`](guides/UPDATER.md) (power-loss sin calificar).
