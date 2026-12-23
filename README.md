# Rustmote

## Iconos

Los atajos del móvil enseñan un icono por programa o servicio, resuelto por este orden:

1. **Tu icono manual o de marca.** Deja archivos `.svg` en la carpeta `icons/` de la carpeta de datos del programa (botón «Abrir carpeta de iconos» en `/setup`). El nombre del archivo es la clave, por ejemplo `netflix.svg` se usa con `icon = "netflix"`, o en automático si el nombre o la URL del atajo contienen ese texto. Hay que reiniciar el servidor para que carguen, porque se leen al arrancar.
2. **Los iconos que trae el programa.** Todos los `.svg` de la carpeta `icons/` del repositorio se incrustan en el exe al compilar (`build.rs`), así que el exe solo ya lleva los logos de marca y los genéricos. Un archivo tuyo en la carpeta de datos sustituye al incrustado con la misma clave.
3. **El icono oficial del programa.** Para atajos de tipo programa (`.exe`) sin icono de marca, el servidor extrae el icono que trae el propio ejecutable o su acceso directo. Se cachea en memoria, no se escribe ningún archivo en disco, y se sirve al móvil.
4. **El icono genérico.** Si no hay ninguno de los anteriores, se usa `generic-web.svg` o `generic-app.svg` según el tipo de atajo (también van incrustados).

La carpeta `icons/` de datos es opcional: sin ella manda lo incrustado en el exe. Si borras un archivo tuyo, el atajo no se rompe: vuelve al icono incrustado o al siguiente nivel de la lista anterior.

## Instalador (Inno Setup)

Para compilar el instalador hace falta tener **Inno Setup** instalado en el PC (es la herramienta que lee el script `installer/Rustmote.iss`). Se instala una sola vez, p. ej. con `winget install --id JRSoftware.InnoSetup.7 -e -s winget -i` o desde https://jrsoftware.org/inno-setup/downloads.

Con el release ya compilado (`cargo build --release`), compila el instalador con `ISCC.exe installer\Rustmote.iss`; el resultado sale en `installer/output/`.
