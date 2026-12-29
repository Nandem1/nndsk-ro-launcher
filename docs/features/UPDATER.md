# Actualizaciones del AppImage (Tauri updater)

Cómo firmar, publicar y rotar la clave del updater oficial de RO-Launcher.

## Generar el par de claves

Ejecuta el CLI del repositorio con una ruta de salida **fuera** de él: el privado nunca entra en git.
En una rotación usa otro nombre de fichero para no pisar la clave anterior:

```bash
npm run tauri signer generate -- -w "$HOME/.tauri/nndsk-ro-launcher.key"
```

La CLI pide la contraseña de forma interactiva. Usa una real y no la pases con `-p`: quedaría
en el historial del shell y visible en la lista de procesos.

La CLI escribe:

- privado: `~/.tauri/nndsk-ro-launcher.key`
- público: `~/.tauri/nndsk-ro-launcher.key.pub`

Copia el **contenido** del `.pub` a `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`.
No pongas una ruta de fichero. El pubkey del repo es el material público de verificación.

`plugins.updater.requireSignedVersion` está en `true`. Hace falta `@tauri-apps/cli`
2.12 o posterior. Ese CLI escribe `version:` en el comentario de confianza de
minisign. Un `latest.json` que anuncie otra versión con un artefacto viejo pero
bien firmado se rechaza. El CLI 2.11.2 firmaba sin `version:` y el plugin
rechazaría todos los updates.

## Secretos y variables de GitHub

| Nombre                               | Tipo                         | Uso                                                                     |
| ------------------------------------ | ---------------------------- | ----------------------------------------------------------------------- |
| `TAURI_SIGNING_PRIVATE_KEY`          | Secret del entorno `release` | Contenido del `.key` privado                                            |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Secret del entorno `release` | Contraseña de la clave. Vacío solo si la clave se generó sin contraseña |
| `RO_LAUNCHER_DISCORD_APPLICATION_ID` | Variable del repositorio     | Solo dígitos; se embebe en el binario de release                        |

No subas el privado, la contraseña ni un Application Secret / bot token.

## Protecciones de GitHub

Se configuran una vez, en Settings. `node scripts/check-github-protection.mjs` comprueba antes de cada
release que siguen puestas; solo lee.

| Dónde                          | Configuración                                                                                                                                   |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Ruleset de la rama por defecto | PR obligatorio con 0 aprobaciones; checks `quality`, `npm-dependency-audit` y `rustsec-dependency-audit`; sin force-push ni borrado; sin bypass |
| Ruleset de tags `v*.*.*`       | Sin mover ni borrar; sin bypass                                                                                                                 |
| Entorno `release`              | Aprobación del mantenedor; solo tags `v*.*.*`                                                                                                   |
| Releases                       | Inmutables una vez publicadas                                                                                                                   |

- Se piden 0 aprobaciones porque hay un solo mantenedor y GitHub no deja aprobar un PR propio.
- La aprobación del entorno llega cuando el AppImage ya está compilado y probado. Es la autorización
  para firmar: la da el mantenedor en la web, nunca un agente.
- Un token de administrador puede quitar todo esto. Los agentes deberían usar uno limitado a este
  repositorio, sin `Administration` ni `Deployments` de escritura. Con ese token el script no puede
  leer la configuración y falla: lo ejecuta el mantenedor.
- Si una regla impide una corrección urgente, el mantenedor la desactiva a mano y la repone después.

## Ciclo de release

El procedimiento (elegir versión, bump, tag, revisar el borrador y registrar la calificación) vive
solo en la skill [release-ro-launcher](../../.cursor/skills/release-ro-launcher/SKILL.md). El agente
prepara el borrador; publicarlo es decisión del usuario. Publicar es lo que hace visible
`https://github.com/Nandem1/nndsk-ro-launcher/releases/latest/download/latest.json`
para los AppImage instalados.

Los jobs de CI, release-cache, release y audit consumen `rust-toolchain.toml` y `.nvmrc`.
Node usa su npm incluido; el CLI Tauri viene de `package-lock.json`. El gate
`check-release-invariants.mjs` incluye la política de toolchains. Los pins controlan
la selección de herramientas, no garantizan builds idénticos byte a byte.

`release.yml` tiene cuatro jobs y solo uno ve la clave privada:

1. `release-config` lee la variable pública `RO_LAUNCHER_DISCORD_APPLICATION_ID` del
   repositorio. No ejecuta código del repositorio ni referencia secretos.
