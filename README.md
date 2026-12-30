# Rustmote

Rustmote convierte tu móvil en un mando para tu PC con Windows. Un programa ligero que se ejecuta en el ordenador (con icono en la bandeja del sistema y arranque opcional con Windows) sirve una página de control a la que te conectas desde el móvil en la misma red Wi-Fi, sin cuentas ni nube: todo queda entre tu PC y tu teléfono.

Desde el móvil puedes:

- Mover el ratón con un touchpad (clic izquierdo, derecho, central, arrastrar, zoom con el gesto de pinza y scroll con la barrita).
- Escribir o dictar texto con el teclado del móvil y usar teclas especiales (flechas, Esc, F5/F11, Alt+F4, Ctrl+T/W, zoom del navegador…).
- Controlar el volumen, la salida de audio y el Bluetooth del PC, además de las teclas multimedia y los controles de YouTube (retroceder/avanzar 10s, velocidad, pantalla completa…).
- Ver la pantalla del PC en directo en el móvil, con zoom por pinza y toque como clic.
- Lanzar tus programas y webs con atajos e iconos, y buscar en servicios de streaming sin tocar el PC.
- Enviar archivos en los dos sentidos: del móvil a la carpeta Descargas del PC, y del PC al móvil (varios a la vez desde la pestaña Archivos, o uno rápido con clic derecho → _Enviar a_ → Rustmote).
- Apagar, reiniciar, suspender o bloquear el equipo, con apagado programado cancelable.

Se usa desde el navegador del móvil, instalable como PWA con HTTPS, y tiene app opcional para Android que permite a Rustmote recibir ficheros con la pantalla apagada y compartir ficheros desde la galería, además de leer el QR de forma más sencilla.
El servidor se configura desde su propia página (`/setup`) en el PC.

## Iconos

Rustmote ya viene con los iconos de los principales servicios (YouTube, Netflix, Twitch, Spotify y más) incrustados en el programa: crea un atajo y su icono aparece solo, sin configurar nada.

Si el atajo es un programa (`.exe`) y no es un servicio conocido, Rustmote coge directamente el icono del propio ejecutable o de su acceso directo — tampoco tienes que hacer nada.

¿Y si un atajo no tiene icono de servicio ni de programa? Entonces se usa un icono genérico (uno para webs y otro para programas), también incorporado, así que ningún atajo se queda sin icono.

Si te apetece personalizar, puedes añadir tus propios `.svg`: déjalos en la carpeta `icons/` de la carpeta de datos del programa (botón «Abrir carpeta de iconos» en `/setup`) y reinicia el servidor para que carguen. El nombre del archivo es la clave — por ejemplo, `netflix.svg` se usa con `icon = "netflix"`, o en automático si el nombre o la URL del atajo contienen ese texto. Tu archivo sustituye al icono incorporado con la misma clave, y si algún día lo borras, el atajo vuelve sin romperse al icono que trae el programa.

## Instalador (Inno Setup)

Para compilar el instalador hace falta tener **Inno Setup** instalado en el PC (es la herramienta que lee el script `installer/Rustmote.iss`). Se instala una sola vez, p. ej. con `winget install --id JRSoftware.InnoSetup.7 -e -s winget -i` o desde https://jrsoftware.org/inno-setup/downloads.

Con el release ya compilado (`cargo build --release`), compila el instalador con `ISCC.exe installer\Rustmote.iss`; el resultado sale en `installer/output/`.

## HTTPS (opcional, recomendado)

Sin esto, Rustmote funciona por HTTP en tu red local, pero el navegador lo marca «No seguro», no se puede instalar como aplicación (PWA) y pierde funciones como mantener la pantalla despierta. Con HTTPS activado, Chrome y Brave dejan de avisar y esas funciones sí están disponibles.

No necesitas instalar ningún programa ni saber de certificados. Todo se hace desde la pestaña **HTTPS** de la página del servidor:

1. **En el PC**, pulsa **«Activar HTTPS»**. Rustmote crea solo su propia autoridad de certificados (CA) y el certificado de este PC, los guarda en `%USERPROFILE%\.rustmote\tls\`, y empieza a escuchar también en HTTPS en el puerto siguiente libre al tuyo (48174 si tu HTTP es 48173). El HTTP no se toca: sigue funcionando igual.
2. **En el móvil, una sola vez**, abre el enlace **«Descargar certificado CA»** de esa misma pestaña (también vale su QR o el botón «Copiar enlace») e instálalo:
   - **Android:** toca el certificado descargado y elige _Instalar certificado → CA_, con nombre «Rustmote». Si no se abre el instalador, ábrelo desde Descargas.
   - **iPhone:** instala el perfil descargado en Ajustes → General → VPN y gestión de dispositivos, y después activa «Rustmote» en Ajustes → General → Información → _Confianza de certificados_.
3. Abre la dirección HTTPS (el QR de la pestaña Conexión ya apunta a ella). Ya no debe salir ningún aviso. Si quieres, instala Rustmote como aplicación desde el menú del navegador.

Si cambia la IP del PC, la propia pestaña avisa y «Regenerar certificado» crea uno nuevo con la **misma CA**: el móvil no tiene que instalar nada otra vez. Desactivar HTTPS simplemente vuelve al HTTP de siempre.

Notas rápidas: la clave privada `ca.key` es un secreto y no debe salir del PC; el certificado `ca.crt` sí puede compartirse con tus dispositivos. En Firefox Android puede no confiarse en la CA instalada (usa Chrome para este paso), y Vivaldi puede seguir mostrando un aviso aunque Chrome/Brave marquen la conexión como segura: no significa que vaya sin cifrar.
