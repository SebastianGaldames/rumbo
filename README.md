# Rumbo

Un cliente de escritorio para Git™, liviano y de código abierto, que hace fácil ver las ramas y los cambios. Sin IA, sin cuentas y sin telemetría: abres un repositorio y trabajas.

[Read in English](README.en.md)

> Estado: primera versión (0.1). Abre repositorios y carpetas de repositorios (proyectos), dibuja el gráfico de ramas y muestra los commits con las diferencias palabra por palabra. Prepara archivos o bloques sueltos, hace commit y amend, y crea, cambia, renombra y borra ramas y etiquetas, con una paleta de comandos (Ctrl/Cmd+K). Trae, baja y sube cambios con tu propia configuración de git (en un proyecto, trae todos los repositorios a la vez). Además mezcla y hace rebase, resuelve conflictos bloque por bloque (lo mío, lo de ellos o ambos), guarda stashes, compara dos ramas y muestra el historial de un archivo. Lista, muestra, descarga y crea pull requests de GitHub y merge requests de GitLab, y también los comenta, aprueba, mezcla y cierra, con tu `gh` o `glab` instalado (Rumbo nunca ve tus tokens). Los nombres de las ramas van en su propia columna junto al gráfico, marcados como "en este computador", "en el remoto" o ambos. Puedes arrastrar una rama sobre otra para mezclar, hacer rebase o comparar (siempre te pregunta antes), o sobre la sección de pull requests para abrir uno. Las diferencias se pueden agrandar y mostrar el archivo completo, y los archivos con cambios sin commit se pueden editar y guardar ahí mismo (respeta los finales de línea).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-es-dark.png" />
  <img src="docs/screenshot-es.png" alt="Rumbo mostrando el gráfico de ramas de un repositorio pequeño y sus cambios sin guardar" />
</picture>

## Objetivos
- Ver las ramas de forma simple: carriles rectos, colores fijos, solo las ramas que te importan y el estado en palabras claras ("3 commits por delante de main").
- Cambios claros: diferencias por palabra, preparar por archivo o por bloque, comparar dos ramas.
- Liviano: instalador pequeño y poco uso de memoria.
- Windows, macOS y Linux.

## Instalar

Los instaladores de cada versión están en la página de [Releases](https://github.com/SebastianGaldames/rumbo/releases):

| Sistema | Archivo |
| --- | --- |
| Windows | `rumbo_<versión>_x64-setup.exe` (no pide permisos de administrador) o `.msi` |
| macOS | `Rumbo_<versión>_macos_arm64.dmg` (Apple silicon) o `_x64.dmg` (Intel) |
| Linux | `.deb` (Debian, Ubuntu), `.rpm` (Fedora, openSUSE) o `.AppImage` (cualquiera) |

Rumbo necesita tener [Git](https://git-scm.com/downloads) instalado. Los instaladores todavía no están firmados, así que el sistema avisa la primera vez: en Windows elige "Más información" y "Ejecutar de todas formas"; en macOS haz clic derecho sobre Rumbo en Aplicaciones y elige "Abrir".

## Cuentas de GitHub

"Clonar" puede listar tus repositorios de GitHub y los de tus organizaciones. Conecta una o más cuentas (una personal y una del trabajo, por ejemplo) y cambia entre ellas en la lista:

- Con [GitHub CLI](https://cli.github.com) (`gh`) instalado, Rumbo usa todas las cuentas con las que `gh` tiene sesión y no guarda nada. Las cuentas que agregues desde Rumbo quedan en `gh`; se quitan con `gh auth logout --user <cuenta>`.
- Sin `gh`, inicia sesión desde el navegador o pega un token personal. El token de cada cuenta se guarda solo en el almacén seguro del sistema (Administrador de credenciales de Windows, Llavero de macOS, Secret Service), y "Desconectar" lo borra.

Los pull requests usan la cuenta activa de `gh`. Cuando un repositorio es de otra de tus cuentas de `gh`, Rumbo ofrece cambiar `gh` a esa (después de preguntar, porque eso cambia `gh` en todas partes).

Traer, bajar, subir y clonar pasan por tu propio git. En un repositorio de github.com por HTTPS, Rumbo hace que git inicie sesión con la cuenta conectada que corresponde, así que puedes trabajar en repositorios de distintas cuentas sin cambiarte: la cuenta con el nombre del dueño del repositorio o, si no, la primera que según GitHub puede escribir en él. Su token va solo a esa ejecución de git (nunca a tu configuración de git, a tu almacén de credenciales ni a la línea de comandos). Si ninguna cuenta conectada sirve, o GitHub la rechaza, git usa tus propias credenciales como siempre. Las direcciones SSH, y las HTTPS con un usuario escrito (`https://yo@github.com/...`), quedan a tu propia configuración.

## Actualizaciones

La primera vez que abres Rumbo instalado con el .exe de Windows, la app de macOS o el AppImage, te pregunta si quieres que se actualice solo. Si dices que sí, al abrirse revisa en GitHub si hay una versión nueva, la descarga en segundo plano (solo si viene firmada con la clave del proyecto) y la instala al cerrar, o al momento con "Reiniciar y actualizar". Se puede cambiar en Configuración. Las copias instaladas con el .msi, el .deb o el .rpm, y las compiladas desde el código, no se actualizan solas.

## Ejecutar desde el código

Necesitas [Rust](https://rustup.rs) (la última versión estable) y Git. En Linux, también las bibliotecas que aparecen en [el flujo de CI](.github/workflows/ci.yml).

1. Clona el repositorio:

   ```sh
   git clone https://github.com/SebastianGaldames/rumbo.git
   cd rumbo
   ```

2. Ejecuta Rumbo indicando un repositorio o una carpeta (la primera compilación tarda unos minutos):

   ```sh
   cargo run -p rumbo -- <ruta-a-un-repo-o-carpeta>
   ```

   Por ejemplo, `cargo run -p rumbo -- .` abre el propio repositorio de Rumbo. Sin ruta, abre la pantalla de inicio con tus repositorios y proyectos recientes.

3. Si prefieres un ejecutable optimizado:

   ```sh
   cargo build --release -p rumbo
   ```

   Queda en `target/release/rumbo` (`rumbo.exe` en Windows) y se usa igual: `target/release/rumbo <ruta>`.

Una carpeta que no es un repositorio se abre como proyecto: Rumbo busca los repositorios que tiene dentro (hasta dos niveles de profundidad) y muestra una pestaña por cada uno, además de un resumen.

Las pruebas se corren con `cargo test --workspace`.

El código es un workspace de Cargo:

| Crate | Qué hace |
| --- | --- |
| `rumbo` | La app: la ventana y las vistas, hechas con [GPUI](https://www.gpui.rs) mediante `gpui-kit`. |
| `rumbo-core` | Modelos de repositorio. Lee con [`gix`](https://github.com/GitoxideLabs/gitoxide), escribe con el `git` instalado y vigila los cambios en los archivos. Los pull requests van con `gh` y `glab`. |
| `rumbo-graph` | Carriles y colores del gráfico de ramas. |
| `rumbo-diff` | Diferencias por línea y por palabra. |
| `rumbo-i18n` | Textos de la interfaz en inglés y español ([Fluent](https://projectfluent.org)). |
| `rumbo-config` | Ajustes, proyectos y colores de ramas, guardados como TOML en la carpeta de configuración del sistema. |

## Licencia
MIT. Ver [LICENSE](LICENSE).

Git y el logo de Git son marcas registradas de Software Freedom Conservancy. Rumbo es un proyecto independiente y no está afiliado ni respaldado por el proyecto Git ni por Software Freedom Conservancy.