2. `build` (sin secretos) exige CI verde, corre los checks estáticos y la política de audit,
   compila un AppImage **sin firmar** (`createUpdaterArtifacts:false` vía `--config`; el codegen de
   Tauri no embebe ese campo, el binario es el mismo) y ejecuta
   `scripts/smoke-release-artifact.sh` sobre ese archivo: `ro-launcher` arranca por `AppRun`,
   `ro-inputd` responde su protocolo JSON y el `ro-sessiond` extraído pasa `orphan_reparent`
   (exige `ptrace_scope=1`). Sube el AppImage probado y publica su SHA-256 como output.
3. `sign` (entorno `release`) espera la aprobación del mantenedor, instala el CLI fijado con `npm ci --ignore-scripts`, comprueba el
   SHA-256, y un único paso recibe la clave para ejecutar
   `tauri signer sign --app-version X.Y.Z`. Luego verifica la firma con el pubkey embebido.
4. `publish` (`contents: write`, sin clave) vuelve a verificar hash y firma con
   `scripts/updater-release.mjs`, crea el draft, sube AppImage, `.sig`, `RO-Launcher_amd64.AppImage.sha256`
   y `release-smoke.txt`, y genera `latest.json` con `linux-x86_64` y `linux-x86_64-appimage`
   apuntando a la URL de API del asset (igual que hacía `tauri-action`).

Si `publish` falla después de crear el draft, borra ese draft antes de relanzar el job: la
creación falla a propósito si el release ya existe.
`scripts/check-release-invariants.mjs` rechaza volver a `tauri-action`, referenciar la clave fuera
del paso de firma, acciones sin SHA, `continue-on-error`, `|| true` o el opt-out de Yama.

## Actualizar los SHA de GitHub Actions

Todas las `uses:` remotas están fijadas a un commit completo con el tag revisado como comentario.
Para actualizar una, revisa el changelog del tag nuevo y resuelve su commit:

```bash
git ls-remote https://github.com/actions/checkout 'refs/tags/v4^{}' 'refs/tags/v4'
```

Usa el commit pelado (`^{}`) cuando el tag es anotado. Sustituye SHA y comentario en
todos los ficheros de `.github/workflows/` y `.github/actions/` a la vez, y ejecuta
`node scripts/check-release-invariants.mjs`.

## Clave de firma: custodia, pérdida y rotación

Los AppImage instalados solo aceptan la clave pública con la que se compilaron. No existe
revocación remota: cambiar la clave en el repositorio no afecta a quien ya tiene el launcher.

`check-release-invariants.mjs` fija la clave pública de producción. Una rotación cambia
`tauri.conf.json` y esa constante en el mismo commit; cualquier otro cambio de clave falla en CI.

**Custodia.** El secreto del entorno `release` no se puede leer de vuelta. Guarda una copia cifrada
del `.key` fuera de GitHub y de este equipo, y la contraseña en otro sitio. Comprueba la copia
restaurada con una firma de verdad, sobre un fichero desechable:

```bash
echo prueba > /tmp/firma.bin
npm run tauri signer sign -- -f /ruta/a/la/copia.key --app-version 0.0.0 /tmp/firma.bin
node scripts/updater-release.mjs verify --file /tmp/firma.bin --sig /tmp/firma.bin.sig --version 0.0.0
```

**Rotación planificada** (la clave vieja sigue siendo tuya y de nadie más):

1. Genera el par nuevo.
2. Publica una versión puente que embeba la clave pública **nueva** pero se firme con la privada
   **vieja**. Los clientes actuales la aceptan y desde entonces confían en la nueva. `release.yml`
   verifica tres veces contra la clave embebida (en `sign`, en `publish` y al escribir `latest.json`)
   y rechazaría esta versión: hace falta un cambio revisado, solo para ese tag, que pase
   `--pubkey <clave pública vieja>` a esas tres llamadas de `updater-release.mjs`.
3. A partir de la siguiente versión firma con la nueva y sustituye los secretos de `release`.
4. Quien se salte la versión puente debe reinstalar a mano: `latest.json` solo anuncia la última.
   Mantén la puente como última el tiempo que consideres razonable.

**Clave perdida** (nadie más la tiene). No hay versión puente posible. Genera otra clave, publica una
versión nueva y pide a los usuarios que descarguen e instalen el AppImage una vez. Sus datos en
`~/.local/share/ro-launcher` no dependen de la clave. El launcher instalado mostrará un error de
firma al intentar actualizar; no debe saltárselo.

