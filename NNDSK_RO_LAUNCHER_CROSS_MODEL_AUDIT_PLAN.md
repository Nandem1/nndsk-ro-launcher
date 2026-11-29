# nndsk-ro-launcher — Auditoría cross-model consolidada y plan de remediación

**Baseline auditado:** `b8c1bbdc84f92311ac28b02179036d887cb21ef3` (`v0.3.3`)\
**Fuentes:** auditoría GPT-5.6 Sol, auditoría Grok, auditoría Claude Sonnet\
**Objetivo:** convertir tres revisiones independientes en **un solo backlog técnico ejecutable**, priorizado por riesgo y evidencia, sin sobre-refactorizar las partes que ya están bien resueltas.

> Regla de ejecución: cada hallazgo debe **revalidarse contra el HEAD actual antes de modificar código**. Si el finding ya no existe, se documenta como cerrado y no se “arregla” de nuevo.

---

## 0. Executive summary

Las tres auditorías convergen en una lectura bastante consistente:

- **No hay P0 confirmado.**
- El núcleo de ingeniería de sistemas es fuerte: identidad de proceso `(pid, start_time)`, `pidfd`, `ro-sessiond` como subreaper, leases por prefix, locks POSIX entre procesos, artefactos pinneados por hash, extracción defensiva y un pipeline de release con separación build/smoke/sign/publish.
- El principal riesgo ya no es “código obviamente incorrecto”, sino la distancia entre:
  1. las garantías internas del código, y
  2. la evidencia automatizada de que **el producto completo** funciona bajo Wine/Proton/UMU, actualiza correctamente y sobrevive fallos abruptos.
- La mantenibilidad empieza a ser el segundo frente: caminos legacy/flags, módulos grandes, research mezclado con runtime operacional y contratos TS↔Rust manuales.
- La prioridad debe ser **correctness + proof**, y solo después simplificación arquitectónica.

### Orden recomendado

1. **Crash consistency** de reset de prefix y reemplazo de runtime.
2. **Race del updater** y coherencia generacional.
3. **Cerrar o eliminar el modo sin supervisor**.
4. **Pin de toolchain + audits en PR**.
5. **Runtime integration smoke real**: Wine 7.16 y UMU/Proton.
6. **Updater N-1 → N E2E**.
7. **Release candidate / soak + governance de release**.
8. **Retirada de kill-switches y paths legacy**.
9. **Contratos IPC Rust↔TS**.
10. **Refactor focalizado de hotspots**, no por LOC.
11. **Higiene secundaria**: `let _ =`, `allow(dead_code)`, docs, `// SAFETY`, CSP, provenance/SBOM.

---

# 1. Cómo leer esta consolidación

## Niveles de evidencia

| Nivel | Significado |
|---|---|
| **CONFIRMADO** | Hay evidencia concreta de código/comportamiento suficiente para tratarlo como defecto real o deuda real. |
| **FUERTE** | Dos o más auditorías convergen, o una auditoría lo verificó con código/tests y otra no lo contradice. |
| **REVALIDAR** | Hallazgo técnicamente plausible y code-backed, pero proviene de una sola auditoría o depende de configuración externa. |
| **BAJO** | Riesgo real pero de bajo impacto/prioridad. |
| **CERRADO** | Problema antiguo ya corregido; no reabrir salvo regresión. |

## Diferencias entre auditorías que NO son contradicciones

- Sonnet informó **“no P1 confirmado”**, pero también declaró que **no re-revisó** rollback de prefix, cancelación, multi-cliente ni sanitización, y no pudo compilar Rust ni revisar Actions/releases por limitaciones de entorno.
- Grok sí ejecutó la suite Rust/frontend, audits y validó assets de release.
- Sol hizo una revisión especialmente fuerte sobre lifecycle, updater, release trust y runtime abstractions.

