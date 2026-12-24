<div align="center">

<img src="assets/icon/rumbo.svg" width="96" alt="">

# Rumbo

**Ve tus ramas y tus cambios con claridad.**<br>
Un cliente de escritorio para Git™, liviano y de código abierto, para Windows, macOS y Linux.

<a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Última versión" src="https://img.shields.io/github/v/release/SebastianGaldames/rumbo?style=flat-square&color=2563eb&label=versi%C3%B3n"></a> <a href="https://github.com/SebastianGaldames/rumbo/actions/workflows/ci.yml"><img alt="Pruebas" src="https://img.shields.io/github/actions/workflow/status/SebastianGaldames/rumbo/ci.yml?branch=main&style=flat-square&label=pruebas"></a> <a href="LICENSE"><img alt="Licencia MIT" src="https://img.shields.io/badge/licencia-MIT-16a34a?style=flat-square"></a> <a href="https://www.rust-lang.org"><img alt="Hecho con Rust" src="https://img.shields.io/badge/hecho%20con-Rust-c2410c?style=flat-square&logo=rust&logoColor=white"></a>

<a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Descargar para Windows" src="https://img.shields.io/badge/Windows-2563eb?style=for-the-badge"></a> <a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Descargar para Mac" src="https://img.shields.io/badge/macOS-7c3aed?style=for-the-badge&logo=apple&logoColor=white"></a> <a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Descargar para Linux" src="https://img.shields.io/badge/Linux-ea580c?style=for-the-badge&logo=linux&logoColor=white"></a>

