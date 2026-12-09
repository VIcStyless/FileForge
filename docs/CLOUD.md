# FileForge Cloud

Nube privada de FileForge: API REST en **Rust + Axum**, metadatos en
**PostgreSQL**, contenido en almacenamiento **S3-compatible** (Tigris en Fly.io).

Instancia oficial: **https://fileforge-cloud.fly.dev** (`/healthz` para el estado).

## Arquitectura

```
App / CLI ──HTTPS──▶ Fly.io (fileforge-cloud, Axum)
   │                     │  metadatos, sesiones, cuotas, enlaces
   │                     ▼
   │               PostgreSQL (fileforge-db, Fly, red privada)
   │
   └──URL firmada (5–60 min)──▶ Tigris (bucket privado fileforge-files-*)
```

* Los bytes **no pasan por el servidor**: la API firma (SigV4) una URL por
  cada parte de subida y por cada descarga; el cliente habla directamente con
  el bucket. Las credenciales del bucket solo existen como *secrets* de Fly.
* Subidas multiparte (partes de ≥ 8 MiB, hasta 9 000 partes) y **reanudables**:
  el cliente recuerda el `upload_id`; al reanudar pregunta qué partes tiene ya
  el servidor y sigue desde ahí. Descargas reanudables con `Range` y
  verificación SHA-256 antes de mover el archivo a su sitio.
* Nada se sobrescribe en silencio: índice único (carpeta, nombre sin
  mayúsculas); al subir se elige `error`, `rename` o `version`.
* Versiones: se guardan las 10 últimas de cada archivo; restaurar una versión
  crea otra (el historial es lineal).
* Papelera: borrar mueve el elemento y su contenido; restaurar lo devuelve
  (a la raíz si su carpeta ya no existe, renombrando si hay conflicto). Se
  purga automáticamente a los 30 días. Los blobs se borran solo cuando ninguna
  versión los referencia (las copias comparten contenido).

## Seguridad

| Aspecto | Implementación |
|---|---|
| Contraseñas | Argon2id (m=19 MiB, t=2, p=1), PHC; verificación en hilo aparte; mínimo 10 caracteres |
| Sesiones | Token aleatorio de 256 bits (`ffs_…`), solo se guarda su SHA-256; caducidad deslizante de 30 días; una por dispositivo; revocables |
| Recuperación | 10 códigos de un solo uso (hash SHA-256) mostrados al registrarse; regenerables con la contraseña |
| Enumeración | Login con correo inexistente tarda lo mismo (hash ficticio) y devuelve el mismo error |
| Límites | Por IP y por cuenta: registro 5/h, login 20/5 min por IP y 10/5 min por correo, recuperación 5/h, API 1200/min, enlaces 60/min |
| Separación | Toda consulta filtra por `owner_id`; un usuario no puede direccionar nodos de otro |
| Enlaces | Token de 256 bits (`ffl_…`) solo en hash; contraseña Argon2id; caducidad; límite de descargas atómico; revocación inmediata; la página pública usa CSP estricta |
| Transporte | HTTPS forzado (Fly), HSTS, `nosniff`, `no-referrer`, `X-Frame-Options: DENY`, `Cache-Control: no-store` |
| Logs | Método + plantilla de ruta + estado + latencia. Nunca tokens, rutas con tokens, cuerpos ni nombres de archivo |
| Cuerpos | JSON ≤ 1 MiB; partes con tamaño máximo firmado; archivo ≤ `MAX_FILE_MB` |
| Rutas | Nombres sin `/`, `\` ni caracteres de control; los árboles descargados se validan contra *path traversal* |

## API (v1)

Base: `https://fileforge-cloud.fly.dev/api/v1`. Autenticación:
`Authorization: Bearer ffs_…`. Errores: `{"error": {"code", "message"}}`.

### Cuenta y sesiones
| Método | Ruta | Descripción |
|---|---|---|
| POST | `/auth/register` | `{email, password, display_name?, device_name, platform}` → `{token, session_id, user, recovery_codes}` |
| POST | `/auth/login` | `{email, password, device_name, platform}` → `{token, session_id, user}` |
| POST | `/auth/logout` | Revoca la sesión actual |
| GET | `/auth/sessions` | Dispositivos con sesión (marca la actual) |
| DELETE | `/auth/sessions/{id}` | Revoca una sesión |
| POST | `/auth/sessions/revoke-others` | Revoca todas menos la actual |
| POST | `/auth/password` | `{current_password, new_password}` (revoca las demás sesiones) |
| POST | `/auth/recover` | `{email, recovery_code, new_password}` |
| POST | `/auth/recovery-codes` | `{password}` → códigos nuevos |
| GET/PATCH | `/me` | Perfil (`display_name`) |