Por lo tanto, **“Sonnet no encontró P1” no invalida los P1 de Grok/Sol** cuando Sonnet explícitamente no cubrió ese camino.

---

# 2. Fortalezas que deben preservarse

Estas decisiones aparecen repetidamente como correctas y no deben simplificarse solo por reducir LOC.

## 2.1 `ro-sessiond` como supervisor/subreaper por prefix

**Estado:** FUERTE / mantener.

Razones:

- controla procesos Wine que se daemonizan;
- conserva ownership del árbol de procesos;
- habilita el modelo de lectura de memoria bajo Yama=1 sin debilitar globalmente el host;
- desacopla el lifecycle del cliente del webview;
- permite shutdown y reap explícitos.

**No reemplazar** por un simple `Command::spawn()` desde Tauri.

## 2.2 Identidad de proceso `(pid, start_time)` + `pidfd`

**Estado:** FUERTE / mantener.

La señalización ancla la instancia real del proceso y mitiga PID reuse. Es una de las mejores decisiones del proyecto.

## 2.3 `OperationGuard` con locks POSIX por registro

**Estado:** FUERTE / mantener.

El cambio desde `flock` corrigió un problema sutil de herencia por `fork`. Mantener los tests de proceso/fork como regresión.

## 2.4 Catálogo cerrado de artefactos

**Estado:** FUERTE / mantener.

URL exacta + tamaño + hash + HTTPS + límites de descarga + extracción defensiva es mejor que “aceptar cualquier Wine/Proton”.

## 2.5 RuntimePlan / fingerprints / manifests / compatibility catalog

**Estado:** FUERTE / mantener el núcleo.

Estas abstracciones sí reducen ambigüedad operacional al convertir runner, prefix, graphics y compatibilidad en estado explícito.

Lo que debe aislarse es **research/telemetría**, no eliminar la autoridad operacional.

## 2.6 Pipeline build → smoke → sign → publish

**Estado:** FUERTE / mantener.

Separar los secretos del build, comprobar los bytes exactos y negar el updater directo al webview es una arquitectura correcta.

---

# 3. P0

## Ninguno confirmado

Ninguna de las tres auditorías encontró:

- RCE o command injection explotable;
- path traversal confirmado;
- corrupción de estado inevitable en uso normal;
- fallo de autenticidad conocido que permita instalar un update arbitrario;
- deadlock reproducible crítico;
- uso incorrecto evidente de PID que pueda matar otro proceso en los caminos principales.

No inventar un P0 para “hacer más completa” la auditoría.

---

# 4. P1 — corregir antes de considerar el siguiente stable realmente endurecido

## P1-01 — Crash consistency en reset de prefix y reinstalación de runtime

**Estado:** CONFIRMADO por Grok; aceptado por Sol; Sonnet no re-auditó este camino.\
**Área:** filesystem / durability / recovery.

### Problema

Las operaciones actuales tienen rollback frente a errores controlados, pero **no son crash-consistent**.

Ejemplos:

- `tools/prefix/setup.rs`
  - rename del prefix actual a `.<name>.reset-backup-*`;
  - creación/activación del nuevo prefix;
  - rollback si la función devuelve error.
- `tools/artifacts/install.rs`
  - backup `.previous-*`;
  - activación del nuevo runtime;
  - restore ante error.

Si el proceso recibe `SIGKILL`, OOM o el equipo se apaga entre renames, puede quedar:

- `target` ausente;
- backup oculto presente;
- staging presente;
- estado ambiguo al próximo inicio.

Además, falta una política explícita de `fsync` de directorios para hacer durable el rename frente a power loss.

### Objetivo

Convertir estas operaciones en **transacciones recuperables después de una muerte abrupta**.

### Diseño recomendado

No limitarse a “buscar backups huérfanos y restaurarlos”. Implementar un journal/transaction marker mínimo:

```text
transaction:
  kind: prefix-reset | runtime-install
  target
  backup
  staging
  phase:
    prepared
    old-moved
    new-activated
    committed
```

