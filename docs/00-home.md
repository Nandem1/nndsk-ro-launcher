# RO-Launcher: mapa de arquitectura

RO-Launcher es un launcher Tauri v2, Linux-first, para Ragnarok Online. Gestiona runners Wine/Proton,
prefixes aislados por servidor, gráficos (DXVK/dgVoodoo), instalaciones guiadas, herramientas de
juego (AutoPot, AutoBuff, Spammer), Discord Rich Presence y actualizaciones firmadas del AppImage.

Este mapa es el punto de entrada. Registra el modelo mental (límites, flujos, invariantes) y enlaza al
código; no duplica inventarios. Ante un desacuerdo, mandan el código y sus tests, luego
[`AGENTS.md`](../AGENTS.md) para los invariantes de producto y seguridad.

```mermaid
flowchart TB
    HOME[00 Home] --> ARCH[01 Arquitectura y límites]
    ARCH --> RT[02 Runtime y lanzamiento]
    ARCH --> SESS[03 Supervisión y memoria]
    ARCH --> TOOLS[04 Herramientas e input]
    ARCH --> DATA[05 Datos y ownership]
    ARCH --> DEL[06 Empaquetado y entrega]
    ARCH --> INST[07 Instalaciones y entorno]
    RT --> SESS
    SESS --> TOOLS
    INST --> RT
```

| Pregunta                                             | Nota                                              |
| ---------------------------------------------------- | ------------------------------------------------- |
| ¿Qué procesos y módulos existen, y quién depende de quién? | [01-architecture](01-architecture.md)             |
| ¿Cómo se elige runner/prefix y se lanza el juego?     | [02-runtime-launch](02-runtime-launch.md)         |
| ¿Quién posee los procesos Wine y la lectura de memoria? | [03-sessions-memory](03-sessions-memory.md)       |
| ¿Cómo funcionan AutoPot, AutoBuff, Spammer y Presence? | [04-tools-input](04-tools-input.md)               |
| ¿Qué se persiste, dónde y quién puede mutarlo?        | [05-data](05-data.md)                             |
| ¿Cómo se empaqueta, valida, publica y actualiza?      | [06-delivery](06-delivery.md)                     |
| ¿Cómo se prepara el entorno, se instala un cliente y se usan OpenSetup/dgVoodoo? | [07-installations-environment](07-installations-environment.md) |

## Fuentes de autoridad

1. [`AGENTS.md`](../AGENTS.md): invariantes de producto, seguridad, método de trabajo y la política
   Living Architecture para mantener este mapa.
2. Código y tests: fijan lo que existe hoy.
3. Documentación **vigente**, que se mantiene en el mismo diff que el código:
   - estas notas `00`–`07`, que explican límites y flujos;
   - [`contracts/`](contracts/): contratos detallados
     ([supervisor de sesiones](contracts/PTRACE_SESSION_SUPERVISOR_PLAN.md),
     [instalaciones guiadas](contracts/GAME_INSTALLERS.md),
     [sistema de diseño](contracts/design-system.md));
   - [`guides/`](guides/): procedimientos operacionales
     ([updater y release](guides/UPDATER.md), [nndsk-ro-proton](guides/NNDSK_RO_PROTON.md),
     [Wine 7.16](guides/WINE_716_RUNTIME.md)).
4. [`legacy/`](legacy/README.md): **solo histórico**. Planes cerrados, investigaciones fechadas y los
   ADR 001–007. Los ADR registran por qué se decidió algo en su momento; no describen el
   comportamiento actual ni obligan a mantenerlos. Nada de `legacy/` tiene autoridad sobre lo anterior.

Las capturas y la referencia del sistema de diseño siguen en [`design-review/`](design-review/README.md) y
[`design-reference/`](design-reference/refined.html) porque `scripts/review-design.mjs` las lee y escribe en
esas rutas.

## Estado de esta documentación

Creada con el modo bootstrap a partir de una inspección selectiva del código. No se ejecutó la app ni
la suite de tests para producirla: los flujos describen el control de flujo leído en el código, no una
validación en runtime.
