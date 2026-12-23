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

## HTTPS (opcional, recomendado)

Sin esto, Rustmote funciona por HTTP en tu red local, pero el navegador lo marca «No seguro», no se puede instalar como aplicación (PWA) y pierde funciones como mantener la pantalla despierta. Con HTTPS activado, Chrome y Brave dejan de avisar y esas funciones sí están disponibles.

No necesitas instalar ningún programa ni saber de certificados. Todo se hace desde la pestaña **HTTPS** de la página del servidor:

1. **En el PC**, pulsa **«Activar HTTPS»**. Rustmote crea solo su propia autoridad de certificados (CA) y el certificado de este PC, los guarda en `%USERPROFILE%\.rustmote\tls\`, y empieza a escuchar también en HTTPS en el puerto siguiente libre al tuyo (48174 si tu HTTP es 48173). El HTTP no se toca: sigue funcionando igual.
2. **En el móvil, una sola vez**, abre el enlace **«Descargar certificado CA»** de esa misma pestaña (también vale su QR o el botón «Copiar enlace») e instálalo:
   - **Android:** toca el certificado descargado y elige *Instalar certificado → CA*, con nombre «Rustmote». Si no se abre el instalador, ábrelo desde Descargas.
   - **iPhone:** instala el perfil descargado en Ajustes → General → VPN y gestión de dispositivos, y después activa «Rustmote» en Ajustes → General → Información → *Confianza de certificados*.
3. Abre la dirección HTTPS (el QR de la pestaña Conexión ya apunta a ella). Ya no debe salir ningún aviso. Si quieres, instala Rustmote como aplicación desde el menú del navegador.

Si cambia la IP del PC, la propia pestaña avisa y «Regenerar certificado» crea uno nuevo con la **misma CA**: el móvil no tiene que instalar nada otra vez. Desactivar HTTPS simplemente vuelve al HTTP de siempre.

Notas rápidas: la clave privada `ca.key` es un secreto y no debe salir del PC; el certificado `ca.crt` sí puede compartirse con tus dispositivos. En Firefox Android puede no confiarse en la CA instalada (usa Chrome para este paso), y Vivaldi puede seguir mostrando un aviso aunque Chrome/Brave marquen la conexión como segura: no significa que vaya sin cifrar.