Cada boundary destructivo debe persistir estado y sincronizar el directorio relevante.

### Recovery al startup

Política determinista:

```text
backup existe + target falta
    -> restaurar backup

target nuevo existe + backup existe
    -> validar target
       -> válido: terminar commit y limpiar backup
       -> inválido: restaurar backup

estado ambiguo / múltiples candidatos
    -> fail closed
    -> conservar datos
    -> diagnóstico explícito
```

### Acceptance criteria

- Tests de subprocess que maten el proceso con `SIGKILL` después de cada boundary.
- Tras reiniciar, siempre queda:
  - estado viejo válido, o
  - estado nuevo válido.
- Nunca queda el usuario sin ambos.
- Nunca se borra automáticamente un estado ambiguo.
- `fsync`/durability documentado para parent dirs.
- Recovery idempotente.

---

## P1-02 — Race generacional en `UpdateLease::check()`

**Estado:** CONFIRMADO por Sol; no contradicho por Grok/Sonnet.\
**Área:** async / updater state machine.

### Problema

La secuencia de `check()` separa bajo distintos locks:

1. verificar si ya está busy;
2. marcar `Checking`;
3. incrementar `generation`;
4. hacer operación async;
5. aplicar resultado.

Dos callers pueden atravesar el chequeo inicial antes de que uno publique `Checking`.

Escenario:

```text
check A -> lento
check B -> rápido

B termina y publica resultado nuevo
A termina después y publica resultado viejo
```

También debe revisarse la relación entre `pending`, `generation`, `Checking` e `install()` para evitar instalar un candidate que ya quedó stale.

### Objetivo

Hacer que **generation sea la autoridad única** y que toda transición inicial sea atómica.

### Acceptance criteria

Tests deterministas de:

- `check` ↔ `check`;
- `check` ↔ `install`;
- `install` ↔ `install`;
- check viejo terminando después de check nuevo;
- error viejo después de success nuevo;
- pending anterior durante un nuevo check.

Invariante:

> Un resultado solo puede mutar estado si su `generation == current_generation`.

---

## P1-03 — Lifecycle incompleto si `RO_LAUNCHER_SESSION_SUPERVISOR=0`

**Estado:** CONFIRMADO por Sol como defecto del rollback path; Grok confirma que el path legacy existe.\
**Área:** process ownership / shutdown.

### Problema

El camino normal supervisado tiene ownership mediante `RunnerSessionRegistry`.

En el modo rollback/legacy sin supervisor, los procesos directos no quedan necesariamente cubiertos por `sessions.shutdown_all()` durante el cierre global del launcher.

El riesgo es dejar controller/game descendants vivos después de cerrar el host.

### Decisión recomendada

Elegir una de dos:

**A. Retirar el modo legacy** si ya no tiene valor real de rollback.\
Preferido.

**B. Mantenerlo como path soportado**, pero entonces debe tener invariantes y tests equivalentes al modo supervisado.

### Acceptance criteria si se mantiene

```text
RO_LAUNCHER_SESSION_SUPERVISOR=0
spawn cliente
cerrar launcher
assert ningún proceso owned sigue vivo
```

Incluir cancelación y cierre abrupto del host.

---

## P1-04 — Falta un runtime integration gate real

**Estado:** FUERTE; Sol + Grok convergen; Sonnet reconoce que escenarios reales siguen fuera de su verificación.\
**Área:** testing / release confidence.

### Problema

La suite actual prueba muy bien:

- process identity;
- subreaper;
- Yama;
- locks;
- protocolo;
- extracción;
- artifacts;
- state machines.

Pero un CI verde todavía no demuestra el contrato central:

> “un runner Windows real crea/reutiliza el prefix y ejecuta correctamente un binario mediante Wine/Proton/UMU”.

