# Almacenamiento

**Ajustes → Almacenamiento** muestra cada entorno que hay en `~/.local/share/ro-launcher/`, de quién
es y cuánto ocupa. Por ahora sólo muestra: no borra nada. No incluye runners (`runtime/`) ni `cache/`.

## Reglas

- **Mirar no cambia nada.** No se prepara, no se recupera y no se ejecuta ningún runner. Saber qué
  Wine es exigiría ejecutarlo, así que ese caso se informa como «Puede estar en uso».
- **La duda nunca se llama «sin uso».** «Anterior» exige prueba de que el servidor abriría otro.
- El inventario físico es de `tools/prefix_store/inventory.rs`, con la misma clasificación que usa la
  recuperación. Compararlo con la configuración es de `tools/prefix_usage.rs`.

## Estados

| Estado                 | Cuándo                                                                                      |
| ---------------------- | ------------------------------------------------------------------------------------------- |
| Actual                 | Es el que resuelve su servidor con un Proton administrado                                   |
| Puede estar en uso     | Lo creó el mismo tipo de runner que usa su servidor, pero no se puede probar que sea este   |
| Anterior               | Lo creó el otro tipo de runner, o el Proton administrado de su servidor resuelve otra ruta  |
| Sin servidor           | Su servidor ya no está en la lista                                                          |
| Instalación            | Es de un juego instalado desde el launcher que no está en la lista                          |
| Compartido             | `prefix/`, de versiones que usaban uno para todos                                           |
| Antiguo                | Sólo tiene el marcador legacy                                                               |
| Respaldo               | `.<nombre>.reset-backup`, fijo o con fecha                                                  |
| Preparación incompleta | Su preparación no terminó                                                                   |
| Sin verificar          | Manifiesto ausente, dañado o contradictorio, symlink, o su servidor tiene algo interrumpido |

Una preparación interrumpida deja sin verificar todos los entornos de ese servidor: la recuperación
puede traer de vuelta uno que no es el que se ve ahora.

## Lo que se ve

- Cada fila dice sin abrirla de quién es, qué runner la creó, su estado con lo que significa y cuánto
  ocupa. Si dos filas se leerían igual, el título agrega parte del nombre de la carpeta.
- La flecha abre la ruta, el runner completo, la fecha de la carpeta y el motivo de «Sin verificar». La
  fecha no va en la fila porque se confunde con la última partida.
- No se suma cuánto se podría recuperar: todavía no se sabe qué se puede borrar.
- El orden es por servidor y no cambia al llegar los tamaños.

## Tamaños

Se suman los bloques que ocupa cada archivo, sin seguir symlinks (`dosdevices/z:` apunta a `/`) ni
salir de su sistema de archivos. Un archivo con dos nombres cuenta una vez, también en el total entre
entornos. Si algo no se pudo leer, se dice «al menos», redondeado hacia abajo. Los bloques compartidos
por copia (reflinks de Btrfs o XFS) sí se cuentan en cada copia.

Se mide un entorno a la vez y salir de Ajustes lo detiene.
