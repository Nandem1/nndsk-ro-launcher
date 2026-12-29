# ADR-008: capas del backend y ventana reemplazable

| Campo                 | Valor                                                                    |
| --------------------- | ------------------------------------------------------------------------ |
| Estado                | Aceptado e implementado                                                  |
| Fecha                 | 2026-12-28                                                               |
| Decisión              | Un solo crate de backend, un solo dueño del estado y límites comprobados |
| Autoridad relacionada | [`AGENTS.md`](../../AGENTS.md)                                           |

## Contexto

El backend vivía dentro de `src-tauri`, así que probar otra interfaz obligaba a tocar todo. Además, 18
módulos dependían unos de otros en círculo: cambiar uno arrastraba a los demás. No había un dueño único
del estado, y un aviso fallido a la ventana podía dar por fallida una preparación que había terminado
bien.

## Decisión

1. `crates/ro-launcher-app` contiene la lógica de backend y no conoce ninguna interfaz. Incluye la descarga
   firmada de actualizaciones. `crates/ro-launcher-desktop` se queda con la ventana y el reinicio.
2. Un host crea un `Application` y llama a `api`. No accede a repositorios, sesiones ni
   leases; sólo conserva el permiso de reinicio que `api` le entrega.
3. Los avisos a la ventana son de mejor esfuerzo: no cambian el resultado de una operación.
4. El almacenamiento y la recuperación de prefixes (`prefix_store`) quedan debajo de las sesiones; la
   preparación (`prefix`) queda encima. El protocolo de locks, leases y recuperación no cambió.
5. [`tests/architecture.rs`](../../crates/ro-launcher-app/tests/architecture.rs) falla si una capa usa
   algo prohibido o si aparece un ciclo entre áreas. Es una barrera sobre el código fuente, no una
   garantía para cualquier forma posible de escribir una dependencia.

## Lo que se evita a propósito

- Repartir el backend en varios crates, un framework de inyección o repositorios genéricos.
- Convertir todos los errores de texto en enums: sólo donde quien llama actúe distinto.
- Cambiar locks, leases, recuperación, fingerprints o selección de runner a la vez que se mueve código.
- Mantener dos implementaciones de la misma lógica.

## Ventana GPUI

`crates/ro-launcher-desktop` reemplazó a Tauri, React y Node. No había usuarios ni datos que conservar, así
que se retiraron sin convivencia ni migraciones. Queda Node para los scripts de publicación, sin
paquetes, y el firmador en `packaging/signer`: cambiar de firmador es otra decisión.

Reglas de esa ventana:

- El backend corre en Tokio; la ventana sólo espera resultados. Lo que bloquea va a un hilo aparte.
- Los logs tienen límite, el progreso guarda sólo lo último y las salidas de juegos se entregan una a
  una. La lista de clientes se pide al backend; los eventos sólo avisan de que cambió.
- Preparar y lanzar son operaciones distintas (`api::prepare_play` y `api::launch_prepared`). Un entorno
  recién preparado nunca abre el juego solo, y ambas fallan si la configuración guardada cambió.
- Agregar o quitar un servidor espera al disco. Los ajustes se ven al instante y se escriben en orden; una
  escritura fallida queda pendiente y se reintenta. Si la lista no se pudo leer, no se escribe.
- La ventana manda sólo los servidores que cambiaron (`api::change_servers`), nunca la lista completa: así no
  puede deshacer lo que agregó una instalación.
- Rearmar lleva la configuración y la carpeta que el jugador confirmó, y se rechaza si el juego está dentro.
- Un cambio de ajustes lleva el cliente para el que se hizo: nunca llega a otro juego.
- Los interruptores muestran lo que el backend dice que está corriendo, y lo encendido siempre se puede
  apagar.
- Al cerrar se guarda, se deja terminar un cambio de entorno en curso, se detiene todo y se espera un
  momento al resto.
- Sólo se reemplaza el AppImage montado que contiene a este programa, y sólo si el archivo es el mismo que
  al abrir. La ruta la da el runtime del AppImage; uno extraído no se actualiza. La versión que cuenta es la del comentario firmado, no la de `latest.json`.
- Al reiniciar tras actualizar, el proceso se convierte en la versión nueva y suelta la anterior.
- Nada se mueve cuando llega una respuesta: lo que se está cargando ocupa desde el principio el mismo
  lugar, y un error aparece encima de la página. Sólo cambia el tamaño lo que el jugador abre.
- Cada servidor de la lista dice cómo está. El elegido se comprueba primero y el resto, de a uno.
- Los benchmarks A/B siguen en el backend, pero no tienen pantalla aquí.