Los tests que dependen de artefactos/runtimes reales siguen ignorados o fuera de workflows normales.

### Implementación recomendada

Crear un **Runtime Integration** separado de PR CI.

Debe correr al menos:

#### Wine 7.16

```text
fresh HOME/XDG
download/import runner real
create prefix
run PE trivial propio
exit
rerun
reset prefix
run again
assert no zombies / no leaked processes
```

#### UMU + Proton

Mismo contrato con el runner Proton distribuido.

### Importante

No es necesario meter Ragnarok/Gepard real en GitHub Actions público.

Separar:

```text
PR CI
    -> determinista

runtime integration
    -> Wine/Proton/UMU reales + PE trivial

compatibility qualification
    -> RO/Gepard real en host autorizado
```

---

## P1-05 — Updater E2E N-1 → N

**Estado:** FUERTE. Grok lo identifica como brecha; Sol también.\
**Área:** release / updater.

### Problema

Se validan:

- firma;
- hashes;
- state machine;
- release metadata;

pero no todo el flujo como unidad.

### Acceptance criteria

Harness con endpoint/fixture local firmado:

```text
AppImage N-1
  -> check update
  -> download
  -> verify
  -> install
  -> relaunch
  -> assert version N
```

Agregar al menos:

- cancelación;
- update corrupto;
- firma incorrecta;
- reinicio interrumpido;
- ausencia de permisos/writeability cuando corresponda.

---

## P1-06 — Release trust/governance

**Estado:** REVALIDAR, configuración externa. Sol encontró metadata pública insuficiente/favorable a “unprotected”; Sonnet no pudo comprobar rules/environment.\
**Área:** supply chain / GitHub governance.

### Verificar manualmente en GitHub

- ruleset/branch protection de `main`;
- required CI;
- bloqueo de force-push;
- bloqueo de delete;
- protección de `v*`;
- `environment: release`;
- required reviewers del environment;
- restricciones de tag/branch para usar secretos.

### Objetivo

Que la trust chain no sea:

```text
“quien puede tocar main/tag”
    -> release legítimo
```

sino:

```text
review/ruleset
    -> exact SHA con CI
    -> release environment approval
    -> sign
    -> publish
```

### Opcional pero recomendado

- tags de release firmados;
- provenance/attestation más adelante.

---

## P1-07 — Release candidate / soak antes de stable

**Estado:** FUERTE como problema operacional; Grok observó releases muy rápidas y una regresión de locking.\
**Área:** release process.

No implementar todavía un rollout porcentual sofisticado.

Primero:

```text
main
 -> RC artifact
 -> Runtime Integration
 -> RO/Gepard compatibility matrix manual/autorizada
 -> 12-24 h de soak
 -> promotion a stable
 -> latest.json
```

Si después existe comunidad suficiente, separar `beta` y `stable`.

---

# 5. P2 — deuda de alto ROI después de cerrar correctness/proof

## P2-01 — Pin de Rust/Node toolchain

**Estado:** CONFIRMADO por Grok; Sonnet también observó ausencia de pin aunque no compiló Rust.

Grok comprobó que una versión de Rust más antigua no compila y el repo no declara explícitamente la versión requerida.

### Acción

- `rust-toolchain.toml`;
- `rust-version` en `Cargo.toml`;
- `engines.node` o equivalente;
- CI y release usando la misma versión explícita.

### Objetivo

Build reproducible en el tiempo y fallos de lint/toolchain controlados.

---

## P2-02 — Dependency audit también en PR

**Estado:** FUERTE.

El release gate actual es bueno, pero mover la detección antes del merge tiene ROI alto.

Agregar la misma política de npm/RustSec a PR CI sin duplicar lógica.

---

## P2-03 — Inventario y retirada de kill-switches

**Estado:** FUERTE.

Existe una combinación de flags `RO_LAUNCHER_*`, rollout switches y el camino sin supervisor.

Cada flag incrementa el state space.

