# Mando

## Iconos

Los atajos del móvil enseñan un icono por programa o servicio, resuelto por este orden:

1. **Tu icono manual o de marca.** Deja archivos `.svg` en la carpeta `icons/` que está junto al exe. El nombre del archivo es la clave, por ejemplo `netflix.svg` se usa con `icon = "netflix"`, o en automático si el nombre o la URL del atajo contienen ese texto. Hay que reiniciar el servidor para que carguen, porque se leen al arrancar. La carpeta trae un `LEEME.md` con más detalle.
2. **El icono oficial del programa.** Para atajos de tipo programa (`.exe`) sin icono manual ni de marca, el servidor extrae el icono que trae el propio ejecutable o su acceso directo. Se cachea en memoria, no se escribe ningún archivo en disco, y se sirve al móvil. Así no hace falta configurar nada para ver el icono de, por ejemplo, Windows Terminal.
3. **El icono genérico.** Si no hay manual ni extraíble, se usa `generic-web.svg` o `generic-app.svg` según el tipo de atajo.

La carpeta `icons/` es opcional para los programas, porque su icono se extrae solo, pero hace falta para los logos de las webs y servicios. Si borras un archivo de la carpeta, el atajo no se rompe: cae al siguiente nivel de la lista anterior.