[Read in English](README.en.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-es-dark.png" />
  <img src="docs/screenshot-es.png" alt="Rumbo mostrando el gráfico de ramas de un repositorio pequeño y sus cambios sin guardar" />
</picture>

</div>

Rumbo no tiene cuentas propias ni telemetría. Escribe con el Git que ya tienes, así que tu configuración, tus credenciales, tus hooks y tus llaves SSH siguen funcionando.

## 📥 Descargar

Abre la [última versión](https://github.com/SebastianGaldames/rumbo/releases/latest) y descarga **un solo archivo**, el de tu computador:

| Tu computador | Archivo |
| --- | --- |
| 🟦 **Windows** | `rumbo_<versión>_x64-setup.exe` |
| 🟪 **Mac** con chip Apple (M1 o más nuevo) | `Rumbo_<versión>_macos_arm64.dmg` |
| 🟪 **Mac** con chip Intel | `Rumbo_<versión>_macos_x64.dmg` |
| 🟧 **Linux**: Ubuntu, Debian, Mint | `rumbo_<versión>_amd64.deb` |
| 🟧 **Linux**: Fedora, openSUSE | `rumbo-<versión>-1.x86_64.rpm` |
| 🟧 **Linux**: cualquier otro | `rumbo_<versión>_x86_64.AppImage` |

El .exe de Windows no pide permisos de administrador; el `.msi` es para empresas que instalan así. Los demás archivos no los necesitas: los usa Rumbo para actualizarse.

> [!IMPORTANT]
> Rumbo necesita tener [Git](https://git-scm.com/downloads) instalado.

> [!NOTE]
> Los instaladores todavía no están firmados, así que el sistema avisa la primera vez. En Windows elige "Más información" y "Ejecutar de todas formas"; en macOS haz clic derecho sobre Rumbo en Aplicaciones y elige "Abrir".

## ✨ Qué hace

| | Con Rumbo |
| --- | --- |
| 🌿 **Ramas** | Un gráfico con carriles rectos y colores fijos, y los nombres en su propia columna. Arrastra una rama sobre otra para mezclar, hacer rebase o comparar: siempre pregunta antes. |
| 📝 **Cambios** | Diferencias por palabra. Prepara archivos o bloques sueltos, haz commit, corrige el último y edita un archivo ahí mismo. |
| 🔀 **Conflictos** | Se resuelven bloque por bloque: lo mío, lo de ellos, ambos o a mano. |
| 🗂️ **Proyectos** | Abre una carpeta con varios repositorios, mira cómo está cada uno y tráelos todos a la vez. |
| 🔃 **Pull requests** | Crea, revisa, comenta y mezcla los de GitHub (`gh`) y GitLab (`glab`). |
| ⚙️ **GitHub Actions** | Mira las ejecuciones, sus trabajos y el final del registro de lo que falló, y vuelve a correrlas. |
| 📋 **Jira** | Tablero, tarjetas y ramas creadas desde una tarjeta, para cada carpeta. |
| 👥 **Varias cuentas** | Una personal y una del trabajo a la vez, y eliges con cuál se hace commit en cada repositorio. |
| 🤖 **Tu propia IA, si quieres** | Claude Code, GitHub Copilot o Codex pueden sugerir un mensaje u organizar tus cambios en ramas y commits. |
| 🎨 **A tu gusto** | Temas claro, oscuro y dos de cristal, en español e inglés. |

También tiene stashes, etiquetas, historial de un archivo, unir commits y reset, y siempre dice lo que va a pasar.

### ⌨️ Atajos útiles

| Teclas | Acción |
| --- | --- |
| <kbd>Ctrl</kbd> <kbd>K</kbd> | Paleta de comandos |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>O</kbd> | Clonar un repositorio |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>N</kbd> | Crear un repositorio |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>M</kbd> | Agrandar las diferencias |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>J</kbd> | Tablero de Jira |

En macOS, <kbd>⌘</kbd> en vez de <kbd>Ctrl</kbd>.

## 🤖 Tu IA

Rumbo no tiene IA propia ni te pide claves. Si ya usas una, hay dos formas, ambas en **Rumbo > Tu IA**:

- **Desde Rumbo:** dos botones junto al resumen del commit sugieren el mensaje o proponen ramas y commits. Usan Claude Code, GitHub Copilot CLI o Codex con tu sesión.
- **Desde tu IA:** por MCP, puede pedirle a Rumbo que haga commit y push, cree tarjetas y trabaje con pull requests.

> [!TIP]
> Tú decides. No se envía nada hasta que aprietas un botón y aceptas, los archivos que parecen tener claves nunca se envían, y tú apruebas lo que se va a hacer, salvo que actives el modo automático.

## 👥 Cuentas de GitHub

"Clonar" puede listar tus repositorios de GitHub y los de tus organizaciones. Conecta una o más cuentas (una personal y una del trabajo, por ejemplo) y cambia entre ellas en la lista:

- Con [GitHub CLI](https://cli.github.com) (`gh`) instalado, Rumbo usa todas las cuentas con las que `gh` tiene sesión y no guarda nada. Las cuentas que agregues desde Rumbo quedan en `gh`; se quitan con `gh auth logout --user <cuenta>`.
- Sin `gh`, inicia sesión desde el navegador o pega un token personal. El token de cada cuenta se guarda solo en el almacén seguro del sistema (Administrador de credenciales de Windows, Llavero de macOS, Secret Service), y "Desconectar" lo borra.

Los pull requests usan la cuenta activa de `gh`. Cuando un repositorio es de otra de tus cuentas de `gh`, Rumbo ofrece cambiar `gh` a esa (después de preguntar, porque eso cambia `gh` en todas partes).

Traer, bajar, subir y clonar pasan por tu propio git. En un repositorio de github.com por HTTPS, Rumbo hace que git inicie sesión con la cuenta conectada que corresponde, así que puedes trabajar en repositorios de distintas cuentas sin cambiarte: la que elegiste para ese repositorio; si no, la que se llama como su dueño o la primera que según GitHub puede escribir en él. Su token va solo a esa ejecución de git (nunca a tu configuración de git, a tu almacén de credenciales ni a la línea de comandos). Si ninguna cuenta conectada sirve, o GitHub la rechaza, git usa tus propias credenciales como siempre. Las direcciones SSH, y las HTTPS con un usuario escrito (`https://yo@github.com/...`), quedan a tu propia configuración.

Cuando dos o más de tus cuentas pueden subir a un repositorio, una flecha junto a la foto de su dueño te deja elegir con cuál se hace commit y push ahí. La elección queda en la configuración de Git de ese repositorio, y "Como en tu Git" la deshace.

## 🔄 Actualizaciones

La primera vez que abres Rumbo instalado con el .exe de Windows, la app de macOS o el AppImage, te pregunta si quieres que se actualice solo. Si dices que sí, al abrirse revisa en GitHub si hay una versión nueva, la descarga en segundo plano (solo si viene firmada con la clave del proyecto) y la instala al cerrar, o al momento con "Reiniciar y actualizar". Se puede cambiar en Configuración. Las copias instaladas con el .msi, el .deb o el .rpm, y las compiladas desde el código, no se actualizan solas.

## 🛠️ Ejecutar desde el código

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

## 📄 Licencia

MIT. Ver [LICENSE](LICENSE).

Git y el logo de Git son marcas registradas de Software Freedom Conservancy. Rumbo es un proyecto independiente y no está afiliado ni respaldado por el proyecto Git ni por Software Freedom Conservancy.
