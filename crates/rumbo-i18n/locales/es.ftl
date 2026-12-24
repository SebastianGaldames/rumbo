# Textos de la interfaz de Rumbo, español.

## Barra superior
open-folder = Abrir carpeta
opening = Abriendo…
# Botón que cambia al otro idioma, escrito en ese idioma.
no-project = Sin carpeta
switch-project = Cambiar de proyecto
project-summary = Resumen
start-tab = Inicio
new-tab = Nueva pestaña
close-tab = Cerrar pestaña
fetch = Traer
pull = Bajar
push = Subir
later-milestone = Llega en una próxima versión
detached = sin rama
reload = Recargar

## Pantalla de inicio
start-open = Abrir…
start-clone = Clonar…
start-create = Crear…
start-tagline = Un cliente simple para Git. Abre un repositorio, o una carpeta con varios, para empezar.
start-projects = Proyectos
start-recent = Repos recientes
start-empty = Todavía no hay nada. Abre un repositorio, o una carpeta con repositorios para agruparlos como proyecto.
project-repo-count = { $count ->
    [one] 1 repositorio
   *[other] { $count } repositorios
}
opened-ago = abierto { $when }
no-repos-found = No se encontraron repositorios en esta carpeta ni dos niveles más abajo.

## Columna izquierda
section-changes = Cambios
section-branches = Ramas
section-tags = Etiquetas
section-prs = Pull requests
section-stash = Stash
filter-branches = Filtrar ramas
branches-local = Locales
branches-remote = Remotas
branches-show-more = +{ $count } más
branches-show-fewer = Mostrar menos
no-tags = Todavía no hay etiquetas.
nothing-to-commit = Nada que guardar.
merged = mezclada
current = actual

## Grafo
uncommitted = { $count ->
    [one] Cambios sin guardar (1)
   *[other] Cambios sin guardar ({ $count })
}
folded-commits = { $count } commits
search-commits = Buscar commits: mensaje, autor o id
search-results = { $count ->
    [one] 1 commit encontrado
   *[other] { $count } commits encontrados
}
search-none = Ningún commit coincide.

## Panel de detalle
detail-author = Autor
detail-date = Fecha
detail-commit = Commit
detail-parents = Padres
detail-files = Archivos
pick-file = Elige un archivo para ver qué cambió.
diff-binary = Archivo binario: no hay texto que comparar.
diff-too-large = Demasiado grande para comparar ({ $size } MB).
diff-skipped = { $count ->
    [one] 1 línea sin cambios
   *[other] { $count } líneas sin cambios
}
diff-same = Sin diferencias.
close-panel = Cerrar panel
change-added = agregado
change-modified = modificado
change-deleted = borrado
change-renamed = renombrado
change-untracked = nuevo
change-conflicted = conflicto
renamed-from = desde { $path }

## Resumen del proyecto
summary-repo = Repositorio
summary-branch = Rama
summary-base = Frente a main
summary-remote = Remoto
summary-changes = Cambios
summary-ahead-behind = { $ahead } adelante · { $behind } atrás
summary-on-base = en main
summary-remove = Quitar de la lista
summary-close = Cerrar
summary-close-tip = Cerrar esta carpeta y todas sus pestañas
summary-close-loose-tip = Cerrar los repositorios sin carpeta y sus pestañas
summary-editor = Editor
summary-terminal = Terminal
summary-reload = Actualizar
summary-reload-tip = Volver a leer el estado de cada repositorio, sin conectarse al remoto
update-ask-title = ¿Actualizar Rumbo automáticamente?
update-ask-body = Al abrirse, Rumbo revisará en GitHub si hay una versión nueva, la descargará en segundo plano (solo si viene firmada por el proyecto) y la instalará al cerrar. No envía nada tuyo. Puedes cambiarlo cuando quieras en Configuración.
update-ask-yes = Sí, actualizar solo
update-ask-no = No, gracias
update-ready = Rumbo { $version } está lista: se instala al cerrar.
update-restart = Reiniciar y actualizar
settings-updates = Actualizaciones
settings-updates-on = Automáticas
settings-updates-off = Desactivadas
settings-updates-about = Versión { $version }. Al abrir, busca una versión nueva, la descarga y la instala al cerrar.
settings-updates-checking = Buscando una versión nueva…
settings-updates-downloading = Descargando Rumbo { $version }…
settings-updates-latest = Tienes la última versión ({ $version }).
settings-updates-failed = No se pudo revisar o descargar una versión nueva. Se intentará la próxima vez que abras Rumbo.
settings-updates-manual = Versión { $version }. Esta copia no se actualiza sola (compilada desde el código, instalada con el .msi o con el gestor de paquetes del sistema): descarga las nuevas versiones desde GitHub.
summary-empty = No hay repositorios en la lista. Ábrelos desde «+» y aparecerán aquí.
open-repo-page = Abrir { $name } en el navegador
open-editor = Abrir en { $editor }
open-editor-none = No se encontró ningún editor de código instalado
open-editor-failed = No se pudo abrir { $editor }: { $error }
choose-account = Elegir con qué cuenta haces commit y push aquí
account-now = Aquí los commits y push salen como { $name } ({ $email })
account-git = Como en tu Git
account-chosen = Desde ahora, los commits y push de este repositorio salen como { $name } ({ $email }).
account-back = Este repositorio vuelve a usar el nombre y correo de tu Git.
account-failed = No se pudo cambiar la cuenta
choose-editor = Elegir editor
open-terminal-repo = Abrir una terminal en este repositorio
open-terminal-folder = Abrir una terminal en la carpeta del proyecto
terminal-failed = No se pudo abrir una terminal: { $error }
fetch-all = Traer todo

## Errores y estados vacíos
not-a-repo = Esta carpeta no es un repositorio.
git-not-run = No se pudo ejecutar git: { $error }
read-failed = No se pudo leer el repositorio: { $error }
no-commits = Este repositorio todavía no tiene commits.

## Estado de la rama
status-ahead = { $count ->
    [one] 1 commit tuyo que { $base } no tiene
   *[other] { $count } commits tuyos que { $base } no tiene
}
status-behind = { $count ->
    [one] { $base } tiene 1 que tú no
   *[other] { $base } tiene { $count } que tú no
}
status-on-base = Estás en la rama base
status-no-base = Sin rama base (main o master)
status-sync = { $push } sin subir · { $pull } por bajar
status-no-upstream = Sin rama remota
status-no-changes = Sin cambios pendientes
status-changed-files = { $count ->
    [one] 1 archivo cambiado
   *[other] { $count } archivos cambiados
}

## Tiempo relativo
time-just-now = recién
time-minutes = hace { $n } min
time-hours = hace { $n } h
time-days = { $n ->
    [one] hace 1 día
   *[other] hace { $n } días
}
time-months = { $n ->
    [one] hace 1 mes
   *[other] hace { $n } meses
}
time-years = { $n ->
    [one] hace 1 año
   *[other] hace { $n } años
}

## Cambios y commit
changes-staged = Preparados
changes-unstaged = Sin preparar
changes-none-staged = Nada preparado todavía. Marca los archivos o bloques que quieres en el commit.
changes-none-unstaged = No quedan cambios sin preparar.
changes-split = Arrastra hacia arriba o hacia abajo para dar más espacio a una lista. Doble clic: vuelve al medio
stage-all = Preparar todo
unstage-all = Quitar todo
stage-file = Preparar archivo
unstage-file = Quitar de preparados
stage-hunk = Preparar este bloque
unstage-hunk = Quitar este bloque de preparados
new-file-whole = Archivo nuevo: se prepara completo
discard = Descartar
discard-file = Descartar los cambios del archivo
discard-new-file = Borrar el archivo nuevo
discard-hunk = Descartar este bloque
discard-all = Descartar todos los cambios sin preparar
confirm-discard-all-title = ¿Descartar todos los cambios sin preparar?
confirm-discard-all-body = { $count ->
    [one] 1 archivo vuelve a como estaba (si es nuevo, se borra).
   *[other] { $count } archivos vuelven a como estaban (los nuevos se borran).
} Los cambios preparados se mantienen. Esto no se puede deshacer.
discard-only-unstaged = Solo se descartan cambios sin preparar. Quita el archivo de preparados primero.
confirm-discard-file-title = ¿Descartar los cambios de { $file }?
confirm-discard-file-body = Los cambios sin preparar de este archivo se pierden y no se pueden recuperar.
confirm-discard-new-title = ¿Borrar { $file }?
confirm-discard-new-body = Es un archivo nuevo que Git todavía no guarda. Se borra de la carpeta y no se puede recuperar.
confirm-discard-hunk-title = ¿Descartar este bloque?
confirm-discard-hunk-body = Las líneas de este bloque vuelven a como estaban. El cambio no se puede recuperar.
commit-summary = Resumen del commit (obligatorio)
commit-description = Descripción (opcional)
commit-amend = Corregir el último commit
commit-button = Hacer commit
commit-button-count = { $count ->
    [one] Hacer commit de 1 archivo
   *[other] Hacer commit de { $count } archivos
}
commit-amend-button = Corregir commit
commit-need-summary = Escribe un resumen para el commit.
commit-need-staged = Prepara al menos un archivo para hacer commit.
commit-no-head = Todavía no hay commits que corregir.
commit-hint = { $keys } para hacer commit
amend-hint = Se reemplaza el último commit con este mensaje y lo preparado.
commit-done = Commit hecho: { $summary }
commit-amended = Commit corregido: { $summary }
working = Trabajando…
cancel = Cancelar
ok = Entendido
delete = Borrar
rename = Renombrar

