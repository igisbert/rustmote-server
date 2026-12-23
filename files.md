# Transferencia de archivos — plan

Objetivo: sustituir a KDE Connect (enviar desde el PC) y a LocalSend (enviar desde el móvil)
con Rustmote, en las dos direcciones, dentro de la red local. Esto es diseño cerrado, no
código todavía.

## Decisiones cerradas

- **Sin colas en ninguna dirección (v1).** Si el PC está apagado, la subida desde el móvil
  falla con un error visible y no se reintenta ni se guarda nada. Estar en la calle y querer
  mandar cosas al PC de casa es problema del usuario (Tailscale/VPN bajo su responsabilidad,
  nada built-in).
- **Sin magia de loops ni extensión COM (v1).** Nada de debounce de invocaciones del
  *Enviar a* ni `IExplorerCommand`. El pack múltiple se hace desde la página Server; el
  *Enviar a* es para envíos rápidos de un fichero.
- **HTTP en LAN aceptado.** Como Unified Remote: red local de casa, token como única
  autenticación. Que la app nativa oculte el «No seguro» no lo convierte en seguro; si
  algún día se publica, HTTPS será decisión separada (hoy bloquea además la PWA instalable).
- **iOS sin app nativa por ahora** (Apple pide ~100 €/año; no se paga). En iOS todo funciona
  desde el navegador, con el botón manual visible por defecto. Si alguien open-source pecia
  una build iOS, el endpoint es el mismo para todos.

## Dirección 1: móvil → PC

- **Botón manual en la web** (barra superior de la app, con etiqueta visible): abre el
  selector de archivos del sistema (`<input type=file multiple>`). Sirve en navegador,
  PWA e iOS; es el camino universal.
- **Desde la galería (solo app Android)**: el menú Compartir → Rustmote (`ACTION_SEND` /
  `ACTION_SEND_MULTIPLE`, cualquier tipo). Sin abrir la app ni buscar el fichero.
- **Toggle en Ajustes**: «Mostrar botón de enviar ficheros» (localStorage, activado por
  defecto). Quien usa el Compartir de Android lo oculta y la UI queda limpia; en iOS se
  queda visible siempre.
- **Endpoint**: `POST /api/files/receive?t=<token>`, un fichero por petición, cuerpo en
  crudo con el nombre en cabecera (sin multipart ni dependencias nuevas). El botón web y el
  receptor nativo usan el mismo endpoint, en bucle si hay varios.