Crear una tabla durable:

| Flag | Default | Razón | Soportado en producción | Test | Condición de retirada |
|---|---|---|---|---|---|

Regla:

> Todo flag es permanente y probado, o temporal con criterio y fecha de eliminación.

Eliminar “por si acaso”.

---

## P2-04 — Separar runtime operacional de research/telemetría

**Estado:** FUERTE.

Mantener como autoridad productiva:

```text
runtime/
  model
  resolver
  apply
  identity
  fingerprint
  compatibility
```

Aislar conceptualmente:

```text
runtime_research/
  observation*
  benchmark*
  shadow
  d7vk_spike
```

Puede ser:

- módulo separado;
- crate separado;
- Cargo feature;
- tooling solo dev;

según el acoplamiento real.

### Objetivo

Poder responder “¿cómo se decide y ejecuta el runtime?” sin necesitar entender experimentos A/B, stores de observaciones o spikes.

---

## P2-05 — Contratos IPC Rust ↔ TypeScript

**Estado:** FUERTE; las tres auditorías lo observan.

Hoy las fixtures compartidas reducen riesgo, pero los DTO siguen replicados manualmente.

### Opciones válidas

1. generar DTO públicos con `specta`, `ts-rs` o equivalente; o
2. mantener manual, pero extender contract fixtures a todos los comandos/modelos públicos y validar exhaustivamente.

Preferencia: codegen **solo para la frontera IPC**, no para cada tipo interno.

---

## P2-06 — Refactor focalizado de hotspots

**Estado:** FUERTE, pero no urgente antes de P1.

Hotspots recurrentes:

- `src-tauri/src/utils/runner.rs`;
- `tools/runner_sessions/registry.rs`;
- `tools/launcher/session.rs`;
- `tools/prefix/setup.rs`;
- `tools/input/uinput_worker.rs`;
- `tools/spammer/loop_runner.rs`;
- `tools/runtime/*`.

### Regla

No usar LOC como gate.

Refactorizar cuando exista una frontera de responsabilidad clara.

Ejemplo deseable para launcher:

```text
launcher/
  prepare.rs
  spawn.rs
  discovery.rs
  registration.rs
  handoff.rs
  cleanup.rs
  session.rs      # orchestration
```

`session.rs` puede seguir siendo el orchestrator y contar la historia del lifecycle.

### `runner_sessions/registry.rs`

No partirlo solo porque es grande. Aproximadamente la mitad son tests y su cohesión es mayor.

Extraer únicamente si se identifican responsabilidades independientes con invariantes propias.

---

## P2-07 — Errores tipados donde el caller toma decisiones

**Estado:** FUERTE.

Migrar gradualmente desde `Result<T, String>`.

Priorizar:

```text
ArtifactError
PrefixTransactionError
RunnerError
SessionError
UpdaterError
```

Convertir a strings/localización en el boundary IPC.

No hacer un mega-refactor global.

---

## P2-08 — Revisar `let _ =` y `#[allow(dead_code)]`

**Estado:** REVALIDAR / deuda real de mantenibilidad.

Sonnet observó aproximadamente:

- 190 `let _ =` en `src-tauri/src`;
- 28 `#[allow(dead_code)]` a nivel ítem.

No reemplazarlos mecánicamente.

Clasificar cada caso:

```text
expected best-effort
    -> comentario o diagnostics explícito

error relevante
    -> propagate / structured diagnostics

scaffolding temporal
    -> eliminar o ticket/feature gate

dead API realmente necesaria para tests/futuro inmediato
    -> justificar localmente
```

---

## P2-09 — Lectura de memoria y PID reuse

**Estado:** BAJO / REVALIDAR.

Las señales están correctamente protegidas por pidfd.

`process_vm_readv` opera por PID. Hay revalidación de identidad que reduce mucho el riesgo, pero existe una ventana teórica entre verificación y lectura.

