# ADR-007: updater oficial Tauri con lease en el host

| Campo    | Valor                                                                 |
| -------- | --------------------------------------------------------------------- |
| Estado   | Sustituido por [ADR-008](ADR-008-backend-layers-and-ui-hosts.md). Tauri ya no está |
| Fecha    | 2026-09-30                                                            |
| Alcance  | AppImage Linux, sin guest SDK updater/process                         |
| Decisión | `UpdateLease` host-owned + `tauri-plugin-updater` como único verificador |

## 1. Contexto

El launcher necesita actualizaciones firmadas del AppImage sin ampliar CSP, sin
confiar argumentos del WebView y sin romper el contrato multi-cliente (Wine /
`ro-sessiond` vivos).

## 2. Decisión

1. **Lease en el host.** `UpdateLease` es la máquina de estados. El WebView solo ve
   `UpdateSnapshot` y cuatro comandos sin argumentos de confianza.
2. **Plugin oficial como único verificador.** minisign vía `tauri-plugin-updater`.
   SHA-256 del release es evidencia humana, no autenticidad.
   `requireSignedVersion` impide emparejar un `version` inflado con un artefacto antiguo.
   El CLI de empaquetado debe ser 2.12 o posterior para que la firma lleve `version:`.
3. **Guest API denegada.** Se registra el plugin Rust para el backend. Las
   capabilities llevan `updater:deny-*` explícitos y CI falla si aparece
   `updater:default` / `updater:allow-*` o los paquetes JS `@tauri-apps/plugin-updater`
   / `@tauri-apps/plugin-process`.
4. **IdleClients.** Se atestigua antes de descargar y otra vez antes de reemplazar
   el AppImage. Instalar no apaga servicios. Al reiniciar se comprueba idle y se
   reserva la admisión bajo el mismo mutex que admite clientes; luego se reserva
   la de instalaciones guiadas solo si no hay workers activos. Si la segunda
   reserva falla, se libera la primera. No se llama a `stop_all_games` ni se
   cancelan instalaciones para obtener idle. `RunEvent::Exit` realiza la limpieza.
5. **Reinicio explícito.** Tras instalar, fase `readyToRestart`. El usuario reinicia;
   no hay auto-restart.
6. **Activación AppImage en el host.** `Update::download` sigue siendo el único
   transporte/verificador. El host valida el formato AppImage y escribe un temporal
   hermano exclusivo; conserva el modo, sincroniza archivo tras chmod, hace un
   único rename sobre el destino y sincroniza el directorio. El destino antiguo
   nunca se mueve a un backup. Un fallo después del rename informa la activación
   sin rollback. [Protocolo y límites de F-03](../features/UPDATER.md#activación-atómica-del-appimage-f-03):
   SIGKILL probado, power-loss sin calificar, carrera entre procesos pendiente F-04.

## 3. Consecuencias

- El arranque no espera a la red: `useUpdateBootstrap` corre después de mostrar la
  ventana, fuera de `useAppInit`.
- Un cambio de pubkey deja fuera a clientes viejos hasta que reinstalan o reciben
  un puente firmado con la clave anterior.
- Desarrollo sin AppImage permanece en `unavailable`; no muta `current_exe`.