## Ramas y etiquetas
branch-new = Nueva rama
branch-new-title = Crear rama
branch-new-from = Desde { $from }
branch-name = Nombre de la rama
branch-switch-after = Cambiar a la nueva rama
branch-create = Crear rama
branch-created = Rama { $name } creada
branch-switch = Cambiar a esta rama
branch-switch-to = Cambiar a { $name }
branch-switched = Ahora estás en { $name }
branch-switched-carry = Ahora estás en { $name }. Tus cambios sin guardar vinieron contigo.
branch-switched-stash = Ahora estás en { $name }. Tus cambios quedaron guardados en un stash: "Pop" los trae de vuelta.
switch-changes-title = ¿Cambiar a { $name }?
switch-changes-body = Tienes { $count ->
    [one] un cambio sin commit
   *[other] { $count } cambios sin commit
}. Rumbo puede guardarlos antes en un stash (uno automático, que "Pop" trae de vuelta después), o llevarlos contigo a { $name }.
switch-stash = Guardar en stash y cambiar
switch-carry = Llevarlos conmigo
auto-stash-message = Stash automático: { $from } antes de cambiar a { $to }
branch-create-here = Crear rama aquí…
branch-create-from = Crear rama desde aquí…
branch-rename = Renombrar…
branch-rename-title = Renombrar la rama { $name }
branch-renamed = La rama ahora se llama { $name }
branch-delete = Borrar…
branch-delete-title = ¿Borrar la rama { $name }?
branch-delete-body = Se borra solo en este repositorio. Sus commits siguen en las otras ramas que los tengan.
branch-delete-unmerged-title = La rama { $name } tiene trabajo que no está en otra rama
branch-delete-unmerged-body = Tiene commits que no están en ninguna otra rama. Si la borras igual, esos commits pueden perderse.
branch-delete-force = Borrar igual
branch-deleted = Rama { $name } borrada
branch-remote-label = remota
name-empty = Escribe un nombre.
name-invalid = Ese nombre no sirve: sin espacios ni ~ ^ : ? * [ \, sin empezar con «-» y sin terminar en «/» o «.».
name-exists = Ya existe una con ese nombre.
tag-create-here = Crear etiqueta aquí…
tag-new-title = Crear etiqueta
tag-on = En { $commit }
tag-name = Nombre de la etiqueta (por ejemplo v1.0)
tag-annotated = Etiqueta anotada (con mensaje)
tag-message = Mensaje de la etiqueta
tag-create = Crear etiqueta
tag-created = Etiqueta { $name } creada
tag-delete = Borrar etiqueta…
tag-delete-title = ¿Borrar la etiqueta { $name }?
tag-delete-body = Se borra solo en este repositorio; si ya se subió a un remoto, allá sigue.
tag-deleted = Etiqueta { $name } borrada
copy-commit-id = Copiar el id del commit

## Errores de git
error-title-stage = No se pudo preparar
error-title-unstage = No se pudo quitar de preparados
error-title-discard = No se pudo descartar
error-title-commit = No se hizo el commit
error-title-switch = No se cambió a { $name }
error-title-branch = No se pudo completar la operación con la rama
error-title-tag = No se pudo completar la operación con la etiqueta
problem-local-changes = Tienes cambios sin guardar en estos archivos y esta operación los sobrescribiría. Haz commit, guárdalos en un stash o descártalos primero. No se cambió nada.
problem-untracked = Hay archivos nuevos que esta operación sobrescribiría. Muévelos, haz commit o bórralos primero. No se cambió nada.
problem-not-merged = La rama tiene commits que no están en ninguna otra rama.
problem-exists = Ya existe una rama o etiqueta con ese nombre.
problem-invalid-name = Ese nombre no está permitido para una rama o etiqueta.
problem-branch-in-use = No se puede borrar la rama en la que estás (o que está abierta en otra carpeta de trabajo). Cambia de rama primero.
problem-nothing-to-commit = No hay nada preparado para el commit.
problem-identity = Git no sabe tu nombre ni tu correo. Configúralos con «git config --global user.name» y «user.email».
problem-patch = El archivo cambió mientras tanto y el bloque ya no calza. Se volvió a leer: inténtalo de nuevo.
problem-locked = Otro programa de Git está usando este repositorio. Espera a que termine e inténtalo otra vez.
problem-unmerged = Hay un merge o rebase a medias con conflictos sin resolver.
problem-signing = No se pudo firmar. Revisa tu configuración de firma (GPG o SSH).
problem-hook = Un hook del repositorio (un script que revisa cada commit) lo detuvo. Esto dijo:
problem-unknown = Git no pudo completar la operación.
problem-auth = El servidor no aceptó tu usuario. Rumbo nunca guarda contraseñas: git usa las tuyas. Ejecuta una vez «git fetch» en una terminal para que git te pida tus datos (o configura Git Credential Manager) y vuelve a intentar.
problem-ssh = El servidor rechazó tu clave SSH, o todavía no confías en ese servidor. Prueba tu clave con «ssh -T git@<servidor>» en una terminal (también te deja aceptar el servidor la primera vez) y vuelve a intentar.
problem-network = No se pudo llegar al servidor. Revisa tu conexión a internet o la VPN, y la dirección del remoto («git remote -v»).
problem-remote-not-found = El repositorio remoto no existe o no tienes acceso. Revisa su dirección con «git remote -v».
problem-no-upstream = Esta rama todavía no sigue a una rama remota. Súbela una vez para publicarla.
problem-no-remote = Este repositorio no tiene remoto. Agrega uno con «git remote add origin <dirección>».
problem-push-rejected = El remoto tiene commits que tú no tienes. Baja primero y vuelve a subir.
problem-pull-diverged = Tu rama y el remoto tienen commits nuevos. Elige merge o rebase.
problem-dirty = Tienes cambios sin guardar. Haz commit o guárdalos en un stash primero.
problem-detached = No estás en ninguna rama. Cambia a una rama primero.
files-affected = Archivos:
show-raw = Ver el texto original de git
hide-raw = Ocultar el texto original

## Paleta de comandos
palette-placeholder = Busca una acción, rama o commit…
palette-branches-placeholder = Cambiar a la rama…
palette-actions = Acciones
palette-branches = Ramas
palette-commits = Commits
palette-empty = Nada coincide.
action-stage-all = Preparar todo
action-commit = Hacer commit
action-amend = Corregir el último commit
action-discard = Descartar los cambios elegidos
action-new-branch = Crear rama…
action-switch-branch = Cambiar de rama…
action-show-changes = Ver cambios sin guardar
action-search = Buscar commits
action-reload = Recargar
action-shortcuts = Lista de atajos
palette-merge-placeholder = Mezclar en la rama actual la rama…
palette-rebase-placeholder = Rebase de la rama actual sobre…
palette-compare-placeholder = Comparar la rama actual con…
action-fetch = Traer
action-pull = Bajar
action-push = Subir
action-push-tags = Subir etiquetas
action-merge = Mezclar una rama en la actual…
action-rebase = Rebase de la actual sobre una rama…
action-compare = Comparar ramas…
action-stash = Guardar cambios en un stash
action-pop-stash = Recuperar el último stash (pop)
action-conflicts = Ver conflictos

## Atajos de teclado
shortcuts-title = Atajos de teclado
shortcuts-general = General
shortcuts-navigation = Navegación
shortcuts-changes = Cambios y commit
shortcuts-branches = Ramas
sc-open = Abrir repo o carpeta
sc-new-tab = Nueva pestaña
sc-close-tab = Cerrar pestaña
sc-next-tab = Pestaña siguiente / anterior
sc-goto-tab = Ir a la pestaña N (1 a 9)
sc-palette = Paleta de comandos
sc-shortcuts = Lista de atajos
sc-reload = Recargar
sc-sections = Cambios, Ramas, Pull requests, Stash, Tareas (1 a 5)
sc-move = Moverse por commits o archivos
sc-open-item = Abrir detalle
sc-close-panel = Cerrar panel
sc-search = Buscar commits
sc-toggle-stage = Preparar o quitar el archivo o bloque elegido
sc-stage-all = Preparar todo
sc-commit = Hacer commit
sc-amend = Corregir el último commit (dos veces: revisar y confirmar)
sc-discard = Descartar cambios del archivo o bloque (pide confirmación)
sc-switch-branch = Cambiar de rama
sc-new-branch = Crear rama
shortcuts-conflicts = Conflictos
sc-fetch = Traer (fetch)
sc-pull = Bajar (pull)
sc-push = Subir (push)
sc-stash = Guardar stash
sc-conflict-move = Conflicto anterior / siguiente
sc-use-mine = Usar lo mío
sc-use-theirs = Usar lo de ellos
sc-use-both = Usar ambos
tag-push = Subir la etiqueta

## Sincronizar (traer, bajar, subir)
fetch-tip = Traer commits y ramas nuevas del remoto (no cambia nada tuyo)
pull-tip = Bajar a esta rama los commits nuevos de su remoto
push-tip = Subir al remoto tus commits nuevos de esta rama
toolbar-new-branch = Nueva rama
toolbar-new-branch-tip = Crear una rama desde el commit elegido o, si no hay ninguno, desde el actual
toolbar-stash = Stash
toolbar-stash-tip = Guardar aparte tus cambios sin commit en un stash
toolbar-pop = Pop
toolbar-pop-tip = Aplicar y borrar el último stash: { $message }
toolbar-pop-none = No hay stashes para recuperar
fetch-all-tip = Traer lo nuevo del remoto en todos los repositorios (fetch)
busy-fetch = Trayendo…
busy-pull = Bajando…
busy-push = Subiendo…
busy-merge = Mezclando…
busy-rebase = Haciendo rebase…
busy-continue = Terminando…
busy-abort = Cancelando…
fetch-nothing = No había nada nuevo en el remoto.
fetch-done = { $count ->
    [one] Traído: 1 rama o etiqueta nueva o movida
   *[other] Traído: { $count } ramas o etiquetas nuevas o movidas
}{ $removed ->
    [0] .
    [one] , y se quitó 1 rama que ya no existe en el remoto.
   *[other] , y se quitaron { $removed } ramas que ya no existen en el remoto.
}
fetch-row-waiting = Esperando para traer…
fetch-row-nothing = Traído: nada nuevo
fetch-row-done = { $count ->
    [one] Traído: 1 rama o etiqueta nueva o movida
   *[other] Traído: { $count } ramas o etiquetas nuevas o movidas
}
fetch-row-no-remote = No tiene remoto
fetch-row-auth = No se pudo entrar al servidor
fetch-row-network = No se pudo llegar al servidor
fetch-row-not-found = No se encontró el repositorio remoto
fetch-row-failed = No se pudo traer
pull-up-to-date = Ya estabas al día con el remoto.
pull-done = { $count ->
    [one] Se bajó 1 commit de { $from }.
   *[other] Se bajaron { $count } commits de { $from }.
}
pull-diverged-title = Los dos lados tienen commits nuevos
pull-diverged-body = Tu rama y el remoto tienen commits que el otro no tiene, y tu configuración de git no dice cómo juntarlos. Merge conserva las dos historias con un commit de merge; rebase rehace tus commits encima de los del remoto. Si no estás seguro, elige merge. (Para decidirlo de una vez: git config --global pull.rebase false, o true.)
pull-merge = Merge
pull-rebase = Rebase
push-nothing = Nada que subir: { $target } ya tiene todos tus commits.
push-done = { $count ->
    [0] Subido a { $target }.
    [one] Se subió 1 commit a { $target }.
   *[other] Se subieron { $count } commits a { $target }.
}
push-tags-done = Etiquetas subidas a { $remote }.
push-tag-done = Etiqueta { $name } subida a { $remote }.
push-rejected-title = El remoto tiene commits que tú no tienes
push-rejected-body = Alguien subió cambios a esta rama desde tu último pull, así que el remoto rechazó tus commits (Rumbo nunca sobrescribe el remoto). Baja esos cambios primero y vuelve a subir.
pull-first = Bajar ahora
publish = Publicar
publish-title = ¿Publicar { $branch } en { $remote }?
publish-body = { $branch } todavía no existe en { $remote }. Se creará allí { $count ->
    [0] en tu commit actual
    [one] con tu commit nuevo
   *[other] con tus { $count } commits nuevos
}, y quedará conectada para los próximos push y pull.

## Merge y rebase
merge = Mezclar
rebase = Hacer rebase
branch-merge-into = Mezclar en { $current }
branch-rebase-onto = Rebase de { $current } sobre esta
branch-compare = Comparar con la actual
branch-compare-other = Comparar con otra rama…
merge-title = ¿Mezclar { $name } en { $current }?
merge-body = Los commits de { $name } que { $current } no tiene entran en { $current }. Si los dos cambiaron las mismas líneas, Rumbo te muestra los conflictos para que elijas qué queda, y puedes cancelar el merge hasta terminarlo.
rebase-title = ¿Rebase de { $current } sobre { $name }?
rebase-body = Tus commits de { $current } que { $name } no tiene se rehacen, uno por uno, encima de { $name }. Quedan con ids nuevos: si ya los subiste, mejor usa merge. Si hay conflictos los resuelves commit por commit, y puedes cancelar el rebase hasta terminarlo.
merge-done = Se mezcló { $name } en { $current }.
merge-up-to-date = { $current } ya tenía todo lo de { $name }.
rebase-done = { $current } ahora está encima de { $name }.
rebase-up-to-date = { $current } ya estaba encima de { $name }.
error-title-fetch = No se pudo traer
error-title-pull = No se pudo bajar
error-title-push = No se pudo subir
error-title-merge = No se pudo mezclar
error-title-rebase = No se pudo hacer el rebase
error-title-continue = No se pudo terminar
error-title-abort = No se pudo cancelar
error-title-conflict = No se pudo guardar la resolución
error-title-stash = No se pudo completar la operación con el stash
stopped-with-conflicts = { $count ->
    [one] Se detuvo con conflictos en 1 archivo. Elige qué queda.
   *[other] Se detuvo con conflictos en { $count } archivos. Elige qué queda.
}

## Conflictos
banner-merge = Merge en curso: mezclando { $name }
banner-merge-remote = Pull en curso: mezclando { $name } del remoto
conflict-remote-branch = { $name } (remoto)
banner-rebase = Rebase en curso: { $name }
banner-cherry-pick = Cherry-pick en curso
banner-revert = Revert en curso
banner-stash = Conflictos al aplicar un stash
banner-conflicts = { $count ->
    [one] 1 archivo con conflictos
   *[other] { $count } archivos con conflictos
}
banner-ready-merge = No quedan conflictos: termina el merge para crear su commit.
banner-ready-rebase = No quedan conflictos: sigue con el rebase.
banner-ready-cherry-pick = No quedan conflictos: sigue con el cherry-pick.
banner-ready-revert = No quedan conflictos: sigue con el revert.
banner-ready-stash = No quedan conflictos.
banner-resolve = Resolver conflictos
continue-merge = Terminar el merge
continue-rebase = Seguir con el rebase
continue-cherry-pick = Seguir con el cherry-pick
continue-revert = Seguir con el revert
continue-stash = Listo
abort-merge = Cancelar el merge
abort-rebase = Cancelar el rebase
abort-cherry-pick = Cancelar el cherry-pick
abort-revert = Cancelar el revert
abort-stash = Deshacer los cambios del stash
abort-merge-title = ¿Cancelar el merge?
abort-merge-body = Todo vuelve a como estaba antes de empezar el merge. Se pierden los conflictos que ya resolviste.
abort-rebase-title = ¿Cancelar el rebase?
abort-rebase-body = Tu rama vuelve a como estaba antes de empezar el rebase. Se pierden los conflictos que ya resolviste.
abort-cherry-pick-title = ¿Cancelar el cherry-pick?
abort-cherry-pick-body = Todo vuelve a como estaba antes de empezar el cherry-pick.
abort-revert-title = ¿Cancelar el revert?
abort-revert-body = Todo vuelve a como estaba antes de empezar el revert.
abort-stash-title = ¿Deshacer los cambios del stash?
abort-stash-body = Los archivos del stash vuelven al último commit y se pierde lo que resolviste. El stash sigue guardado, así que puedes aplicarlo otra vez.
finished-merge = Merge terminado.
finished-rebase = Rebase terminado.
finished-cherry-pick = Cherry-pick terminado.
finished-revert = Revert terminado.
finished-stash = Conflictos resueltos.
aborted-merge = Merge cancelado: todo está como antes.
aborted-rebase = Rebase cancelado: tu rama está como antes.
aborted-cherry-pick = Cherry-pick cancelado.
aborted-revert = Revert cancelado.
aborted-stash = Se deshicieron los cambios del stash; el stash sigue guardado.
conflicts-title = Conflictos
conflicts-files-left = { $count ->
    [one] Queda 1 archivo con conflictos
   *[other] Quedan { $count } archivos con conflictos
}
conflicts-none-left = No quedan conflictos
conflict-pick-file = Elige un archivo con conflictos.
conflict-block = Conflicto { $n } de { $total }
conflict-pending-blocks = { $count ->
    [0] Los { $total } están resueltos
    [one] Queda 1 de { $total } en este archivo
   *[other] Quedan { $count } de { $total } en este archivo
}
conflict-mine = Lo mío
conflict-theirs = Lo de ellos
conflict-use-mine = Usar lo mío
conflict-use-theirs = Usar lo de ellos
conflict-use-both = Usar ambos
conflict-edit = Editar a mano
conflict-edit-file = Editar el archivo entero
conflict-whole-mine = Usar mi versión completa
conflict-whole-theirs = Usar la versión de ellos
conflict-mark-resolved = Marcar como resuelto
conflict-resolved = Resuelto
conflict-undo = Deshacer
conflict-side-empty = (nada)
conflict-your-commit = tu commit
conflict-onto = la rama de abajo
conflict-folder = tu carpeta
conflict-stash = el stash
conflict-no-markers = Este archivo no tiene marcas de conflicto: puede ser binario, no estar en UTF-8, o uno de los lados lo borró. Quédate con la versión de un lado, o edítalo fuera de Rumbo y márcalo como resuelto.
conflict-changed = El archivo cambió fuera de Rumbo, así que no se escribió nada. Aquí está como quedó: vuelve a elegir.
conflict-file-resolved = { $name } resuelto.
conflict-edit-block-title = Editar el conflicto { $n }
conflict-edit-file-title = Editar { $name }
conflict-edit-block-hint = Escribe cómo debe quedar esta parte. Abajo están los dos lados para partir.
conflict-edit-file-hint = Quita las marcas <<<<<<<, ======= y >>>>>>> al terminar; cuando no quede ninguna, el archivo cuenta como resuelto.
conflict-keys = { $move } moverse · { $pick } mío, de ellos, ambos
save = Guardar

## Stash
stash-empty = No hay stashes guardados.
stash-save-title = Guardar cambios en un stash
stash-save-context = Tus cambios sin guardar se apartan y la carpeta vuelve al último commit. Aplica el stash más tarde para recuperarlos.
stash-message = Mensaje (opcional)
stash-untracked = Incluir archivos nuevos
stash-save = Guardar en stash
stash-saved = Cambios guardados en un stash.
stash-nothing = No hay cambios para guardar.
stash-apply = Aplicar
stash-pop = Aplicar y borrar
stash-view = Ver cambios
stash-drop = Borrar…
stash-drop-title = ¿Borrar el stash «{ $name }»?
stash-drop-body = Sus cambios se pierden para siempre.
stash-applied = Stash aplicado; sigue guardado.
stash-popped = Stash aplicado y borrado.
stash-dropped = Stash borrado.

## Comparar y historial de un archivo
compare-title = Comparar ramas
compare-pick = Elige una rama
compare-pick-both = Elige dos ramas para comparar.
compare-swap = Invertir
compare-summary = { $a } tiene { $ahead } commits que { $b } no tiene; { $b } tiene { $behind } que { $a } no tiene.
compare-only = Solo en { $name } · { $count }
compare-none = Ninguno.
compare-files = Archivos distintos · { $count }
compare-same-files = Los archivos son iguales.
file-history = Historial del archivo
history-title = Historial de { $name }
history-count = { $count ->
    [one] 1 commit lo cambió
   *[other] { $count } commits lo cambiaron
}
history-empty = Ningún commit cambió este archivo todavía.

## Pull requests (GitHub con gh, GitLab con glab)
action-show-prs = Ver pull requests
action-create-pr = Crear pull request…
pr-filter-open = Abiertos
pr-other-account = GitHub CLI está usando la cuenta { $login }. Si este repositorio es de otra de tus cuentas, cámbiate a ella:
pr-switch-account = Usar { $login }
pr-switch-title = ¿Cambiar GitHub CLI a { $login }?
pr-switch-body = GitHub CLI (gh) usará esta cuenta desde ahora, en Rumbo y en todo lo demás (terminales, otras apps). Puedes volver de la misma forma, o con "gh auth switch".
pr-switch-ok = Cambiar de cuenta
pr-switch-failed = No se pudo cambiar de cuenta
pr-filter-mine = Míos
pr-refresh = Actualizar pull requests
pr-none-open = No hay pull requests abiertos.
pr-none-mine = No tienes pull requests abiertos.
prs-no-remote = Este repositorio no tiene remoto, así que no tiene pull requests.
prs-not-forge = El remoto ({ $host }) no está en GitHub ni en GitLab. Los pull requests funcionan solo con GitHub y GitLab.
prs-not-installed = Para ver los pull requests de { $forge }, instala { $tool } ({ $url }) e inicia sesión una vez en una terminal:
prs-not-logged-in = { $tool } está instalado pero sin sesión en { $host }. Ejecuta esto una vez en una terminal y luego actualiza:
pr-state-open = Abierto
pr-state-draft = Borrador
pr-state-closed = Cerrado
pr-state-merged = Mezclado
pr-checks-passing = Pruebas correctas
pr-checks-failing = Pruebas fallidas
pr-checks-cancelled = Pruebas canceladas
pr-checks-pending = Pruebas en curso
pr-review-approved = Aprobado
pr-review-changes = Piden cambios
pr-review-required = Falta revisión
pr-approvals = { $count ->
    [one] 1 aprobación
   *[other] { $count } aprobaciones
}
pr-opened-by = Abierto por { $author } { $when }
pr-open-browser = Abrir en el navegador
pr-checkout = Cambiar a esta rama
pr-checkout-tip = Cambiar a { $branch } aquí, igual que al cambiar de rama
pr-tab-commits = Commits ({ $count })
pr-tab-files = Archivos ({ $count })
pr-no-description = Sin descripción.
pr-no-commits = Sin commits.
pr-no-files = Sin archivos cambiados.
pr-commits-hint = Haz clic en un commit para encontrarlo en el grafo (si ya lo trajiste).
pr-tab-talk = Conversación ({ $count })
pr-tab-checks = Pruebas ({ $count })
pr-comment = Comentar
pr-comment-placeholder = Escribe un comentario (Markdown)
pr-approve = Aprobar
pr-ask-changes = Pedir cambios
pr-ask-changes-tip = Escribe antes qué debería cambiar
pr-own = Es tuyo: solo otra persona puede aprobarlo.
pr-said-approved = Aprobó
pr-said-changes = Pidió cambios
pr-said-reviewed = Revisó
pr-conflicts = Tiene conflictos
pr-no-checks = Sin pruebas automáticas.
pr-check-ok = Pasó
pr-check-failed = Falló
pr-check-cancelled = Cancelada
pr-check-skipped = Omitida
pr-check-running = En curso
pr-retry = Reintentar
pr-rerun = Repetir las que no pasaron
pr-more = Más
pr-merge = Mezclar
pr-ready = Listo para revisar
pr-to-draft = Pasar a borrador
pr-edit = Editar título y descripción
pr-edit-title = Editar #{ $number }
pr-edit-save = Guardar
pr-close = Cerrar sin mezclar
pr-close-title = ¿Cerrar #{ $number } sin mezclar?
pr-close-body = Sus cambios no entrarán. La rama se queda y puedes volver a abrirlo.
pr-reopen = Volver a abrir
pr-delete-branch = Eliminar rama
pr-delete-branch-title = ¿Eliminar { $branch }?
pr-delete-branch-body = Se elimina en el remoto y en este equipo. Sus commits ya están en la rama base. Los pull requests que van hacia ella se redirigen antes a la rama base.
pr-delete-branch-unmerged = Se elimina solo en el remoto. Sus cambios nunca se mezclaron: si tienes la rama en este equipo, se queda.
pr-merge-title = Mezclar #{ $number }
pr-merge-about = Los cambios de { $head } entran en { $base } para todos.
pr-merge-conflicts = Tiene conflictos con { $base }. Cámbiate a su rama, mezcla { $base } en ella, resuélvelos y sube.
pr-merge-blocked = Falta cumplir una regla de { $base }, como una revisión o una prueba: puede que lo rechace.
pr-merge-behind = { $base } tiene commits más nuevos: puede que pida actualizar la rama antes.
pr-merge-checks-failing = Hay pruebas que fallaron.
pr-merge-checks-cancelled = Hay pruebas que se cancelaron antes de terminar.
pr-merge-checks-pending = Hay pruebas que siguen en curso.
pr-merge-commit = Conservar todos los commits, unidos por un commit de mezcla
pr-merge-squash = Juntarlos en un solo commit
pr-merge-rebase = Copiar los commits sobre la base, sin commit de mezcla
pr-merge-delete = Después eliminar { $branch }, en el remoto y aquí
pr-merge-above = Encima de este: { $list }. Antes de eliminar la rama, Rumbo hace que vayan a { $base }.
pr-merge-above-copied = Con esta forma, { $list } puede mostrar cambios repetidos o conflictos. Conservar todos los commits lo evita.
pr-merged = #{ $number } ya está en { $base }
pr-queued = #{ $number } se mezclará en { $base } cuando le toque
pr-moved = Redirigidos a la rama base: { $list }
pr-branch-deleted = Rama eliminada
pr-branch-deleted-remote = Rama eliminada en el remoto. La de este equipo se queda: puede tener commits propios o estar en uso.
pr-branch-not-deleted = No se eliminó la rama
pr-branch-not-ours = No se eliminó la rama: es una rama principal o es de otra copia del repositorio.
pr-branch-moved = No se eliminó la rama: tiene commits más nuevos.
pr-branch-needed = No se eliminó la rama: { $list } va hacia ella.
pr-done-comment = Comentario enviado a #{ $number }
pr-done-approve = Aprobaste #{ $number }
pr-done-changes = Pediste cambios en #{ $number }
pr-done-close = #{ $number } cerrado
pr-done-reopen = #{ $number } abierto otra vez
pr-done-ready = #{ $number } está listo para revisar
pr-done-draft = #{ $number } ahora es un borrador
pr-done-edit = #{ $number } actualizado
pr-done-rerun = Las pruebas se están repitiendo
pr-action-failed = No se pudo hacer en #{ $number }
busy-pr = Trabajando en el pull request…
forge-own-pr = No puedes aprobar ni pedir cambios en tu propio pull request.
forge-not-mergeable = No se puede mezclar así como está: puede tener conflictos, ser un borrador, o faltarle una revisión o una prueba.
forge-head-changed = Su rama recibió commits nuevos desde que lo abriste. Revísalos y vuelve a intentarlo.
busy-checkout = Cambiando de rama…
busy-create-pr = Creando…
pr-checked-out = Ahora estás en { $branch }
pr-checked-out-carry = Ahora estás en { $branch } (tus cambios sin guardar vinieron contigo)
error-title-pr-checkout = No se pudo cambiar a #{ $number }
pr-create-title = Crear pull request
mr-create-title = Crear merge request
pr-publish-first-title = ¿Publicar la rama primero?
pr-publish-first-body = { $branch } todavía no está en { $remote }. Un pull request necesita la rama allí, así que primero se publicará.
pr-publish-and-continue = Publicar y seguir
pr-push-first-title = ¿Subir tus commits primero?
pr-push-first-body = { $count ->
    [one] 1 commit todavía no está
   *[other] { $count } commits todavía no están
} en { $target }, así que el pull request no { $count ->
    [one] lo incluiría
   *[other] los incluiría
}.
pr-push-and-continue = Subir y seguir
pr-continue-without-push = Seguir sin subir
pr-form-from = Desde
pr-form-title = Título
pr-form-title-placeholder = Qué hace este cambio
pr-form-body = Descripción
pr-form-body-placeholder = Por qué, qué cambió, cómo probarlo (Markdown)
pr-form-draft = Crear como borrador
pr-form-note = Va hacia { $base }. Revisores, etiquetas y lo demás se pueden poner en la web.
pr-form-create = Crear
pr-form-title-empty = Escribe un título.
pr-form-same-branch = Elige una rama base distinta de la actual.
pr-created = Pull request #{ $number } creado
mr-created = Merge request !{ $number } creado
pr-created-no-number = Pull request creado
mr-created-no-number = Merge request creado
pr-create-failed = No se pudo crear el pull request
mr-create-failed = No se pudo crear el merge request
forge-not-installed = { $tool } no está instalado. Descárgalo de { $url } e inicia sesión una vez en una terminal.
forge-not-logged-in = { $tool } no tiene sesión iniciada, o se venció. Ejecuta esto en una terminal y vuelve a intentarlo:
forge-network = No se pudo conectar con { $forge }. Revisa tu conexión a internet y vuelve a intentarlo.
forge-no-permission = Tu cuenta no tiene permiso para hacer esto en este repositorio.
forge-not-found = No se encontró. Puede que lo hayan borrado o que tu cuenta no pueda verlo.
forge-already-exists = Ya existe un pull request para esta rama.
forge-not-pushed = La rama no está en el remoto, o no tiene nada nuevo respecto a la rama base.
forge-unknown = { $tool } no pudo hacerlo. Su propio mensaje está abajo.
pr-open-existing = Abrir el que ya existe
show-raw-tool = Ver el mensaje original de la herramienta
hide-raw-tool = Ocultar el mensaje original

## Columna de ramas y arrastrar y soltar
label-tag = Etiqueta
label-current = Rama actual
label-local = En este computador
label-remote = En { $remote } · { $host }
label-remote-only = Solo en el remoto
remote-local-folder = carpeta local
dnd-merge = Mezclar { $name } en { $target }
dnd-merge-switch = Cambiar a { $target } y mezclar { $name } ahí
dnd-rebase = Rebase de { $name } sobre { $target }
dnd-rebase-switch = Cambiar a { $name } y hacer rebase sobre { $target }
dnd-compare = Comparar { $name } con { $target }
dnd-create-pr = Crear pull request de { $name }
dnd-pr-switch-body = Para crear el pull request, Rumbo primero cambia a { $name } (tus cambios sin guardar viajan contigo si no chocan). Después revisa si la rama está en el remoto.
dnd-switch-and-continue = Cambiar y seguir
switch-first = Rumbo primero cambia a { $name }; si tus cambios sin guardar chocan con esa rama, no cambia y te avisa.

## Diferencias grandes y edición
diff-changes-only = Solo cambios
diff-whole-file = Archivo completo
diff-expand = Agrandar diferencias
diff-shrink = Volver al tamaño normal
diff-open-file = Abrir este archivo en grande
edit-block = Editar este bloque
edit-block-title = Editando el bloque { $number } · líneas { $from }–{ $to }
edit-block-hint = Cambia el bloque como quieras y guarda. Lo que quede reemplaza esas líneas del archivo.
edit-cancel = Cancelar edición
edit-save = Guardar
edit-save-tip = Guardar el archivo ({ $keys })
edit-unsaved = Sin guardar
edit-saved = Guardado { $file }
edit-save-failed = No se pudo guardar
edit-binary = Este archivo no es texto: no se puede editar aquí.
edit-not-utf8 = Este archivo no está en UTF-8: Rumbo no lo edita para no cambiar su codificación.
edit-too-large = El archivo es muy grande para editarlo aquí ({ $size } MB).
edit-missing = El archivo ya no está en la carpeta.
edit-changed = El archivo cambió desde que lo abriste: el bloque ya no está igual. Vuelve a abrirlo e inténtalo otra vez.
edit-io = No se pudo leer o escribir el archivo: { $error }
unsaved-title = Tienes cambios sin guardar en { $file }
unsaved-body = Si sigues sin guardar, se pierden. ¿Qué hago?
unsaved-discard = Descartar
unsaved-save = Guardar
unsaved-close-body = Cerrar la pestaña descarta lo que no guardaste.
unsaved-close = Cerrar igual
unsaved-quit-body = Cerrar Rumbo descarta lo que no guardaste.
edit-conflict-title = { $file } cambió en el disco
edit-conflict-body = Otro programa lo modificó mientras lo editabas. ¿Con qué versión te quedas?
edit-conflict-reload = Usar la del disco
edit-conflict-overwrite = Guardar la mía
sc-expand-diff = Agrandar o achicar las diferencias
sc-save = Guardar el archivo que editas
action-expand-diff = Agrandar diferencias
action-save = Guardar archivo

# Clonar y crear repositorios
clone-title = Clonar un repositorio
clone-ok = Clonar
clone-busy = Clonando…
clone-url = Dirección del repositorio
clone-url-placeholder = https://github.com/usuario/proyecto.git o git@…
clone-url-empty = Escribe la dirección del repositorio que quieres clonar.
clone-starting = Conectando…
clone-not-found = No se encontró el repositorio en esa dirección, o no tienes acceso. Revisa que esté bien escrita.
create-title = Crear un repositorio
create-ok = Crear
create-busy = Creando…
repo-parent = Guardar en
repo-parent-change = Cambiar…
repo-name = Nombre de la carpeta
repo-name-placeholder = mi-proyecto
repo-name-missing = Escribe el nombre de la carpeta.
repo-will-be = Quedará en { $path }
repo-name-invalid = «{ $name }» no sirve como nombre de carpeta. Evita / \ : * ? " < > | y los espacios o puntos al final.
repo-parent-missing = La carpeta elegida ya no existe. Elige otra con «Cambiar…».
repo-folder-not-empty = Ya hay una carpeta «{ $name }» con archivos. Elige otro nombre o una carpeta vacía.
repo-already-repo = «{ $name }» ya es un repositorio. Ábrelo con «Abrir…».
action-clone = Clonar un repositorio
action-create-repo = Crear un repositorio
action-github-add = Agregar cuenta de GitHub
action-github-accounts = Administrar cuentas de GitHub
sc-clone = Clonar un repositorio
sc-create = Crear un repositorio

# Acerca de
about-title = Acerca de Rumbo
about-version = Versión { $version }
about-license = Código abierto, licencia MIT. Sin cuentas, sin IA, sin telemetría.
about-code = Ver el código
about-notices = Licencias de terceros
action-about = Acerca de Rumbo

# Conectar con GitHub
clone-from-github = Desde GitHub
clone-from-address = Desde una dirección
gh-pick-one = Elige un repositorio de la lista.
gh-connect-why = Conéctate con GitHub para ver tus repositorios y los de tus organizaciones, y clonarlos con un clic.
gh-connect = Conectar con GitHub
gh-connect-gh-tip = Usa GitHub CLI (gh): la sesión queda en gh y Rumbo no guarda nada.
gh-connect-browser-tip = Inicia sesión en GitHub desde el navegador.
gh-no-gh = Necesita GitHub CLI (gh) instalado. Instálalo desde cli.github.com o usa un token.
gh-token-placeholder = ghp_… o github_pat_…
gh-token-use = Conectar
gh-token-note = Se guarda solo en el almacén seguro del sistema.
gh-token-create = Crear un token
gh-waiting-steps = Ya copiamos este código y abrimos GitHub en tu navegador. Pégalo ahí y autoriza:
gh-open-github = Abrir GitHub
gh-waiting = Esperando que autorices en el navegador…
gh-via-gh = con gh
gh-via-token = con token
gh-disconnect = Desconectar
gh-filter = Filtrar repositorios
gh-no-repos = No hay repositorios aquí.
gh-no-match = Ningún repositorio coincide con el filtro.
gh-archived = archivado
gh-error-unauthorized = GitHub ya no acepta esa conexión (el token se revocó o venció). Conéctate de nuevo.
gh-error-network = No se pudo llegar a GitHub. Revisa tu conexión a internet.
gh-error-denied = No se autorizó la conexión, o el código venció. Inténtalo de nuevo.
gh-error-store = No se pudo usar el almacén seguro del sistema: { $error }
gh-error-token-invalid = GitHub no aceptó ese token. Revisa que esté completo y que no haya vencido.
gh-login-again = Iniciar sesión de nuevo
gh-login-again-tip = Vuelve a iniciar sesión en GitHub desde el navegador (por ejemplo, con otra cuenta o para dar acceso a más organizaciones).
gh-login = Iniciar sesión con GitHub
gh-limited = Tu sesión de GitHub CLI usa un token con acceso limitado (fine-grained): solo ve la cuenta y los repositorios que elegiste al crearlo, por eso pueden faltar organizaciones. Inicia sesión desde el navegador para ver todo. Si una organización aparece con «Request» al autorizar, pide acceso o apruébalo si eres admin.
gh-add-account = Agregar cuenta
gh-add-title = Agregar una cuenta de GitHub
gh-add-why = Conecta otra cuenta de GitHub (por ejemplo, la del trabajo) para ver también sus repositorios.
gh-add-gh-tip = Inicia sesión con otra cuenta en GitHub CLI (gh). Después gh la usa como su cuenta activa.
gh-back = Volver
gh-remove = Quitar
gh-remove-tip = Esta cuenta es de GitHub CLI (gh)
gh-remove-gh = Esta cuenta es de GitHub CLI (gh), así que se quita allí: ejecuta "gh auth logout --hostname github.com --user { $login }" en una terminal.
gh-disconnect-tip = Olvidar el token de esta cuenta (solo esta; las demás siguen)

## Menú de Rumbo y configuración
menu-settings = Configuración
menu-accounts = Cuentas
settings-title = Configuración
settings-theme = Tema
settings-theme-system = Sistema
settings-theme-light = Claro
settings-theme-dark = Oscuro
settings-ron = Temas RON
settings-ron-style = Vidrio
settings-ron-about = La ventana deja ver, desenfocado, lo que hay detrás.
settings-ron-glass = Glass
settings-ron-dark-glass = Dark Glass
settings-ron-opacity = Opacidad
settings-ron-opacity-about = Más baja deja ver más de lo que hay detrás; más alta hace la ventana más sólida.
settings-ron-text = Priorizar los textos
settings-ron-text-about = No baja de la opacidad que los textos necesitan para leerse bien y deja sólidas las tarjetas, el código y el mensaje del commit. Apágalo para que también sean de vidrio.
settings-language = Idioma
app-page-tip = Cuentas, configuración y acerca de Rumbo
app-page-back-tip = Volver a tus repositorios (Esc)
accounts-why = Rumbo las usa para listar tus repositorios, traer y subir cambios, y mostrar las fotos de los autores. Todas tus cuentas están disponibles; la predeterminada sale primero al clonar o crear un repositorio.
accounts-in-use = Predeterminada
accounts-use = Hacer predeterminada
accounts-use-tip = Saldrá elegida primero al clonar o crear un repositorio. Las demás siguen disponibles

## Jira y tareas
jira-connect-why = Conecta tu sitio de Jira Cloud para ver tus tarjetas y crear ramas desde ellas.
jira-site = Sitio
jira-site-placeholder = miempresa.atlassian.net
jira-email = Correo de tu cuenta de Atlassian
jira-email-placeholder = tu@empresa.com
jira-token = Token de API
jira-token-placeholder = Pega el token
jira-token-note = Se guarda solo en el almacén seguro del sistema.
jira-connect = Conectar con Jira
jira-open-site = Abrir Jira
jira-disconnect-tip = Olvidar el token de este sitio (Jira lo mantiene hasta que lo revoques allí)
jira-error-unauthorized = Jira no aceptó ese correo y token. Revisa que el token esté completo y sea de ese correo.
jira-error-network = No se pudo llegar a Jira. Revisa tu conexión a internet.
jira-error-site = Ese sitio no existe. Revisa su nombre (lo que va antes de .atlassian.net).
jira-error-site-format = Escribe el sitio como aparece en tu navegador, por ejemplo miempresa.atlassian.net.
jira-error-missing = Completa el correo y el token.
jira-error-other = No se pudo usar Jira en este momento. Inténtalo de nuevo en un rato.
settings-tasks = Ramas desde tareas
settings-branch-format-hint = Usa { $key } para la clave de la tarjeta y { $title } para su título.
settings-branch-example-title = Arreglar el inicio de sesión

# Start screen cards, clone and create on GitHub.
gh-error-name-taken = Ya hay un repositorio con ese nombre en esa cuenta u organización de GitHub. Elige otro nombre.
gh-way-gh = Con GitHub en el navegador
gh-way-gh-why = Rumbo te muestra un código: lo copias, lo pegas en github.com y autorizas. La sesión queda en GitHub CLI (gh), que también sirve para los pull requests; Rumbo no guarda nada.
gh-way-gh-go = Iniciar sesión en el navegador
gh-way-browser = En el navegador, sin gh
gh-way-browser-why = Autorizas a Rumbo en github.com, sin gh. El acceso se guarda solo en el almacén seguro del sistema.
gh-way-browser-off = No está disponible en esta versión de Rumbo. Usa gh o un token.
gh-way-browser-go = Iniciar sesión sin gh
gh-way-token = Con un token personal
gh-owner-mine = Míos
gh-owner-shared = Compartidos conmigo
gh-no-orgs = Ninguna
gh-side-accounts = Cuentas
gh-side-repos = Repositorios
gh-side-orgs = Organizaciones
create-only-here = Solo en este equipo
create-on-github = También en GitHub
create-github-none = No hay ninguna cuenta de GitHub conectada. Conecta una para crear el repositorio también allí.
create-owner = Dueño en GitHub
create-owner-personal = { $login } (personal)
create-visibility = Visibilidad
create-private = Privado
create-public = Público
create-description = Descripción (opcional)
create-description-placeholder = Para qué es este repositorio
create-local-failed = Se creó { $repo } en GitHub, pero no se pudo crear la carpeta aquí: { $error } Puedes clonarlo desde «Clonar».
gh-already-gh = { $login } ya estaba conectada con GitHub CLI (gh), así que Rumbo sigue usando esa sesión y no guardó otra.
gh-waiting-code = Pidiendo un código a GitHub…
gh-copy-code = Copiar código
settings-theme-about = «Sistema» sigue el modo claro u oscuro de tu equipo.
settings-language-about = El idioma de Rumbo. Cambia al instante.
settings-tasks-about = Cuando creas una rama desde una tarjeta de Jira, Rumbo le pone el nombre con este formato. Elige uno; no hace falta escribir nada.
settings-branch-key-title = Clave y título
settings-branch-key = Solo la clave
settings-branch-custom = Personalizado
jira-section = Jira

# Rewriting history: reset and squash.

reset-hard = Descartar todo
reset-hard-title = ¿Descartar todo?
reset-hard-body = Se pierden los cambios de esos commits y todos los cambios sin guardar de la carpeta. No se puede deshacer desde Rumbo.
reset-done = La rama ahora está en { $commit }.
reset-already-here = La rama ya está en este commit.
rewrite-published = Ojo: { $count ->
        [one] 1 de estos commits ya está
       *[other] { $count } de estos commits ya están
    } en el remoto. Después, subir la rama será rechazado porque habría que forzar la subida, y Rumbo nunca la fuerza. Hazlo solo si esos commits no se han compartido.
error-title-reset = No se pudo mover la rama
squash-title = Juntar { $count } commits en uno
squash-message = Mensaje del commit nuevo (son los mensajes de los { $count } commits; edítalo como quieras)
squash-ok = Juntar
squash-done = Commits juntados en uno.
squash-staged = Tienes cambios preparados: quedarían dentro del commit juntado. Haz commit de ellos o quítalos de preparados primero.
error-title-squash = No se pudieron juntar los commits
stash-waiting = { $count ->
    [one] Hay 1 cambio guardado en el stash.
   *[other] Hay { $count } cambios guardados en el stash.
}
reset-menu = Reset de { $branch } a este commit
reset-soft-menu = Soft: mantener los cambios preparados
reset-mixed-menu = Mixed: mantener los cambios sin preparar
reset-hard-menu = Hard: descartar todos los cambios…
reset-confirm-title = ¿Mover la rama?
reset-confirm = Mover
squash-marked = Juntar { $count } commits (squash)…
squash-hint = Juntar commits: márcalos con Ctrl o Shift + clic
squash-not-in-a-row = Los commits marcados tienen que ir seguidos, sin otros commits entre medio.
squash-body = Los { $count } commits marcados de { $branch } quedarán como uno solo, con los mismos cambios. Los commits de después se vuelven a poner encima, sin cambios, y tus cambios sin guardar no se tocan.
squash-only-one = Marca al menos dos commits seguidos para juntarlos.
squash-first = Uno de los commits marcados es el primero del repositorio: no se puede juntar desde ahí.
squash-not-on-branch = Los commits marcados tienen que estar en la rama actual. Cámbiate a su rama para juntarlos.
squash-merges = Hay una mezcla (merge) entre los commits marcados o después de ellos. Por ahora solo se puede juntar en una historia sin mezclas.

## Tareas y tablero
section-tasks = Tareas
tasks-refresh = Volver a leer mis tarjetas
tasks-none = No tienes tarjetas pendientes en Jira.
task-branch = Crear una rama para esta tarjeta
task-branch-in = Crear una rama en { $repo }
task-open = Abrir en Jira
task-of-branch = La tarjeta de esta rama: abre el tablero
task-offer-title = ¿Mover { $key }?
task-offer-body = La rama está lista. La tarjeta está en «{ $status }» en Jira; elige a dónde moverla, o cancela para dejarla ahí.
board = Tablero
board-tip = Tablero de Jira
board-reload = Actualizar
board-none = Los proyectos de Jira elegidos no tienen tableros que puedas ver.
board-more = Este tablero tiene más tarjetas de las que Rumbo muestra. Míralas todas en Jira.
board-move-to = Mover a { $column }
board-moved = { $key } ahora está en { $column }.
board-move-not-allowed = Jira no permite mover { $key } a { $column } desde donde está.
action-show-tasks = Ver mis tareas
action-board = Abrir el tablero de Jira
sc-board = Tablero de Jira
task-new = Nueva tarjeta
task-new-with-branch = Nueva tarjeta y su rama
task-new-add = Añadir
task-new-remove = Quitar
task-new-unsaved = Se perderá lo que escribiste en la tarjeta. Cancela otra vez para descartarlo.
task-new-missed = { $key } se creó, pero faltó añadir:
    { $list }
task-title = Qué hay que hacer
task-title-empty = Escribe un título para la tarjeta.
task-create = Crear
task-creating = Creando la tarjeta en Jira…
task-created = Se creó { $key } en Jira.
task-loading = Cargando…
task-mine = Asignármela
task-also-branch = Crear también su rama en { $repo }
task-in-column = Irá a la columna «{ $column }».
task-no-projects = No puedes crear tarjetas en ningún proyecto de este sitio de Jira.
branch-with-task = Crear también una tarjeta de Jira para esta rama…
jira-add = Conectar otra cuenta de Jira
jira-links = Qué Jira usa cada carpeta
jira-links-about = Cada carpeta muestra solo las tarjetas de los proyectos que elijas para ella. Un mismo Jira puede servir a varias carpetas.
jira-link-title = Jira de { $name }
jira-link-about = Elige la cuenta y uno o varios de sus proyectos. El tablero, las tareas y las ramas de esta carpeta usarán esos.
jira-link-save = Guardar
jira-link-none = Esta cuenta de Jira no tiene proyectos que puedas ver.
jira-link-empty = Elige al menos un proyecto.
jira-link-remove = Dejar de usar Jira en esta carpeta
jira-link-off = Sin Jira
jira-link-choose = Elegir Jira…
jira-link-change = Cambiar…
jira-link-change-tip = Cambiar qué Jira usa esta carpeta
tasks-no-jira = { $name } todavía no tiene un Jira.
task-delete = Eliminar tarjeta…
task-delete-title = ¿Eliminar { $key }?
task-delete-body = «{ $title }» se elimina de Jira para todas las personas y no se puede recuperar.
task-delete-branch = Tiene una rama en este repositorio: { $name }.
task-delete-ok = Eliminar tarjeta
task-delete-only = Solo la tarjeta
task-delete-with-branch = Tarjeta y rama
task-deleted = { $key } se eliminó de Jira.
task-delete-missing = { $key } ya no está en Jira, o no puedes verla.
task-delete-not-allowed = Tu cuenta de Jira no tiene permiso para eliminar { $key }. Quien administra el proyecto puede dártelo.
branch-delete-task = Es la rama de la tarjeta { $key }. Si también eliminas la tarjeta, desaparece de Jira para todas las personas y no se puede recuperar.
branch-delete-only = Solo la rama
branch-delete-with-task = Rama y tarjeta
branch-delete-leaving = Estás en esa rama: Rumbo cambia antes a { $base }.
board-view-columns = Tablero
board-view-list = Lista
task-not-allowed = Jira no te permite hacer esto en esta tarjeta, o ya no existe.
task-file-too-big = El archivo es muy grande: hasta 100 MB, o menos si tu Jira lo limita.
task-unsaved = Tienes cambios sin guardar. Guárdalos, o cierra otra vez para descartarlos.
task-save = Guardar
task-saving = Guardando en Jira…
task-edit = Editar
task-parent = Parte de
task-unassigned = Sin asignar
task-description = Descripción
task-no-description = Sin descripción.
task-description-placeholder = De qué trata esta tarjeta
task-description-help = Puedes usar **negrita**, *cursiva*, listas con - y enlaces.
task-description-rich = Tiene imágenes, menciones, tablas o colores que se perderían al editarla aquí. Edítala en Jira.
task-files = Archivos
task-no-files = Sin archivos.
task-add-file = Añadir archivos
task-subtasks = Subtareas
task-add-subtask = Añadir subtarea
task-subtask-placeholder = Qué hay que hacer
task-no-subtasks = Este proyecto de Jira no tiene subtareas.
task-links = Actividades vinculadas
task-add-link = Vincular actividad
task-link-placeholder = Busca por título o clave
task-link-none = No se encontraron tarjetas.
task-remove-link = Quitar el vínculo (las dos tarjetas siguen)
task-none = Ninguna.
task-day = { $day }/{ $month }/{ $year }
board-list-empty = No hay tarjetas.
board-field-kind = Tipo
board-field-key = Clave
board-field-title = Resumen
board-field-status = Estado
board-field-who = Persona asignada
board-field-due = Vencimiento
board-field-priority = Prioridad
board-field-updated = Actualizado
branch-no-prefix = Sin prefijo
settings-prefixes = Prefijos de rama
settings-prefixes-about = Van antes del nombre, como en fix/PROJ-123. Al crear una rama solo eliges uno; Rumbo parte con el último que usaste.
settings-prefix-placeholder = Otro prefijo, por ejemplo hotfix
settings-prefix-add = Añadir
settings-prefix-remove = Quitar de la lista
graph-edge-labels = Arrastra para ensanchar los nombres de las ramas. Doble clic: ancho normal
ai-section = Tu IA
ai-title = Tu IA quiere hacer esto en { $repo }
ai-note = No se hace nada hasta que lo apruebes.
ai-approve = Aprobar
ai-card = Nueva tarjeta de Jira en { $name } ({ $title })
ai-subtask = Subtarea: { $title }
ai-card-doing = La tarjeta quedará en curso.
ai-branch = Nueva rama { $name }
ai-branch-from = Parte de { $from }
ai-commit = { $count ->
    [one] Commit de 1 archivo en { $branch }
   *[other] Commit de { $count } archivos en { $branch }
}
ai-skipped = Quedan fuera porque pueden tener claves: { $list }
ai-push = Subir a { $target }
ai-pr = Pull request hacia { $base }
ai-pr-draft = Pull request en borrador hacia { $base }
ai-about = Rumbo no tiene IA propia. Conecta la que ya usas y pídele las cosas con tus palabras, por ejemplo “sube estos cambios con su tarjeta y pull request”: Rumbo hace todos los pasos de una vez, así que tu IA gasta muchos menos tokens.
ai-about-approve = Salvo que actives el modo automático de abajo, Rumbo te muestra lo que va a hacer y espera tu aprobación. Tu IA nunca ve tus claves de GitHub ni de Jira.
ai-how-claude = Ejecuta esto una vez en una terminal:
ai-how-codex = Añade esto al archivo .codex/config.toml de tu carpeta personal:
ai-language = Idioma de lo que escribe
ai-language-about = Vale para los dos botones junto al resumen del commit y para lo que tu IA haga a través de Rumbo. Una IA ya conectada ve el cambio en su próxima conversación.
ai-language-same = Como en el proyecto
ai-language-commits = Commits y pull requests
ai-language-commits-about = Títulos y descripciones
ai-language-cards = Tarjetas de Jira
ai-language-cards-about = Título, descripción y subtareas de las nuevas
ai-tip = Empieza una conversación nueva para cada tarea: una larga se vuelve a leer completa en cada paso.
ai-copy = Copiar
ai-copied = Copiado
ai-pr-merge = Mezclar #{ $number } en { $base }
ai-pr-close = Cerrar #{ $number } sin mezclar
ai-pr-reopen = Volver a abrir #{ $number }
ai-pr-ready = Marcar #{ $number } como listo para revisar
ai-pr-to-draft = Pasar #{ $number } a borrador
ai-pr-comment = Comentar en #{ $number }
ai-pr-approve = Aprobar #{ $number }
ai-pr-changes = Pedir cambios en #{ $number }
ai-pr-edit = Cambiar título y descripción de #{ $number }
ai-pr-retarget = Hacer que #{ $number } vaya a { $base }
ai-pr-rerun = Repetir las pruebas de #{ $number } que no pasaron
ai-pr-clean = Eliminar la rama de #{ $number }
ai-pr-delete = Elimina la rama { $branch }
ai-auto = Modo automático
ai-already = Ya está hecho
ai-note-rest = Tu IA ya hizo sola la primera parte, como elegiste. Lo demás espera tu aprobación.
ai-auto-about = Lo que actives, Rumbo lo hace al momento cuando lo pida tu IA y te muestra un aviso. Va en orden (tarjeta, rama, commit, push, pull request) y se detiene a preguntarte en el primero que esté apagado.
ai-auto-except = Igual te pregunta si algún archivo puede tener claves, si los cambios van a la rama principal, si se mezcla o aprueba un pull request con pruebas fallidas, si se mezcla uno con cambios pedidos, o si se eliminaría una rama sin mezclar.
ai-auto-folder = Carpeta de estos permisos
ai-auto-search = Buscar una carpeta
ai-auto-all = Todas mis carpetas
ai-auto-all-about = Vale para cada carpeta abierta en Rumbo, también las nuevas. Elige una en la lista para darle permisos distintos.
ai-auto-follows = Igual que todas tus carpetas. Si cambias algo aquí, vale solo para esta.
ai-auto-own = Esta carpeta tiene sus propios permisos.
ai-auto-follow = Igual que todas
ai-auto-others = Con permisos propios:
ai-auto-here = En este equipo
ai-auto-online = En línea: otros lo pueden ver
ai-auto-prs = En los pull requests: otros lo pueden ver
ai-step-branch = Ramas nuevas
ai-step-branch-what = Crear una rama y cambiarse a ella
ai-step-commit = Commits
ai-step-commit-what = Guardar los cambios en la rama
ai-step-card = Tarjetas de Jira
ai-step-card-what = Crear tarjetas, con sus subtareas
ai-step-push = Push
ai-step-push-what = Subir la rama y sus commits
ai-step-pr = Abrir pull requests
ai-step-pr-what = Abrirlos cuando la rama ya está subida
ai-step-merge = Mezclar pull requests
ai-step-merge-what = En develop u otra rama, y eliminar la rama al mezclar
ai-step-comment = Comentar
ai-step-comment-what = Escribir comentarios con tu cuenta
ai-step-edit = Editar pull requests
ai-step-edit-what = Cambiar título, descripción o rama de destino, y pasar de borrador a listo
ai-step-review = Aprobar o pedir cambios
ai-step-review-what = Dejar una revisión con tu cuenta
ai-step-rerun = Repetir pruebas
ai-step-rerun-what = Volver a correr las que no pasaron
ai-step-close = Cerrar y volver a abrir
ai-step-close-what = Cerrar sin mezclar; la rama no se toca
ai-step-delete = Eliminar ramas ya mezcladas
ai-step-delete-what = Las de pull requests que se mezclaron antes
ai-done = Tu IA hizo esto en { $repo }
ai-failed = Falló algo que pidió tu IA en { $repo }
ai-done-card = Tarjeta
ai-done-moved = La tarjeta pasó a
ai-done-branch = Rama
ai-done-commit = Commit
ai-done-push = Subido a
ai-done-pr = Pull request
ai-done-merged = { $number } mezclado en { $base }
ai-done-commented = Comentario en { $number }
ai-done-edited = Editado { $number }
ai-done-retargeted = Rama de destino cambiada en { $number }
ai-done-ready = Listo para revisar: { $number }
ai-done-draft = Pasado a borrador: { $number }
ai-done-approved = Aprobado { $number }
ai-done-changes = Cambios pedidos en { $number }
ai-done-rerun = Pruebas repetidas en { $number }
ai-done-closed = Cerrado sin mezclar: { $number }
ai-done-reopened = Abierto otra vez: { $number }
ai-done-deleted = Rama eliminada
ai-done-now = Ahora estás en
ai-open = Abrir

# GitHub Actions and file summaries.
section-runs = Acciones
action-show-runs = Ver acciones de GitHub
runs-refresh = Actualizar acciones
runs-all = Todas
runs-active = En proceso
runs-failed = Fallidas
runs-none = Todavía no se ha ejecutado nada en este repositorio.
runs-none-active = Nada en proceso.
runs-none-failed = Ninguna ha fallado.
runs-elsewhere = Por ahora solo para repositorios de GitHub.
run-queued = En cola
run-running = En proceso
run-passed = Completada
run-failed = Falló
run-cancelled = Cancelada
run-skipped = Omitida
run-by-push = Por un push
run-by-pr = Por un pull request
run-by-schedule = Programada
run-by-hand = Iniciada a mano
run-by-other = Iniciada por GitHub
run-commit-tip = Ver este commit en el grafo
run-again = Reintentar lo que falló
run-again-all = Repetir todo
run-cancel = Cancelar
run-jobs = { $n } de { $count } trabajos terminados
run-log = Ver el error
run-log-later = GitHub muestra el error cuando termine todo lo demás.
run-done-again = Se está ejecutando otra vez
run-done-cancel = Se pidió a GitHub que la cancele
run-failed-title = GitHub no lo aceptó
files-edited = { $count } editados
files-added = { $count } nuevos
files-deleted = { $count } eliminados

left-fold = Plegar la columna
left-unfold = Desplegar la columna
table-show = Ver todo en una tabla
table-close = Volver al grafo
table-filter = Filtrar
table-no-match = Nada coincide.
table-see-more = Ver más ({ $count })
table-branch = Rama
table-where = Dónde
table-local = Este equipo
table-remote = Remoto
table-both = Equipo y remoto
table-current = actual
table-last-commit = Último commit
table-author = Autor
table-date = Fecha
table-title = Título
table-into = Ramas
table-state = Estado
table-checks = Pruebas
table-updated = Actualizado
table-message = Mensaje
table-tag = Etiqueta
table-commit = Commit
table-workflow = Acción
table-took = Duración
suggest = Sugerir mensaje
suggest-asking = Escribiendo…
suggest-undo = Volver a lo que escribí
suggest-tip = { $name } escribe el resumen y la descripción a partir de los archivos preparados, o de todos si no hay ninguno. Puedes corregirlo antes del commit.
suggest-change = Puedes cambiar la IA o desactivar estos botones en Rumbo > Tu IA.
suggest-signed-out = Desactivado: no has iniciado sesión en { $name }. Ejecuta “{ $command }” en una terminal para iniciarla.
suggest-agree = ¿Enviar tus cambios a { $name }?
suggest-agree-about = Rumbo le envía un resumen de las líneas que cambiaste, los nombres de los archivos y tus últimos commits. Si la carpeta usa Jira, “Organizar cambios” también envía los títulos de tus tarjetas abiertas y la descripción de dos de ellas. Los archivos que parecen tener claves nunca se envían. Usa tu sesión y gasta de tu plan de { $name }. Solo pasa cuando aprietas el botón. Si eliges omitir siempre, puedes volver a activar esta pregunta en Rumbo > Tu IA.
suggest-agree-yes = Enviar
suggest-nothing = No hay cambios que se puedan enviar: los que hay parecen tener claves.
suggest-late = { $name } no respondió. Inténtalo de nuevo.
suggest-failed = { $name } no pudo responder:
suggest-title = Ayuda con los commits
suggest-about = Dos botones junto al resumen del commit: el primero, “Organizar cambios”, propone ramas y commits, y el de las estrellas sugiere el mensaje de uno. Usa el programa que ya tienes, con tu sesión: Rumbo no te pide ninguna clave.
suggest-off = Desactivado
suggest-off-about = No mostrar los botones
suggest-state-looking = Buscando…
suggest-state-missing = No está instalado en este equipo. Para instalarlo: { $command }
suggest-state-signed-out = Instalado, sin sesión iniciada: ejecuta “{ $command }” en una terminal
suggest-state-ready = Listo para usar
suggest-state-installed = Instalado. Usa tu sesión de Copilot o la de gh; si no tienes, ejecuta “{ $command }” en una terminal
suggest-agree-always = Enviar y omitir siempre
suggest-ask = Preguntar antes de enviar
suggest-ask-about = Cada vez que aprietes un botón, antes de mandar tus cambios a la IA
suggest-auto = Crear ramas y commits sin preguntar
suggest-auto-about = “Organizar cambios” los crea al momento, sin vista previa. Si van a la rama principal o hay que crear tarjetas en Jira, igual te los muestra antes
split = Organizar cambios
split-asking = Organizando…
split-show = Ver propuesta
split-tip = { $name } propone en qué ramas y commits separar todos tus cambios. Ves en el grafo cómo quedaría y decides si se crean.
split-not-now = Para organizar los cambios tienes que estar en una rama con al menos un commit y sin conflictos por resolver.
split-moved = Tus cambios ya no son los mismos de la propuesta. Pide otra.
split-unsaved = Guarda primero { $file }: tiene cambios sin guardar en el editor.
split-title = { $branches ->
    [0] { $commits ->
        [one] Un commit
       *[other] { $commits } commits
    }
    [one] Una rama nueva, { $commits ->
        [one] un commit
       *[other] { $commits } commits
    }
   *[other] { $branches } ramas nuevas, { $commits } commits
}
split-about = Nada se crea hasta que lo apruebes. Puedes corregir los textos y mover archivos entre commits.
split-suggested = Sugerido
split-one-branch = Todo en esta rama
split-one-commit = Un solo commit
split-new-branch = rama nueva
split-this-branch = estás aquí
split-files = { $count ->
    [one] 1 archivo
   *[other] { $count } archivos
}
split-move = Mover a otro commit
split-leave-out = Dejar sin commit
split-left = Quedan sin commit
split-wrong-branch = Hay un nombre de rama que no es válido o que ya existe.
split-ends = Al terminar estarás en { $branch }. Cada rama nueva tendrá solo sus propios archivos.
split-main = Incluye commits directos en { $branch }, la rama principal.
split-discard = Descartar
split-apply = Crear
split-done = Listo: { $commits ->
    [one] 1 commit
   *[other] { $commits } commits
} y { $branches ->
    [one] 1 rama nueva
   *[other] { $branches } ramas nuevas
}. Estás en { $on }.
split-failed = { $count ->
    [0] No se creó ningún commit
    [one] Se creó 1 commit y el resto quedó sin guardar
   *[other] Se crearon { $count } commits y el resto quedó sin guardar
}
split-no-jira = Jira no respondió: la propuesta viene sin tus tarjetas.
split-no-card = Sin tarjeta
split-make-card = Crear la tarjeta { $key }: { $title }
split-card-title = Título de la tarjeta
split-wrong-card = La tarjeta que se va a crear necesita un título.
split-will-make = { $count ->
    [one] Primero crea 1 tarjeta en Jira, que verá tu equipo, y usa el número que le dé.
   *[other] Primero crea { $count } tarjetas en Jira, que verá tu equipo, y usa los números que les dé.
}
split-cards-made = { $count ->
    [one] Tarjeta creada en Jira: { $keys }.
   *[other] Tarjetas creadas en Jira: { $keys }.
}
split-card-failed = Jira no creó la tarjeta, así que no se hicieron ramas ni commits:
split-preview = Vista previa
split-preview-about = Así quedaría. Todavía no se ha creado nada.
split-new = nuevo
