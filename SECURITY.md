# Política de seguridad

## Informar de una vulnerabilidad

No abras un *issue* público. Usa **GitHub → Security → Report a
vulnerability** (aviso privado) en este repositorio. Incluye pasos para
reproducirlo, versión y plataforma. Respuesta inicial en un plazo razonable;
se publicará un aviso cuando haya corrección.

## Alcance

* App y motor: procesamiento de archivos no confiables (decodificadores,
  extracción de archivos comprimidos, documentos), ejecución de FFmpeg/LibreOffice.
* FileForge Cloud (`backend/`): autenticación, sesiones, autorización entre
  usuarios, enlaces compartidos, URLs firmadas, límites de peticiones.

## Medidas implementadas

Resumen en [docs/CLOUD.md](docs/CLOUD.md#seguridad). En local: escritura
atómica y verificación de cada salida, nunca sobrescribir, extracción con
protección contra *path traversal*, enlaces simbólicos y bombas de
descompresión, límites de memoria al decodificar imágenes, procesos externos
sin shell y con cancelación, sesión guardada con permisos 0600, TLS con rustls.

## Versiones soportadas

Solo la última versión publicada recibe correcciones de seguridad.
