# Contribuir a FileForge

1. Abre un *issue* describiendo el cambio (o elige uno existente).
2. Crea una rama desde `main` y mantén los commits pequeños y descriptivos.
3. Antes de abrir el PR, ejecuta lo mismo que CI:

```bash
(cd engine && cargo fmt --check && cargo clippy --release --features cli && cargo test --release -- --test-threads=1)
(cd backend && cargo fmt --check && cargo build --release)
(cd app && flutter analyze && flutter test)
# con un servidor local en marcha:
FILEFORGE_SERVER=http://127.0.0.1:8787 FF=engine/target/release/fileforge scripts/e2e-cloud.sh
```

## Normas

* **Nada simulado.** Una función de la UI debe hacer el trabajo real (o no
  mostrarse). Si una plataforma no la soporta, se indica en la UI y en
  `docs/ROADMAP.md`.
* **Una sola lógica.** Las conversiones, el cliente cloud y la sincronización
  viven en `engine/`; la app y la CLI solo los llaman.
* **Nunca sobrescribir datos del usuario** sin una confirmación explícita;
  borrar siempre a una papelera cuando exista.
* **Sin secretos en el repositorio.** Credenciales en variables de entorno o
  *secrets* de Fly/GitHub.
* Textos de la interfaz en español; identificadores y comentarios de código en inglés.

Licencia de las contribuciones: MIT (la del proyecto).