**Clave comprometida** (otra persona pudo copiarla). La clave sola no basta para llegar a los
usuarios: también hay que poder publicar en GitHub Releases. En este orden:

1. Congela el canal: revoca sesiones y tokens de GitHub con permiso de escritura, borra
   `TAURI_SIGNING_PRIVATE_KEY` y su contraseña del entorno `release` y no publiques nada.
2. Comprueba la última versión publicada contra la copia de su registro de calificación guardada
   fuera de GitHub: SHA-256 del AppImage y de `latest.json`, y que la versión, la URL y la firma del
   manifiesto apuntan a ese AppImage. Una firma válida no basta, porque la clave está expuesta. Si
   algo no coincide, o no hay registro, retira esa release.
3. Genera otra clave y publica una versión que la embeba. No uses una versión puente: cualquiera con
   la clave vieja podría firmar una equivalente. Los usuarios reinstalan a mano.
4. Avisa en el README y en las notas de la release: qué versiones confían en la clave vieja, que no
   deben aceptar más actualizaciones desde ellas y el SHA-256 de la versión limpia.

## Calificación del updater (F-11)

Hay dos niveles y ninguno usa la clave de producción.

- **L1, en cada `cargo test`** (`src-tauri/src/updater/qualification_tests.rs`): el plugin real contra un
  servidor HTTPS local, con claves desechables. Cubre la actualización válida, firmas y versiones
  que deben rechazarse y la activación del fichero.
- **L2, manual** (`updater-e2e.yml` o `node scripts/updater-e2e.mjs --evidence=/ruta/absoluta.json`
  en Linux con pantalla o `xvfb-run`): compila dos AppImage de prueba, instala el antiguo en un HOME
  desechable y deja que se actualice y se reinicie solo. Comprueba la secuencia de versiones, que el
  fichero final es exactamente el nuevo y que los ajustes del usuario siguen ahí.

La feature `updater-e2e` solo existe para esos AppImage. Los scripts de invariantes rechazan que
entre en otras features o en `release.yml`, y un binario optimizado con ella no compila sin la
autorización explícita del script.

L2 no califica los bytes de una release publicada ni una actualización iniciada por una versión
anterior: la transición 0.3.3 → 0.4.0 ejecuta el instalador de 0.3.3, que sustituye el fichero en su
sitio. Esa transición solo se puede comprobar con el canal real, en un equipo aislado.

## AppImageLauncher

Instalar y reiniciar son operaciones distintas. La instalación atestigua que no hay
clientes antes de descargar y otra vez antes de la activación del AppImage en el host.
No cierra instalaciones guiadas, presencia, herramientas, sesiones ni input; tanto
un error de instalación como `readyToRestart` dejan el launcher utilizable.

El reinicio exige `readyToRestart`. Bajo el mutex del registro de clientes comprueba
que no hay clientes iniciando, ejecutando o deteniéndose y reserva la admisión de
lanzamientos. Luego reserva la admisión de instalaciones guiadas bajo su propio
mutex, solo si no hay workers activos. Si esa segunda reserva falla, se libera la
primera. Las reservas no cancelan trabajos y su rollback no revierte el cierre
terminal de instalaciones de una salida real. Ambas permanecen cerradas al llamar
a `AppHandle::restart()`; `RunEvent::Exit` es el dueño de la limpieza de servicios.
Los fallos de limpieza se registran en `diagnostics.log`.