### Acción recomendada

Antes de rediseñar:

1. documentar exactamente la ventana;
2. cuantificar consecuencia real;
3. estudiar si existe una mejora práctica sin complejizar de forma desproporcionada.

No convertirlo en P1 sin evidencia de impacto.

---

# 6. P3 — limpieza y seguridad incremental

## P3-01 — Docs desfasados y procedimiento de release duplicado

Sonnet detectó referencias antiguas de releases publicadas y release instructions en múltiples documentos.

### Acción

Elegir un documento canónico:

```text
docs/RELEASE.md
```

y hacer que:

- `AGENTS.md`;
- `UPDATER.md`;
- skills/docs auxiliares

enlacen al documento autoridad, sin copiar el procedimiento completo.

Evitar documentos que codifican “la versión actualmente publicada” si ese dato envejece inmediatamente.

---

## P3-02 — Signing key runbook

**Estado:** REVALIDAR.

Sonnet observó documentación que genera una clave con passphrase vacía.

No asumir que la clave real está así configurada.

### Acción

- verificar secret real y acceso;
- documentar rotación;
- documentar compromiso/pérdida de key;
- considerar passphrase si encaja con el job automático;
- documentar cómo sobreviven los clientes existentes a una rotación.

---

## P3-03 — Provenance / SBOM

Agregar después de P1/P2:

- build provenance/attestation;
- SBOM SPDX/CycloneDX;
- hash/signature publication coherente.

Esto mejora supply-chain maturity, pero no reemplaza los runtime integration tests.

---

## P3-04 — `// SAFETY:` consistente

Agregar justificación explícita a `unsafe` donde falte.

Especialmente FFI, raw fd, `fcntl`, pidfd, fork-related code.

---

## P3-05 — `SessionState::Starting`

Revalidar si sigue sin construirse.

- eliminarlo si es realmente muerto;
- o hacer que represente un estado real y tenga tests.

---

## P3-06 — Duplicaciones pequeñas

Revalidar y, si siguen presentes:

- `resolve_context`;
- `read_ppid`;
- `is_descendant_of`;
- fingerprints duplicados si realmente representan lo mismo.

No unificar abstracciones distintas solo porque tienen nombres parecidos.

---

## P3-07 — CSP `style-src 'unsafe-inline'`

Riesgo bajo.

Eliminarlo solo si Tailwind/Tauri actual permite hacerlo sin degradar UX ni meter hacks peores.

No tratarlo como finding de alta severidad.

---

# 7. Hallazgos considerados cerrados — no gastar ciclos salvo regresión

Las auditorías recientes muestran que varios problemas anteriores ya fueron corregidos.

## CERRADO-01 — Dependency audit que podía quedar verde incorrectamente

La política actual parsea el reporte y falla cerrado.

## CERRADO-02 — Tests Yama que se saltaban silenciosamente

Ahora requieren opt-out explícito y el release smoke rechaza ese opt-out.

## CERRADO-03 — AppImage smoke que no ejecutaba el artefacto

El smoke actual ejecuta `AppRun` y sidecars extraídos.

## CERRADO-04 — GitHub Actions sin SHA pin

Los workflows están pinneados.

## CERRADO-05 — Señalización `check -> kill` vulnerable a PID reuse

Reemplazada por pidfd + revalidación + fallback controlado.

## CERRADO-06 — Symlink validation solo léxica

Ahora existe barrido físico post-extraction y test de cadenas.

## CERRADO-07 — Locking con `flock`

Migrado a `fcntl(F_SETLK)` con tests de fork/proceso externo.

## CERRADO-08 — Lockfile Rust duplicado/obsoleto e invariantes de versión incompletas

La revisión reciente reporta el lockfile consolidado y checks de versión ampliados.

---

# 8. Matriz consolidada de hallazgos