- El servidor escribe en **streaming** a disco (nada de cargar el fichero en RAM),
  sanea el nombre (`Path::file_name`, sin rutas ni `..` ni caracteres de control) y, si
  colisiona, renombra `foto (1).jpg`. Destino: `Descargas` (pendiente decidir subcarpeta
  `Descargas\Rustmote\`).
- Cualquier tipo vale: PDF, foto, vídeo, lo que sea. Sin límite de tamaño en v1.

## Dirección 2: PC → móvil

### 2a. Pack desde la página Server (para mandar varias cosas)

- La página `/setup` se presenta conceptualmente como **Server**; ahí vive un panel
  **«Enviar al móvil»**: selector múltiple de ficheros (+ arrastrar y soltar si encaja)
  y botón de enviar. Es el modelo LocalSend: abrir el programa, elegir, enviar.
- Flujo: el servidor crea una **sesión de transferencia** (temporal en el PC, con
  metadatos nombre/tamaño por fichero) y empuja una oferta por el WebSocket ya abierto
  del móvil: `file_offer {id, files:[{name,size}]}`.
- El móvil descarga cada fichero de `GET /api/files/<sesión>/<índice>?t=<token>`
  (streaming, `Content-Disposition`), en orden, guardándolos donde corresponda (ver
  receptor abajo). Una notificación/notificación final para el pack entero.
- Si el móvil no está conectado, la página Server lo dice y no envía nada. Sin guardar
  ni reintentar (misma filosofía que la otra dirección).

### 2b. «Enviar a» rápido para una cosa (sustituto de KDE Connect)

- El instalador crea un acceso directo **Rustmote** en la carpeta *Enviar a* de Windows
  (`%APPDATA%\Microsoft\Windows\SendTo`), apuntando a `rustmote.exe --send "%1"`.
- Clic derecho → *Enviar a* → **Rustmote**: Explorer invoca el programa con ese fichero y
  el programa lo entrega al móvil como sesión de un solo fichero. Trivial, sin loops.
- Mandar siete de una en una por *Enviar a* también funciona (siete entregas
  independientes); mandarlas *como pack* se hace en la página Server (2a).
- Pendiente menor: qué pasa si se selecciona una **carpeta** (expandir recursivo o error
  amable). Decidir al implementar.

## Recepción en el móvil con la app «cerrada»: cómo funciona y batería

- La app Android al abrirse arranca un **servicio en primer plano** que mantiene **una**
  conexión WebSocket permanente con el PC (con ping cada varios minutos solo para detectar
  si la línea vive). La actividad/pantalla se cierra, pero el proceso sigue vivo con la
  línea abierta — como un chat esperando mensajes. El PC no «despierta» una app muerta:
  usa una conexión que ya estaba abierta.
- **Batería: no busca al PC.** Sin escaneos ni reintentos. La conexión solo se mantiene
  **en WiFi**: al salir a datos móviles el servicio se desconecta y no hace ningún intento;
  al volver a una red WiFi, el sistema avisa del cambio de red (`ConnectivityManager`)
  y ahí reconecta. En la calle, gasto cero. Con la pantalla apagada, Doze limita la red de
  fondo a ventanas cortas: consumo despreciable.
- Si Android mata el servicio (forzar detención, ahorro agresivo de Samsung/Xiaomi), el PC
  mostrará «móvil no conectado». Mitigación documentada: eximir la app del ahorro de
  batería. Tras reiniciar el teléfono se puede intentar rearrancar el servicio al
  desbloquear (receptor de boot), sujeto a las limitaciones de cada OEM — no prometer magia.
- Guardado en el móvil: imágenes/vídeo a `Pictures/Rustmote`, resto a la colección de
  Descargas de MediaStore (sin permisos de almacenamiento). Progreso en notificación
  durante el pack (Android 14+ exige declarar tipo de foreground service; a decidir
  `dataSync` o `connectedDevice` al implementar).

## App Android (cascarón fino, no reescritura)

La interfaz sigue siendo la web de Rustmote dentro de un `WebView`. Lo nativo es lo que
la web no puede hacer:

1. **WebView a pantalla completa**: sin barra de direcciones ni avisos de «no seguro».
   Cleartext HTTP permitido solo para el PC pareado (`networkSecurityConfig`).
2. **Escaneo QR dentro de la app** (ML Kit): botón «Escanear código del PC» → valida el
   formato `http://<ip>:<puerto>?t=<token>` → guarda host/token → el WebView carga
   directamente. Esto arregla el flujo actual con la cámara del sistema, que solo ofrece
   copiar/compartir el texto del QR en vez de abrirlo.
3. **Receptor de compartir** (galería/archivos → Compartir → Rustmote): sube al endpoint
   de la dirección 1; si el PC no responde, error visible en el acto y nada más (sin cola).
4. **Servicio receptor** de la dirección 2 (arriba), con su comportamiento WiFi-only.

Coste real: no el código (~400-600 líneas de Kotlin), sino el toolchain (Android Studio/
SDK, Gradle) y **guardar la clave de firma** como oro: si se pierde, no hay actualización
sobre la misma app instalada.

## Seguridad (resumen honesto)

Token obligatorio en todos los endpoints de ficheros (como el resto de la API). El
endpoint de envío desde el PC (`--send`) se ejecuta en la misma máquina y lee la config
local; la parte de red solo acepta peticiones autenticadas. Solo red local: si alguien
expone el puerto a Internet, tiene el control del PC — como Unified Remote, pero hay que
decirlo en el README. Saneado de nombres en ambos extremos contra path traversal.

## Orden de implementación

1. **Endpoint receive + botón manual en la web** (con toggle en Ajustes). iOS ya puede
   funcionar al 100 % en esta dirección.
2. **Endpoint send + sesión + oferta por WebSocket + descarga** desde el navegador, y
   panel «Enviar al móvil» en la página Server (pack múltiple).
3. **Atajo *Enviar a*** (`rustmote.exe --send "%1"`) creado por el instalador.
4. **App Android**: WebView + QR + compartir + servicio receptor WiFi-only.

## Pruebas previstas

- Subir 1 y 40 ficheros (PDF/foto/vídeo) desde navegador y desde Compartir; duplicados
  de nombre renombrados sin sobrescribir.
- PC apagado → error inmediato, sin estado residual. Móvil en datos fuera de casa →
  cero intentos de conexión (sin drenaje de batería perceptible), reconexión al volver a WiFi.
- *Enviar a* con un fichero; pack de 40 desde Server con una sola notificación final.
- Forzar detención de la app → el PC reporta «móvil no conectado», sin cuelgues.

## Decisiones menores pendientes

- Destino en el PC: `Descargas` directo o `Descargas\Rustmote\`.
- Destino en el móvil: `Pictures/Rustmote` para imágenes (recomendado) y Descargas para el resto.
- Auto-aceptar packs del PC pareado (recomendado, el token ya es el emparejamiento) vs
  confirmación por notificación.
- Renombrar visualmente `/setup` a «Server» (solo UI; la ruta no cambia).
- Qué hacer si en *Enviar a* se selecciona una carpeta completa.
