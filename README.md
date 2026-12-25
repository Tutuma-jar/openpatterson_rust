# openpatterson_rust

Reimplementación en Rust del motor de **Medal of Honor (PlayStation, 1999)**, escrita desde cero y
tomando como referencia la descompilación del juego,
[moh_decomp](https://github.com/Tutuma-jar/moh_decomp): el código de
los cuatro ejecutables en C, con nombres, tipos y comentarios, que reproduce el original byte a byte.

El nombre viene del teniente Jimmy Patterson, el protagonista del juego; «open» porque es un motor
libre que necesita el disco original para jugar. Proyecto no oficial, sin
relación con Electronic Arts ni DreamWorks Interactive.

El objetivo es que el juego **se sienta igual que el original**: mismo movimiento, armas, enemigos,
misiones y ritmo. No se busca **replicarlo byte a byte**: se dejan atrás los límites de la consola y los
apaños que hacían falta para imitarla, y se gana una base limpia para jugar en el navegador, en
multijugador y con mods.

---

## 1. Objetivos

1. **Jugabilidad auténtica.** Alguien que jugó el original no debe notar diferencias en el control,
   la puntería, el daño, la IA ni el desarrollo de las misiones.
2. **Navegador sin instalar.** Se juega en Chrome o Firefox (WebAssembly + WebGPU). La versión de
   escritorio (Windows, y más adelante Linux/macOS) sale del mismo código.
3. **Multijugador de 4 a 8 jugadores** en línea, con búsqueda de partidas desde una web.
4. **Mods y mapas propios.** Los datos se cargan por capas: primero el disco del usuario, encima los
   paquetes de mods.
5. **Gráficos mejorados sin perder el estilo.** 3D real con profundidad, texturas sin deformar,
   60+ fps, panorámico y más distancia de dibujo, manteniendo la estética de la PS1 (texturas, paleta,
   niebla).

## 2. Lo que no es objetivo

- Reproducir los fallos de la consola: texturas que "nadan", polígonos que tiemblan, orden de dibujo
  incorrecto, límites de memoria y de objetos.
- Igualdad byte a byte con el original. **No se comparan memorias: se comparan comportamientos.**
- Distribuir contenido del juego. El repositorio no contiene datos del disco, audio, vídeos ni
  texturas originales. Cada jugador aporta su propia imagen del disco.
- Copiar el código descompilado. El decomp se usa como **documentación** de formatos y
  comportamiento; el código de este repositorio se escribe nuevo.

## 3. Qué se conserva y qué se libera

| Se conserva (define la sensación) | Se libera (detalle de implementación) |
|---|---|
| Velocidades, aceleraciones, alturas y tiempos del jugador | Estructura de la memoria y tamaños fijos |
| Parámetros de armas: daño, cadencia, dispersión, retroceso, recarga, munición | Límites de entidades, polígonos y memoria por mapa |
| Comportamiento de la IA: percepción, decisiones, puntería, reacciones | Renderer (sin GTE, sin tabla de orden de dibujo) |
| Guiones de misión, objetivos, disparadores y orden de los sucesos | Bucle de juego (fotograma como función, para la web) |
| Frecuencia de la lógica del juego y aritmética de punto fijo en la simulación | Formatos internos, caché y carga de datos |
| Colisiones tal como se sienten al jugar | Número de jugadores (N en vez de 1 o 2) |
| HUD, menús y sonido en su estilo original | Resolución, frecuencia de imagen, relación de aspecto |

**Regla para dudas:** si un cambio se nota jugando, solo entra si mejora la experiencia sin cambiar el
carácter del juego, y se puede desactivar. Si no se nota jugando, se elige la opción más simple.

## 4. Principios técnicos

- **Simulación determinista.** La lógica usa punto fijo (como el original) y un generador aleatorio
  propio, sin depender del orden de iteración de tablas hash ni del reloj. Las mismas entradas dan la
  misma partida en Windows y en el navegador. Es la base de las grabaciones, la red y las pruebas.
- **Lógica a paso fijo y dibujo interpolado.** La lógica corre a la frecuencia del original; la imagen
  se interpola a la frecuencia de la pantalla.
- **Web desde el primer día.** Todo el código compila a `wasm32` desde el primer commit. Nada de APIs
  exclusivas de escritorio en el núcleo. Sin hilos bloqueantes en la simulación.
- **Plataforma separada del juego.** Ventana, entrada, audio, archivos y red viven detrás de una
  capa con una implementación para escritorio y otra para navegador.
- **Datos por capas.** Disco del usuario → paquetes de mods → archivos sueltos de desarrollo.
- **Multijugador desde el diseño, aunque se construya después.** Desde el primer día:
  - cada jugador (local, remoto o bot) envía **comandos** por fotograma; la simulación no lee el
    teclado ni el mando directamente;
  - el número de jugadores es **N**, nunca "el jugador" como variable global;
  - el estado de la simulación está **separado del dibujo y del audio**, y se puede **serializar**
    (guardar, restaurar y enviar);
  - la cámara, el HUD y el sonido son **por vista**: cada jugador local tiene la suya.
- **`unsafe` solo donde sea imprescindible** (capa de plataforma) y justificado en un comentario.

## 5. Arquitectura propuesta (workspace)

```
crates/
  platform/   ventana, entrada, audio, tiempo, archivos; backends de escritorio y web
  disc/       lectura de la imagen del disco (sectores, ISO9660, XA/STR)
  assets/     formatos del juego: texturas, modelos, esqueletos, mapas, sonidos, guiones, textos
  render/     renderer wgpu: mundo, modelos, sprites, cielo, niebla, HUD
  libgte/     trigonometría y raíces de libgte solo con enteros (de la simulación y las poses)
  sim/        núcleo determinista: matemáticas de punto fijo, entidades, colisiones, aleatoriedad
  game/       jugabilidad: jugador, armas, IA, misiones, menús
  net/        multijugador: protocolo, servidor y cliente del lockstep (sin red ni reloj)
  app/        ejecutable de escritorio y punto de entrada web
tools/
  extract/    lista y exporta el contenido del disco
  viewer/     visor de mapas y modelos
  replay/     reproduce grabaciones y compara sus trazas con las guardadas
  servidor/   servidor de partidas en red
```

## 6. Fuentes de referencia

- **Descompilación del juego**
  ([moh_decomp](https://github.com/Tutuma-jar/moh_decomp)):
  especificación de formatos, constantes y comportamiento. Lo más útil:
  - `docs/research.md`: los hallazgos sobre cómo funciona el juego, cada uno con su código
    («research BX2»). Aquí se citan igual.
  - `docs/motor/`: documentación del motor (memoria, subsistemas).
  - `config/symbols*.txt`: nombre, dirección, origen y confianza de cada símbolo; de aquí sale la
    función o dirección que se cita junto a cada constante.
- **El juego original en un emulador**, con la imagen del disco del usuario: para comparar a simple
  vista y medir (tiempos, velocidades, daño, reacciones de la IA) cuando el decomp no basta.

## 7. Cómo se valida

1. **Pruebas de comportamiento a partir del decomp.** Las reglas de jugabilidad (velocidades, daño,
   cadencias, decisiones de la IA, disparadores de misión) se convierten en pruebas unitarias con los
   valores que da el decomp.
2. **Comparación con el original en emulador** para lo que no se deduce bien del código: misma
   situación en los dos, medir y anotar el resultado como prueba.
3. **Grabaciones de regresión.** La simulación es determinista: una grabación (entradas por
   fotograma) produce siempre la misma **traza** (posición, ángulo, vida, munición y estado de cada
   entidad, sucesos de misión). `tools/replay` reproduce el conjunto de grabaciones y avisa si alguna
   traza cambia sin que se haya querido. Al menos una grabación por misión, además de la muerte del
   jugador, todas las armas, las escenas y los menús.
4. **Pruebas de formatos:** cada parser lee el disco completo sin errores y el resultado se puede
   exportar y revisar.
5. **Prueba de juego humana** para lo que las trazas no miden (sensación del ratón, sonido, imagen).
6. **Comprobaciones en cada cambio:** compilación de escritorio y `wasm32`, `cargo clippy`, pruebas y
   grabaciones de regresión. Por ahora se ejecutan en local antes de cada commit; la integración
   continua se añadirá cuando el repositorio se publique (las trazas, sin datos del disco, se guardan
   en el repo o en un almacén privado).

## 8. Hoja de ruta

Cada fase termina en algo que se ejecuta, preferiblemente en el navegador.

| Fase | Contenido | Hito |
|---|---|---|
| 0 | Workspace, capa de plataforma, bucle a paso fijo, wgpu, compilación web | Ventana con un triángulo en escritorio y navegador |
| 1 | Lectura del disco y parsers de todos los formatos | `extract` exporta todo el contenido del disco |
| 2 | Renderer 3D del mundo, después modelos y animaciones | Recorrer la misión 1 con cámara libre en el navegador |
| 3 | Núcleo determinista: punto fijo, entidades para N jugadores, comandos por jugador, aleatoriedad, estado serializable | Grabar y reproducir una sesión con resultado idéntico |
| 4 | Jugador, cámara y colisiones | Moverse por la misión 1 igual que en el original |
| 5 | **Prototipo de red**: 2–4 jugadores moviéndose en el mismo mapa, escritorio y navegador | Comprobar que la arquitectura aguanta la red, antes de que haya mucho código encima |
| 6 | Armas, daño, munición, HUD | Combate de la misión 1 igual que en el original, también entre jugadores del prototipo |
| 7 | Enemigos: IA, animaciones, sonido posicional | Misión 1 jugable de principio a fin |
| 8 | Misiones, guiones, vídeos, música, menús, partidas guardadas | Campaña completa |
| 9 | Multijugador completo: modos, servidor, búsqueda de partidas web | Partida de 4 a 8 en el navegador |
| 10 | Mods: formato de paquetes, herramientas, mapas propios | Un mapa propio jugable |

**Misión 1 completa antes que amplitud.** Hasta que la misión 1 sea jugable de principio a fin, no se
empieza con otras misiones.

**El prototipo de red se mantiene vivo.** Desde la fase 5, cada cambio debe seguir funcionando con
varios jugadores en red: si algo lo rompe, se arregla en ese momento, no al llegar a la fase 9.

## 9. Convenciones

- Rust estable, edición 2024. `cargo clippy` sin avisos.
- Comentarios, documentación y mensajes de commit en español.
- Cada constante de jugabilidad indica de dónde viene (función o dirección del decomp).
- Cada divergencia consciente respecto al original queda en `docs/divergencias.md`: qué cambia,
  por qué y cómo desactivarla si aplica.
- Nada de contenido del disco en el repositorio, ni en pruebas ni en ejemplos.

### Mensajes de commit

```
<área>: <resumen en presente, como mucho 72 caracteres, sin punto final>

<cuerpo opcional: qué cambia y por qué, líneas de 72 como mucho.
Referencias al decomp como «decomp: NombreFunción (0x8001ABCD)» o
«research BX2»; las divergencias, también en docs/divergencias.md>
```

- **Área:** el crate o la zona que cambia: `platform`, `disc`, `assets`, `render`, `sim`, `game`,
  `net`, `app`, `tools/extract`, `tools/viewer`, `tools/replay`, `workspace`, `docs`, `ci`. Si son
  varias, separadas por comas (`sim, game:`); si es transversal, `workspace:`.
- **Resumen:** verbo en presente de tercera persona: «Añade», «Corrige», «Separa», «Documenta».
- Cada commit es un cambio coherente que compila y pasa las comprobaciones.
- Ejemplos: `docs: Corrige el título del README`,
  `sim: Añade aritmética de punto fijo 16.16 (decomp: FixedMul)`.

## 10. Cómo compilar y ejecutar

Requisitos: Rust estable (el `rust-toolchain.toml` instala el target `wasm32-unknown-unknown`, `clippy` y
`rustfmt`) y, para la web, [Trunk](https://trunkrs.dev): `cargo install --locked trunk`.

La aplicación dibuja el nivel con sus objetos y sus personajes animados, y se recorre con el jugador:
anda, gira, mira, salta, se agacha y sube escaleras de mano, y choca con el suelo, las paredes y los
objetos fijos como en el original. La cámara va en su ojo, con el arma en primera persona y el HUD del
original (anillo de salud con las flechas de golpe y la brújula, icono del arma, cargador y reserva,
avisos de lo recogido y la mira al apuntar). El cuerpo y el arma giran hacia lo que hay bajo la mira y
se retrasan al girar la vista. Se dispara, se recarga, se cambia de arma y se lanzan
granadas con la cadencia de los programas de animación de cada arma; las balas son proyectiles que
chocan con el escenario y con los soldados, que mueren (un tiro en la cabeza mata, salvo si salta el
casco) y sueltan su munición. Se recoge munición y salud, y se muere (también al caer del mapa) y se
reaparece.

Los soldados y los perros los crean los guiones del nivel cuando el jugador pisa sus volúmenes, y
juegan con los programas de animación de su modelo, como en el original: ven y oyen al jugador, se
cubren, avanzan por los puntos y caminos del escenario, disparan ráfagas, lanzan granadas (y devuelven
las del jugador), ponen a disparar las ametralladoras fijas, dan la voz de alerta a los demás y pierden
el casco o el arma al recibir un tiro. Los
guiones abren puertas, cuentan objetivos y terminan el nivel al llegar a la salida; entonces se pasa al
siguiente (1_1, 1_2, 1_3) con los mismos jugadores. Suenan los efectos (disparos, casquillos, rebotes,
explosiones, voces, golpes y recogidas), con el volumen por distancia y el paneo del original, y la
música del nivel, con los volúmenes y el estéreo de las opciones de la shell; al cambiar de arma se
apagan las voces del jugador, y en la pausa suenan los de mover y aceptar. Se ven las explosiones, que dejan las paredes quemadas, los fogonazos de los soldados y las marcas de bala. Las
explosiones de los guiones dañan como las de las granadas, sus fuentes de humo echan humo y el V2 de
9_4 cae en espiral, como en el original.

El jugador (el 0; en la pantalla partida, el 0 y el 1) es de la simulación
determinista (`crates/sim`), que avanza con los comandos que salen del teclado y el ratón, así que cada
sesión se puede grabar y reproducir con el mismo resultado. Un modo vuelo de desarrollo, sin gravedad ni
choques, deja recorrer el mapa como una cámara libre. Necesita la imagen propia del disco.

Dos jugadores pueden jugar los mapas de partida en la misma pantalla, partida en dos mitades, desde la shell como
en el original (ver **Partida a dos desde la shell**) o con `jugadores` (ver **Con un mando**). También se juega en
red, de 2 a 4 jugadores, en escritorio y en el navegador a la vez (ver **En red** más abajo).

**Escritorio**

```sh
cargo run -p app --release -- --disco "<imagen>.cue"                # o OPENPATTERSON_DISC=<imagen>.cue
cargo run -p app --release -- --disco "<imagen>.cue" --nivel 1_2
cargo run -p app --release -- --background --exit-after 10 ...      # sin quitar el foco, sale a los 10 s
cargo run -p app --release -- --background --disco "<imagen>.cue" --nivel 1_1     --vista "-7662,150,15418,0,-5" --pasos 8 --captura salida.png
cargo run -p app --release -- --disco "<imagen>.cue" --grabar sesion.opgrab           # graba lo que se hace
cargo run -p app --release -- --disco "<imagen>.cue" --reproducir sesion.opgrab --traza traza.txt
```

`--background` (o `OPENPATTERSON_BACKGROUND=1`) abre la ventana sin activarla y fuera de la pantalla; se
sigue dibujando. Cada 5 s el registro muestra los pasos de lógica y los fotogramas por segundo
(`RUST_LOG=debug` para más detalle).

**Navegador** (WebGPU: Chrome o Firefox recientes)

```sh
cd crates/app
trunk serve        # http://127.0.0.1:8080, recompila al cambiar cualquier crate
trunk build --release
```

La página pide el `.bin` (2352 bytes por sector) o el `.iso` del disco; el `.cue` no sirve en el
navegador. El archivo no sale del equipo: se lee en el navegador y solo se copian a la memoria de
WebAssembly los trozos que se piden. Para desarrollo, `?disco=<dirección>` lo descarga de un servidor
local (con CORS) en vez de pedirlo.

**Parámetros del visor** (`--nombre valor` en escritorio, `?nombre=valor` en el navegador):

| parámetro | qué hace |
|---|---|
| `nivel` | nivel con el que empieza, `misión_nivel`; el registro lista los que hay. Sin él (ni `reproducir`, `video` o `servidor`) se arranca en la shell, como el juego: vídeos de arranque, título y campaña |
| `pantalla` | arranca la shell en esa pantalla (`m_title`, `m_war`, `m_mission`, `m_brief`, `m_option`, `m_save`, `m_load`, `m_play`…); `m_pmeval` y `m_postmis`, tras ganar el 1_1 con unas estadísticas de ejemplo (para capturas) |
| `disco` | escritorio: la imagen (`.cue`, `.bin` o `.iso`); navegador: una dirección de donde descargarla |
| `vista` | posición y orientación de la cámara: `x,y,z,guiñada,cabeceo` (unidades del mundo y grados); el jugador arranca ahí en modo vuelo |
| `animacion` | en un nivel sin guiones, número de la animación de pose con la que arrancan los objetos con esqueleto, que la repiten (con guiones, los crean ellos y corren su programa) |
| `jugadores` | `2`, en un mapa de partida (`nivel` 12_1 a 12_7): dos jugadores en este equipo, con la pantalla partida en dos mitades, como en el original |
| `limite`, `armas`, `personajes` | en los mapas de partida: la opción de límites (0 a 7) y la de armas (0 a 4) de la shell, y los personajes de los dos (`1,0`) |
| `semilla` | semilla del generador de la simulación (1 por defecto) |
| `municion` | sin valor: el truco de munición del original (`CHEAT_AMMO`): empieza con todas las armas del nivel cargadas al máximo y recargar o lanzar granadas no gasta (sin él, una partida nueva empieza sin balas y hay que recogerlas) |
| `trucos` | los trucos del original encendidos, la suma de sus bits en decimal o con `0x` (`--trucos 0xF4`): 0x1 soltar potenciadores (partida), 0x2 texturas del truco (`{nivel}1.TAF`), 0x4 alarma de sirenas al azar, 0x8 escenario en alambre, 0x10 fuego rápido, 0x20 balas que rebotan, 0x40 munición, 0x80 invencible. En un mapa de partida solo valen 0x1, 0x2, 0x8 y 0x40. Se suman a los que se enciendan en la pantalla de trucos de la shell |
| `reproducir` | una grabación (`.opgrab`) que se reproduce en vez de leer la entrada, con su nivel, semilla, animación y vista; escritorio: su archivo; navegador: una dirección. Al acabar, el registro muestra la última línea de la traza y vuelve el control |
| `grabar` | solo escritorio: guarda la sesión en esa grabación al salir o al cambiar de nivel (la grabación es de un nivel) |
| `traza` | solo escritorio: escribe la traza de la sesión o de la reproducción (una línea por paso con la huella del estado y, de cada jugador, la posición, los ángulos, la salud, la ranura, el cargador y la munición) |
| `captura` | solo escritorio: dibuja un fotograma en ese PNG y sale (también de la shell) |
| `pausa` | empieza con el menú de pausa abierto (para capturas) |
| `video` | antes del nivel, ese vídeo del disco (`MOVIE\INTRO\MEDAL.STR`); se salta con Intro, espacio o Esc |
| `pasos` | solo escritorio, con `captura`: pasos de lógica (1/29,97 s) que se avanzan antes (en red, se espera a que la partida llegue a ese paso) |
| `botones` | solo escritorio, con `captura` en la shell: botones que se pulsan solos, `paso:botón` separados por comas (`45:abajo,60:x`; `arriba`, `abajo`, `izquierda`, `derecha`, `x`, `triangulo`, `start`) |
| `servidor` | juega en red con el servidor de esa dirección (`ws://equipo:7777`); el nivel y la semilla los pone él |
| `bot` | los jugadores de este equipo juegan solos con comandos al azar desde esa semilla, para probar la red o la pantalla partida sin manos |
| `mando` | `analogico`: en la shell, el mando es un analógico sin modo DualShock (el que se calibra; sin el parámetro es un DualShock). `digital`: el mando cuenta como uno digital, sin sticks: el nivel carga el esquema 5 (el del mando digital del original: X disparar, triángulo saltar, círculo cambiar de arma, cuadrado usar, L2 agacharse, R2 apuntar —mantenido, la cruceta mira arriba y abajo—, L1 y R1 de lado; cada vez que se pulsa L2 o R2 la vista se queda a la altura que tiene o se suelta) |
| `tramado` | cómo salen los colores: `no` (el de serie), con sus 8 bits, sin puntos; `suave`, con el patrón de puntos de la PS1 al 40 %; `ps1`, con el patrón entero y 5 bits por canal, como en la consola |
| `desarrollo` | sin valor: las herramientas de desarrollo (V, Retroceso, F y M; N y B nunca) también en la partida que lanza la shell |

**Controles de la shell** (con un mando, sus botones; con el teclado como mando): flechas o W, A, S, D para moverse; espacio, la X
(elegir, pasar página); Intro, START (aceptar; salta los vídeos de arranque); Esc o retroceso, el
triángulo (volver); tabulador, SELECT. En el título están el empleado y el oficial del original, animados; como
en el original, al encender sale una de las dos variantes del título (`mtitle2`) y, al volver de un nivel, la que
toque por la paridad de lo que se ha pulsado en la shell (`g_TitleCount`). En opciones, «mando» (`m_ctrl`) elige el jugador (la X de su mando),
su esquema de botones (`m_config`: izquierda y derecha lo cambian, X o START lo aceptan y el triángulo lo deja
como estaba), invertir la vista, la ayuda al apuntar, el zoom, la mira rápida, la vibración (con un DualShock)
y calibrar (con el analógico, `mando=analogico`: `m_calib`, el stick y sus cinco posiciones con la X; SELECT
repite). Lo de cada jugador vale en los niveles que lance la shell y se guarda con la partida. En opciones,
«trucos» (`m_secret`) enciende y apaga con la X los trucos ya ganados
(los demás no salen o salen apagados, como en el original); valen en los niveles que lance la shell. En
«contraseña» (`m_enigma`), la máquina Enigma: las flechas recorren el teclado, la X o START pulsan la tecla
(la flecha borra, la de la derecha comprueba) y el triángulo vuelve. Una contraseña buena (las de `g_Codes`
del disco) parpadea en verde y al salir hace lo suyo: ganar un truco, dar por hecha o abrir una misión,
abrir un personaje o un escenario de la partida a dos o el código de medalla (con él, cada vida del nivel empieza con la
salud que dejó el anterior); las de los extras llevan a los créditos de DreamWorks (X o START, página
siguiente; triángulo, al título). Si la aplicación no puede leer esa tabla de `SHELL.BIN` (lo avisa en el
registro: «sin contraseñas»), ninguna contraseña vale. En el título, «galería» (`m_gallery`): cada misión
hecha abre su serie (salvo la séptima, que se abre con la sexta hecha o con el tercer nivel de la octava
abierto, como en el original: `crates/game/src/shell/galeria.rs`), y la medalla Medal of Honor y la de DWI, la suya; arriba o izquierda pasan a la serie
siguiente que esté abierta, abajo o derecha a la anterior; la X o START entran en la serie y, dentro, las
flechas eligen entre su vídeo y sus diapositivas (la serie de la última misión y las de las medallas no tienen:
suena que no) y la X o START lo abren; el triángulo vuelve a las series y, desde ellas, al título. En las diapositivas (`m_slide`), la X o
START pasan a la siguiente (tras la décima, a la galería) y el triángulo vuelve. Como en el original, entrar
en la galería no cambia la serie de las diapositivas: hasta que no se cambia de serie, se ven las de la
primera misión. La partida se guarda desde el cuartel o tras una misión, en una lista de quince; si aún no tiene
nombre (partida nueva), antes se pide (`m_pname`): las flechas recorren el teclado, la X pulsa la tecla (la flecha
borra, la de la derecha acepta; como mucho diez letras, y la undécima sustituye a la décima) y el triángulo vuelve
sin nombre a donde se vino; aceptado (con al menos una letra), se pasa a guardar. Una partida cargada ya tiene
nombre.

En las pantallas de guardar y de cargar (`m_save`, `m_load`), arriba y abajo recorren las quince líneas (con el nombre de
cada partida y, de la elegida, el porcentaje hecho), la X elige y el triángulo vuelve. Guardar en una línea libre crea una partida
nueva, en la primera libre; en una ocupada pregunta antes si sustituirla, con «no» marcado. Cargar una libre suena que no.
Las partidas están, en escritorio, en `%APPDATA%\openpatterson\` (o `$XDG_DATA_HOME`, `~/.local/share`; la variable
`OPENPATTERSON_DATOS` cambia la carpeta), en los archivos `partida`, `partida2`… `partida15`; en el navegador, en
`localStorage`. `partida` es la de las versiones con una sola ranura: sale en la lista como las demás.

**Partida a dos desde la shell**: el jugador 1 lleva el teclado (y el ratón en el nivel) y un mando si hay dos; el
2, un mando. En el título, la opción de dos jugadores (con la X o START de cualquiera de los dos)
lleva a su sala (`m_play`), donde se elige entre empezar, las opciones, volver y los personajes:

- **Empezar** suena que no, con un aviso en la pantalla, mientras no haya ningún mando conectado.
- **Personajes** (`m_uniform`): cada uno cambia el suyo con izquierda y derecha y lo fija con la X; no puede ser el
  que ya ha fijado el otro. El triángulo lo suelta y, sin nada fijado, vuelve. Con los dos fijados se vuelve solo.
- **Opciones** (`m_multopt`), solo con el jugador 1: el tipo de partida (por tiempo o a tantas victorias), las armas y
  el escenario; izquierda y derecha eligen la fila y la X la cambia. El triángulo de cualquiera de los dos vuelve.

Los personajes y los escenarios que faltan se abren jugando la campaña o con las contraseñas, como en el original. Al
acabar la partida (con SELECT) o al salir desde la pausa se vuelve a la sala, con todo como estaba. En las demás
pantallas el mando 2 también mueve y elige, menos lo que el original deja solo al 1: las dos primeras opciones del
título, la partida nueva y lanzar un nivel.

**Controles del nivel:**

| tecla | qué hace |
|---|---|
| clic | captura el ratón |
| Esc, P | pausa (con el ratón suelto): flechas para elegir, Intro o espacio para aceptar, Esc o P para seguir; sin red, también se abre al cambiar de ventana o minimizarla |
| ratón, flechas | girar y mirar arriba y abajo |
| W, S, A, D | andar adelante y atrás, y de lado |
| Espacio | saltar |
| C o Ctrl | agacharse o levantarse |
| clic izquierdo (con el ratón capturado) | disparar; mantenido, sigue disparando con las armas que lo permiten |
| clic derecho o X | apuntar (pies quietos; con el fusil de francotirador, la mira telescópica) |
| clic central o Z | volver a centrar la mira movida con las flechas |
| R | recargar |
| Tab | cambiar de arma |

Las herramientas de desarrollo, que el original no tiene, valen sin la shell (con `nivel`,
`reproducir`, `video` o `servidor`); en la partida que lanza la shell, solo con `desarrollo`, y N y B
nunca, porque la campaña la lleva la shell:

| tecla | qué hace |
|---|---|
| V | modo vuelo, sin gravedad ni choques: ahí E y Q suben y bajan y Mayús va 4 veces más rápido |
| Retroceso | volver al punto de inicio |
| N, B | nivel siguiente y anterior |
| F | quitar o poner la niebla |
| M | en un nivel sin guiones, pasar los objetos con esqueleto a su siguiente animación |

**Con un mando** (jugando uno solo, el primero conectado; en escritorio con `gilrs`, en el navegador con la Gamepad
API), el esquema de control de la partida (el que se guarda con ella; con `mando=digital`, el 5), con la vista
del revés si se pidió; el teclado y el ratón no cambian con el esquema. El de serie del original, con los
nombres del de PlayStation:

| botón | qué hace |
|---|---|
| stick izquierdo | andar y girar |
| stick derecho | ir de lado y mirar arriba y abajo |
| cruceta | andar (con triángulo, mirar) y girar |
| L1, R1 | ir de lado |
| X | disparar |
| triángulo | saltar |
| círculo | cambiar de arma |
| cuadrado | usar, recargar |
| L2 | agacharse o levantarse |
| R2 | apuntar |
| L3 | volver a centrar la mira |
| START | pausa (en ella: cruceta, X para aceptar y START para seguir) |
| L1 + L2 + R1 + R2 con triángulo y arriba | truco: salta más y cae despacio |
| L1 + L2 + R1 + R2 con X y abajo | truco: el daño por cuatro |

**Dos jugadores en la misma pantalla** (desde la shell, o `--nivel 12_1 --jugadores 2`, un mapa `12_n`): la mitad de arriba es
del jugador 1, que lleva el teclado, el ratón y un mando, y la de abajo del 2, que lleva el otro. Con dos
mandos conectados al empezar, el primero es del 1; con uno solo, es del 2. Cada uno abre la pausa con su
START (el 1, también con Esc o P) y solo quien la abre la maneja; también se abre si se desconecta un mando.
SELECT (el 1, también con T) enseña o quita el marcador de cada uno y, acabada la partida, sale. Con
sonido estéreo, el altavoz izquierdo es lo que oye el 1 y el derecho lo que oye el 2, como en el original.
`--limite`, `--armas` y `--personajes` valen aquí también. Las balas dan en el cuerpo del otro, no en su arma, y
quien muere lo ve todo desde la cabeza de su cuerpo mientras cae.
Quien mata puede burlarse con la acción hasta que el otro vuelve: la cruceta elige uno de los tres gestos y la voz.

Cada mando vibra al disparar, al recibir un golpe, con las explosiones cercanas y con la ametralladora
fija, como en el original, si la vibración de la partida está puesta (lo está de serie).

Lo que el visor hace distinto del original está en [`docs/divergencias.md`](docs/divergencias.md).

**En red** (`tools/servidor`; el servidor no necesita el disco, cada jugador pone el suyo)

```sh
cargo run -p servidor --release -- --puerto 7777 --nivel 1_1 --jugadores 4 --grabar partida.opgrab --municion
cargo run -p app --release -- --disco "<imagen>.cue" --servidor ws://127.0.0.1:7777
# navegador: http://127.0.0.1:8080/?servidor=ws://127.0.0.1:7777
```

La simulación es determinista, así que solo viajan los comandos: en cada paso el servidor toma el de
cada jugador y se lo manda a todos, y cada equipo da el mismo paso (lockstep). Quien entra con la partida
empezada recibe sus comandos y se pone al día reproduciéndolos. Cada 30 pasos los clientes mandan la
huella de su mundo y el servidor avisa en el registro si alguna no coincide («DESINCRONÍA»). La partida
del servidor (`--grabar`, que se escribe cuando se va el último jugador) es una grabación normal: se
reproduce con `replay`. Con `--municion` los jugadores empiezan con las armas cargadas. Lo que esto cambia respecto a jugar solo está en
[`docs/divergencias.md`](docs/divergencias.md#red).

**Reproducir grabaciones sin ventana** (`tools/replay`; la traza que escribe es la misma que la del
visor)

```sh
cargo run -p replay --release -- "<imagen>.cue" sesion.opgrab --traza traza.txt --comparar esperada.txt
cargo run -p replay --release -- todas "<imagen>.cue" grabaciones/   # cada X.opgrab con su X.traza
cargo run -p replay --release -- generar sesion.opgrab --nivel 1_1 --pasos 900 --semilla 1 --municion 1
cargo run -p replay --release -- generar combate.opgrab --nivel 1_1 --pasos 5400 --municion 1 --piloto "<imagen>.cue"
```

`todas` es la comprobación de regresión: reproduce cada grabación de la carpeta y la compara con su
traza (si falta, la escribe); dice el primer paso distinto y sale con código 1 si alguna cambia.
`generar` hace una grabación de comandos al azar para probar sin jugar a mano (dispara, apunta,
recarga y cambia de arma a veces; con `--municion 1`, con las armas cargadas). Con `--piloto`, el
jugador 0 no va al azar: la partida se simula sobre el disco mientras se graba y el jugador va a los
volúmenes de los guiones, del más cercano al más lejano, y dispara a los soldados que ve; así los
guiones crean soldados y la grabación recorre los combates. Las grabaciones y trazas no contienen datos
del disco.

Las grabaciones de regresión están en [`grabaciones/`](grabaciones): un paseo al azar por cada nivel de
la misión 1, uno con dos jugadores, una subida por cada escalera de mano, tres de combate al azar con las
armas cargadas (en 1_1, en 1_3 y con dos jugadores que se disparan y se matan con una granada) y cuatro
del piloto contra los soldados de los guiones: tres minutos en cada nivel de la misión 1, tres en el
primer nivel de cada una de las demás misiones y dos minutos en 1_1 con un segundo jugador al azar. Si un cambio altera alguna a propósito, se borra su `.traza` y
`todas` la vuelve a escribir.

**Extraer el disco** (hace falta la imagen propia del juego: `.cue`/`.bin` o `.iso`)

```sh
cargo run -p extract --release -- list   "<imagen>.cue"
cargo run -p extract --release -- export "<imagen>.cue" salida   # --filtro MSN1, --sin-video, --sin-crudos
```

`export` deja en `salida/disco/` cada archivo tal cual y en `salida/convertido/` lo convertido: TIM a PNG,
texturas y VRAM de cada nivel, sonidos a WAV, vídeos a fotogramas PNG y WAV, geometría a OBJ y escenas,
menús y ejecutables a texto y JSON. `salida/informe.txt` cuenta lo exportado por formato y lista los
fallos; si hay alguno, el código de salida es 1. Los formatos se describen en
[`docs/formatos.md`](docs/formatos.md).

**Comprobaciones antes de cada commit**

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
```

Las pruebas no abren ventanas: el renderer se prueba dibujando sobre una textura sin ventana. La red se
prueba en memoria (`crates/net/tests/lockstep.rs`: un servidor y varios clientes con retrasos, entradas
tardías y plazas heredadas acaban con el mismo mundo, también con los cuerpos de un mapa de partida) y con un servidor WebSocket local
(`platform::red`).

Con `OPENPATTERSON_DISC=<imagen>.cue`, `cargo test --release` también pasa todos los archivos del
disco por sus parsers (`crates/assets/tests/disco.rs`, unos 40 s), compara las tablas de senos y de raíces con
las del SLUS (`crates/sim/tests/disco.rs`), crea y avanza la partida de los 24 niveles de la campaña y
reproduce las grabaciones de `grabaciones/`, recorre los volúmenes de los guiones de cada nivel de la
campaña (y rompe sus objetos) hasta ganarlo y mata a un soldado oyendo los disparos (`crates/game/tests/disco.rs`), y lo dibuja sin ventana
desde su punto de inicio (`crates/app`). La ruta tiene que ser absoluta: las pruebas se
ejecutan desde la carpeta de cada crate. Sin la variable, esas pruebas se saltan: el repositorio no
contiene datos del disco.

## 11. Decisiones abiertas

- Licencia del código.
- Modelo de red para 8 jugadores. El prototipo de la fase 5 usa lockstep con un servidor que ordena los
  comandos y no simula: va bien porque la simulación es determinista, todo es una grabación y el
  servidor no necesita el disco. Le falta la predicción del movimiento propio (rollback sobre el
  estado serializable), que habrá que valorar con latencias reales.
- Formato de los paquetes de mods.
- Qué hacer con los vídeos y la música en la web (el usuario los aporta desde su disco).
- Alojamiento del servidor y de la web de búsqueda de partidas.
