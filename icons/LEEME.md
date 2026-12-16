# Iconos propios para Accesos

Deja aquí los archivos `.svg` que quieras usar como iconos de tus
accesos. **El nombre del archivo es la clave del icono**, en minúsculas
y sin espacios:

- `primevideo.svg` → úsalo con `icon = "primevideo"` en `config.toml`,
  o elígelo en el desplegable «Icono» de la página `/setup`.
- `hbomax.svg` → el logo de HBO Max, para cuando quieras sustituir el
  icono de Max que trae el programa.
- `panaderia.svg` → cualquier icono tuyo vale igual.

## Cómo se usan

1. Consigue el `.svg` (por ejemplo desde simpleicons.org: botón de
   descarga sobre el logo que quieras) y déjalo en esta carpeta.
   Comprueba que abre bien en el navegador — tiene que ser un SVG
   con `viewBox="0 0 24 24"` (el formato de Simple Icons vale).
2. Reinicia el servidor (`cargo run`). Verás en la consola una línea
   «Iconos propios cargados (icons/): …» si todo ha ido bien.
3. Asígnalo: en `/setup` aparecerá en el desplegable «Icono», o
   escribe `icon = "primevideo"` en `config.toml` a mano.

## Notas

- Cuando el acceso se llama «Prime Video» o su URL contiene
  `primevideo`, el icono se asigna solo (Automático). Para `hbomax`
  selecciónalo en el desplegable.
- Todos los iconos viven en esta carpeta, también los que trae el
  programa (`youtube.svg`, `netflix.svg`, `max.svg`…). Para cambiar
  uno, sustituye su archivo; para quitarlo, bórralo: su opción
  desaparece del desplegable y ese acceso usará el genérico.
- Si el programa se compila y se copia el `.exe` a otro sitio, copia
  también esta carpeta `icons/` junto al `.exe` (igual que
  `config.toml`).
- Solo mete archivos de fuentes en las que confíes: el contenido del
  SVG se incrusta tal cual en las páginas que sirve el programa.
- En el código no hay ningún icono hardcodeado: si un `.svg` está en
  esta carpeta, existe; si no está, no existe. El cableado (qué
  archivo corresponde a qué marca) lo hace el servidor al arrancar
  emparejando el nombre del archivo con el nombre/URL del acceso.