| ID | Hallazgo | Prioridad | Evidencia | Próxima acción |
|---|---|---:|---|---|
| P1-01 | Crash consistency prefix/runtime | P1 | Confirmado | journal + recovery + fsync + kill tests |
| P1-02 | Race de `UpdateLease::check()` | P1 | Confirmado Sol | atomic transition + generation tests |
| P1-03 | Cleanup en modo sin supervisor | P1 | Confirmado Sol + path confirmado Grok | eliminar path o testear ownership completo |
| P1-04 | Runtime real no gateado | P1 | Sol + Grok | Wine/UMU integration job |
| P1-05 | Updater N-1→N sin E2E | P1 | Sol + Grok | signed local update harness |
| P1-06 | Ruleset/environment release | P1 | Config externa no verificada | validar GitHub settings |
| P1-07 | Sin RC/soak | P1 | Grok + historial | RC promotion gate |
| P2-01 | Toolchain no pinneado | P2 | Grok | pin Rust/Node |
| P2-02 | Audits fuera de PR | P2 | Grok | gate en PR CI |
| P2-03 | Flags/legacy state-space | P2 | Sol + Grok | inventario + retirement |
| P2-04 | Research mezclado con runtime | P2 | 3 auditorías | separar authority/research |
| P2-05 | IPC TS↔Rust manual | P2 | 3 auditorías | codegen o fixtures exhaustivas |
| P2-06 | Hotspots | P2 | 3 auditorías | refactor por responsabilidad |
| P2-07 | `Result<_, String>` | P2 | Sol + Grok | typed errors graduales |
| P2-08 | `let _ =` / dead code | P2 | Sonnet | clasificar, no borrar a ciegas |
| P2-09 | memory read por PID | P2/P3 | Grok + Sonnet, bajo | documentar/estudiar |
| P3-01 | Docs/release duplicadas | P3 | Sonnet | documento canónico |
| P3-02 | Key rotation/passphrase | P3 | Sonnet, config no verificada | runbook + verificar secret |
| P3-03 | Provenance/SBOM | P3 | Sol + Grok | añadir tras correctness |
| P3-04 | `// SAFETY:` | P3 | Grok | documentar unsafe |
| P3-05 | estado/API muerta | P3 | Grok/Sonnet | eliminar o justificar |
| P3-06 | duplicación menor | P3 | Grok | consolidar si semántica coincide |
| P3-07 | CSP unsafe-inline | P3 | Sonnet | evaluar, no priorizar |

---

# 9. Plan de ejecución para GPT Sol + Opus

## Regla principal

**No lanzar un “fix everything” gigante.**

El repositorio ya tiene invariantes sutiles de lifecycle. Cada grupo debe ser una unidad auditable.

## Track A — Durability / lifecycle

**Ideal para revisión adversarial cruzada entre Sol y Opus.**

1. P1-01 crash consistency.
2. P1-03 supervisor-off lifecycle.
3. segundo barrido de descendants, solo si el análisis demuestra necesidad real.
4. tests de kill/cancel/restart.

### Gate

```text
cargo test --workspace --all-features
clippy -D warnings
fault-injection tests
subprocess SIGKILL tests
```

---

## Track B — Updater / release

1. P1-02 generation race.
2. P1-05 N-1→N.
3. P1-06 GitHub governance.
4. P1-07 RC/soak.
5. P3 provenance después.

### Gate

- updater concurrency suite;
- signed update fixture;
- exact-byte verification;
- no exposición del updater directo al webview;
- update/restart manual smoke.

---

## Track C — Runtime proof

1. Wine 7.16 integration.
2. Proton/UMU integration.
3. prefix create/reuse/reset.
4. runner handoff/shutdown.
5. optional self-hosted RO/Gepard qualification.

### Gate

Artifact durable:

```text
runtime-integration-evidence.json
```

con:

- runner fingerprint;
- test binary hash;
- prefix path/identity;
- start/end status;
- process cleanup result;
- timestamps;
- CI SHA.