En Tauri 2.11.2 `AppHandle::restart() -> !` no retorna: desde el worker del comando
solicita la salida al event loop, que entrega `RunEvent::Exit` antes de relanzar.
Si falla esa solicitud, Tauri usa su reinicio directo; esa ruta de emergencia no
garantiza el callback de salida. El flujo completo con dos AppImages firmados lo
ejecuta [`updater-e2e.yml`](#calificación-del-updater-f-11).

Límite del hardening F-02: estas reservas cubren clientes y ejecución de instalaciones
guiadas. Preparación/reset de prefixes, importación de artefactos y herramientas de
servidor conservan sus propios contratos; aún pueden entrar antes de que el cierre
de sesiones de salida los rechace. Una interrupción ahí la cubre la recuperación de
prefixes (F-05) y de artefactos (F-06) del
[plan de hardening](../FINAL_HARDENING_PLAN.md).
F-04 impide un segundo desktop sobre la misma raíz de datos; los guards por recurso
siguen coordinando la CLI de importación.

El updater sustituye el fichero `APPIMAGE` en su sitio. No llama a `ail-cli`.
La entrada de escritorio de AppImageLauncher sigue apuntando a la misma ruta.
La activación usa un temporal hermano en el mismo directorio, sin fallback a copy/delete.

En desarrollo (`tauri:dev`) la fase es `unavailable` / AppImage-only: no hay red ni
reemplazo de `current_exe`.

## Activación atómica del AppImage (F-03)

Tauri conserva el endpoint, el manifiesto, la descarga y la verificación minisign,
incluida la coincidencia con la versión firmada (`requireSignedVersion`). El
manifiesto por sí solo no está firmado. Solo después de que `Update::download`
devuelva bytes autenticados, el launcher activa el AppImage; no llama a
`Update::install` ni añade otro verificador criptográfico.

La dependencia del plugin desactiva sus features por defecto y conserva
`rustls-tls` y `system-proxy` explícitamente. Su feature `zip` (también habilita
tar/gzip) no se usa: la descarga y la verificación siguen en Tauri, y la
activación local solo acepta el AppImage sin comprimir. Esto elimina el ZIP
transitivo del instalador Windows del grafo sin sustituirlo mediante overrides.

El destino viene de `packaged_appimage(app)`: el `APPIMAGE` capturado en `Env` del
host por Tauri, la misma fuente que el plugin 2.12.0 usa para su `extract_path`
privado. Ni el WebView ni el manifiesto eligen una ruta. Se exige una ruta absoluta
a un archivo regular ejecutable y se rechaza un destino symlink. Se comprueba la
identidad de formato del payload: cabecera ELF64 little-endian completa y marcador
type-2 `AI\x02` en offset 8, como el artefacto de este producto y la
[especificación AppImage](https://github.com/AppImage/AppImageSpec/blob/master/draft.md#type-2-image-format).
Gzip, tar y otros paquetes fallan cerrados; no se extraen archivos. Esta defensa
de formato no interpreta todo ELF/SquashFS; la autenticidad y la integridad de la
descarga siguen siendo responsabilidad exclusiva de Tauri.

Protocolo, con el gate F-01 retenido:

1. Validar el payload sin mutación; inspeccionar destino y guardar su modo.
2. Abrir el directorio padre para su fsync; rechazar un padre symlink.
3. Resolver el nombre reservado `.<nombre>.update-tmp` en ese mismo directorio.
   Retirar un temporal regular anterior del mismo usuario y con un solo hardlink.
   Un symlink, directorio, FIFO, hardlink o archivo de otro usuario se conserva y
   produce un error. No se trunca ni se sigue un objeto existente.
4. Crear el temporal exclusivamente (`O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC`, 0600).
5. `write_all` de los bytes verificados; chmod al modo original; `sync_all` del
   archivo para sincronizar contenido y metadatos del modo final.
6. `rename(2)` del temporal **sobre** el destino: único punto de commit.
7. `sync_all` del directorio padre. El rename consume el nombre temporal.

No se mueve el AppImage antiguo a un backup. Antes del rename, cualquier error
ordinario conserva el destino antiguo e intenta retirar solo el temporal recién
creado; un fallo de limpieza se incluye en el error. Un SIGKILL puede dejar ese
temporal, incluso parcial; el siguiente intento lo retira y lo crea otra vez.
Después del rename, el destino nuevo es autoritativo. Si el fsync del directorio
falla se informa que el AppImage ya fue activado pero su durabilidad no pudo
confirmarse; no se intenta rollback. El proceso/mount actual puede seguir usando
el inode antiguo hasta el reinicio explícito.

La prueba negativa es inspección del código **bloqueado** de
`tauri-plugin-updater 2.12.0`, `updater.rs:1053–1127`: elegía un tempdir en el
mismo dispositivo, movía el destino a `current_app.AppImage`, escribía directamente
en el destino original y luego restauraba permisos. En el error ordinario intentaba
renombrar el backup de vuelta; el drop del tempdir lo eliminaba en éxito. Entre
el primer rename y la escritura el destino faltaba, y durante la escritura podía
contener bytes parciales. No había fsync del archivo ni del directorio.

Los tests de F-03 usan procesos reales y pipes, sin sleeps: SIGKILL inmediatamente
antes del rename conserva bytes y modo antiguos, deja un temporal completo y el
retry funciona; SIGKILL inmediatamente después del rename, **antes del fsync del
padre**, conserva bytes y modo nuevos. También se prueba un short write real con
`RLIMIT_FSIZE` en un hijo desechable. Los hooks solo existen en el binario de tests.
Esto califica interrupción de proceso/SIGKILL en directorios desechables, **no**
pérdida de alimentación: el orden de fsync está implementado pero no calificado
contra power-loss. La actualización N-1 → N se califica aparte, en F-11.
La propiedad de instancia F-04 excluye dos desktops sobre la misma raíz de datos
antes de que cualquiera pueda competir por este temporal; no se añade otro mutex
para AppImage.

## Propiedad de instancia desktop (F-04)

La entrada desktop adquiere `OperationGuard("instance", app_data_dir())` antes de
configurar WebKit, construir `Builder`, `GameState`, repositorios, updater o
diagnósticos. La autoridad existente `utils/paths.rs` define la raíz como
`$HOME/.local/share/ro-launcher`: allí viven settings, servidores, instalaciones,
runtime y `locks/`. CWD, ejecutable, AppImage, servidor y prefix no eligen la clave.
`XDG_DATA_HOME` no sustituye esta raíz. La normalización existente de OperationGuard
resuelve aliases de HOME incluso antes de crear los padres ausentes.

Un guard local envuelve el callback completo de inicialización y `.run()`, incluido
`RunEvent::Exit`, la limpieza de F-02 y el reinicio. Los locks siguen siendo registros
POSIX exclusivos (`fcntl(F_SETLK)`), por proceso, con descriptor `FD_CLOEXEC`.
No se heredan con fork ni sobreviven a la muerte del dueño, incluido SIGKILL.
Los archivos `locks/<sha256>.lock` no se truncan ni eliminan: un archivo persistente
no representa propiedad persistente y todos los participantes abren el mismo inode.

El sucesor puede arrancar antes de la muerte de su predecesor. En la dependencia
bloqueada Tauri 2.11.2, `app.rs:1422–1428` ejecuta nuestro callback de salida y
`cleanup_before_exit()` **antes** de `process::restart`; `process.rs:74–91` hace
`Command::spawn()` y enseguida `exit(0)`. Por eso se permite **un segundo** de handoff,
con reintentos cada 25 ms y tiempo monotónico (`Instant`). Este margen cubre la
planificación del spawn/exit final, no la duración de la limpieza previa. No garantiza
el handoff si el predecesor queda suspendido después del spawn durante más de un
segundo. Los fallbacks de restart también usan ese mismo spawn/exit; F-02 conserva
su limitación de entrega del callback en esos fallbacks.

Solo `Busy` se reintenta; los errores de filesystem/permisos fallan inmediatamente
y no se clasifican como otra instancia. Si otro desktop conserva la raíz al vencer
el plazo, el perdedor escribe `RO-Launcher ya está abierto para <raíz>` a stderr y
sale con código 1 antes de inicializar estado, diagnósticos o ventanas. No roba el
lock, no termina al dueño ni agrega IPC para enfocar su ventana.

`--import-runtime /ruta/absoluta/archive.tar.zst` despacha antes de la entrada desktop
y conserva únicamente sus guards runtime/artefactos. La nueva propiedad no cambia
el gate/candidato de F-01, la reserva y limpieza de F-02 ni la activación de F-03.
La recuperación de prefixes (F-05) y de artefactos (F-06) es independiente de este lock.

El AppImage instalado y `npm run tauri:dev` sobre el mismo HOME deben entrar en
conflicto. Para desarrollar en paralelo usa un HOME absoluto desechable, además de
XDG config/cache/data aislados si quieres aislar también las bibliotecas de escritorio:

```bash
dev_root=$(mktemp -d /tmp/ro-launcher-dev.XXXXXX)
env HOME="$dev_root" XDG_DATA_HOME="$dev_root/data" \
  XDG_CONFIG_HOME="$dev_root/config" XDG_CACHE_HOME="$dev_root/cache" \
  CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" \
  RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" npm run tauri:dev
```

Raíces distintas pueden coexistir. No hay un selector de raíz en el producto, pero
HOME aislados pueden ejecutar el mismo fichero AppImage. F-04 no serializa updates
de ese fichero entre raíces diferentes: para desktops instalados aislados usa
copias AppImage separadas. El desarrollo sin empaquetar no activa AppImages.
La exclusividad es propiedad cooperativa del producto, no una defensa frente a un
proceso malicioso del mismo usuario que borre o sustituya los archivos de lock.