### Archivos
| Método | Ruta | Descripción |
|---|---|---|
| GET | `/nodes?parent=root\|ID&sort=name\|size\|updated\|type&order=asc\|desc` | Listado + ruta (breadcrumbs) |
| GET | `/nodes/{id}` | Nodo + ruta |
| GET | `/nodes/{id\|root}/tree` | Descendientes con ruta relativa, SHA-256 y versión (sincronización) |
| POST | `/folders` | `{parent_id, name}` |
| PATCH | `/nodes/{id}` | `{name?, parent_id?, favorite?}` (mover sin ciclos) |
| POST | `/nodes/{id}/copy` | `{parent_id?, name?}` (copia profunda, cuenta en la cuota) |
| DELETE | `/nodes/{id}` | A la papelera |
| POST | `/nodes/{id}/restore` | Restaurar |
| GET | `/nodes/{id}/download?version=` | `{url, name, size, sha256, expires_in}` |
| GET | `/nodes/{id}/versions` · POST `/nodes/{id}/versions/{vid}/restore` | Versiones |
| GET/DELETE | `/trash` · DELETE `/trash/{id}` | Papelera, vaciar, purgar |
| GET | `/search?q=` · `/recent` · `/favorites` · `/quota` · `/activity` · `/resolve?path=` | |

### Subidas
| Método | Ruta | Descripción |
|---|---|---|
| POST | `/uploads` | `{parent_id, name, size, mime?, on_conflict}` → `{upload_id, part_size, part_count}` |
| POST | `/uploads/{id}/parts` | `{part_numbers: [...]}` → URLs firmadas (1 h) |
| GET | `/uploads/{id}` | Partes ya recibidas (reanudar) |
| POST | `/uploads/{id}/complete` | `{parts: [{part_number, etag}], sha256}` → nodo |
| DELETE | `/uploads/{id}` | Abortar |

### Compartir
| Método | Ruta | Descripción |
|---|---|---|
| POST | `/shares` | `{node_id, password?, expires_in_hours?, max_downloads?}` → `{share, token, url}` |
| GET | `/shares` · DELETE `/shares/{id}` | Listar, revocar |
| GET | `/public/shares/{token}?password=` | Info pública (y archivos si es carpeta) |
| POST | `/public/shares/{token}/download` | `{password?, node_id?}` → URL firmada (5 min) |
| GET/POST | `/s/{token}` | Página HTML para quien no tiene la app |

## Despliegue en Fly.io (lo que se hizo)

```bash
fly apps create fileforge-cloud
fly postgres create --name fileforge-db --region cdg --vm-size shared-cpu-1x \
    --initial-cluster-size 1 --volume-size 1 --autostart
fly machine update <id> -a fileforge-db --env FLY_SCALE_TO_ZERO=1h   # se apaga sin uso
fly postgres attach fileforge-db -a fileforge-cloud                 # DATABASE_URL (secret)
fly storage create -a fileforge-cloud -n fileforge-files-vicstyless # Tigris privado (secrets AWS_*)
cd backend && fly deploy --remote-only
```

Las migraciones (`backend/migrations`) se aplican al arrancar. Un proceso
interno limpia cada 30 min sesiones caducadas, subidas abandonadas (7 días) y
la papelera de más de 30 días.

### Variables

`DATABASE_URL`, `PUBLIC_URL`, `STORAGE` (`s3`|`local`), `BUCKET_NAME`,
`AWS_ENDPOINT_URL_S3`, `AWS_REGION`, `AWS_ACCESS_KEY_ID`,
`AWS_SECRET_ACCESS_KEY`, `STORAGE_DIR` y `SIGNING_KEY` (modo local),
`DEFAULT_QUOTA_MB` (2048), `MAX_FILE_MB` (2048), `ALLOW_REGISTRATION`,
`TRUST_FLY_CLIENT_IP`, `DB_MAX_CONNECTIONS`, `PORT`.

### Servidor propio

`STORAGE=local` guarda los blobs en disco y sirve URLs firmadas con HMAC desde
`/blob/{token}` (con soporte de `Range`): suficiente para una instalación
pequeña o para desarrollo. Cualquier S3 (AWS, R2, MinIO) funciona con
`STORAGE=s3`.

## Costes estimados (tarifas públicas de Fly.io/Tigris, diciembre 2026)

| Recurso | Configuración | Coste aproximado |
|---|---|---|
| API `fileforge-cloud` | shared-cpu-1x 256 MB, se para sin tráfico (`auto_stop_machines`) | ~0 $ en reposo; ≈ 2 $/mes si estuviera encendida 24/7 |
| PostgreSQL `fileforge-db` | 1 nodo shared-cpu-1x 256 MB, volumen 1 GB, *scale-to-zero* tras 1 h | 0,15 $/mes de volumen + cómputo solo mientras está encendida (≤ ≈ 2 $/mes) |
| Tigris | bucket privado | 5 GB/mes incluidos; después ≈ 0,02 $/GB-mes; sin coste de salida |
| Ancho de banda | — | Las transferencias van directas a Tigris; la API solo mueve JSON |

**Total esperado con uso personal: ≈ 0–3 $/mes.** No se creó Managed Postgres
(≈ 38 $/mes) ni máquinas dedicadas. Para reducirlo a cero: `fly scale count 0`
en ambas apps (los datos se conservan).