---

## Track D — Simplification

Solo después de A/B/C.

1. flag retirement;
2. research/runtime split;
3. IPC contracts;
4. hotspot refactors;
5. typed errors;
6. dead code / diagnostics.

### Gate

No reducir test coverage ni eliminar invariantes para conseguir un diseño “más limpio”.

---

# 10. Protocolo recomendado para cada agente

Cada task entregada a GPT Sol u Opus debería exigir:

```text
1. Inspect current HEAD first.
2. Confirm whether the finding still exists.
3. State the invariant being protected.
4. Add a failing/regression test before or with the fix.
5. Make the smallest coherent patch.
6. Run targeted tests.
7. Run the full relevant suite.
8. Report files changed and why.
9. Report anything intentionally NOT changed.
10. Leave durable evidence/documentation if behavior changed.
```

## Formato de cierre por task

```markdown
### Finding
P1-XX

### Status
FIXED / NOT REPRODUCIBLE / ALREADY FIXED / DEFERRED

### Root cause
...

### Invariant
...

### Changes
...

### Tests
...

### Evidence
...

### Residual risk
...

### Follow-up
...
```

---

# 11. Qué NO debe hacer el plan de remediación

- No reemplazar `ro-sessiond` por un launcher directo más simple.
- No eliminar `(pid,start_time)` ni pidfd.
- No abrir el catálogo de runners arbitrarios para “flexibilidad”.
- No mezclar prefixes entre runners para ahorrar disco.
- No mover seguridad/ownership al frontend.
- No reducir tests para hacer refactors más fáciles.
- No dividir módulos solo para cumplir un límite artificial de LOC.
- No reescribir runtime en una arquitectura nueva sin evidencia de que el diseño actual sea el problema.
- No automatizar Gepard de forma que requiera modificar/desactivar el anti-cheat.
- No introducir más feature flags temporales sin política de retirada.

---

# 12. Definition of Done global

La fase de hardening puede considerarse cerrada cuando:

- [ ] reset de prefix y runtime install sobreviven `SIGKILL` en todos los boundaries probados;
- [ ] updater no puede aceptar resultados stale;
- [ ] no existe un path de launch soportado que deje procesos owned vivos al salir;
- [ ] Wine 7.16 real tiene integration smoke automatizado;
- [ ] Proton/UMU real tiene integration smoke automatizado;
- [ ] updater N-1 → N funciona E2E con firma;
- [ ] toolchain está pinneado;
- [ ] dependency audit corre antes de merge/release;
- [ ] `main`, tags y `release` environment tienen políticas verificadas;
- [ ] stable requiere RC/soak;
- [ ] cada kill-switch tiene owner, test y condición de retirada;
- [ ] los contratos IPC no pueden derivar silenciosamente;
- [ ] research no aumenta innecesariamente el fan-in del runtime operacional;
- [ ] docs de release tienen una sola autoridad;
- [ ] full CI y release smoke quedan verdes después de las remediaciones.

---

# 13. Evaluación consolidada

El resultado conjunto no describe un proyecto “6.8” o “8.1” en sentido absoluto.

La lectura útil es:

> **El núcleo de systems engineering está por encima de la madurez operacional del producto.**

La arquitectura difícil —procesos, ownership, pid reuse, locks, artifacts, release signing— está resuelta con un nivel alto.

La siguiente mejora de calidad no vendrá principalmente de “escribir mejor Rust”. Vendrá de:

1. hacer las mutaciones destructivas **crash-safe**;
2. demostrar automáticamente el camino real de ejecución;
3. endurecer el updater y la cadena de promoción a stable;
4. reducir caminos temporales y estado experimental;
5. hacer que un futuro mantenedor pueda razonar sobre el sistema sin reconstruir cuatro meses de decisiones.

Ese debe ser el criterio para priorizar todo trabajo posterior.
