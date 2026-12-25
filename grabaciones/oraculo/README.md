# Escenarios del oráculo

Cada escenario `nivel_F_L` es una partida de 1800 pasos en el nivel `F_L` jugada solo con el mando
(el piloto de `replay generar` pasado por el esquema 1, `--mando 1`), para que entre entera en el
nativo del decomp (`tools/nativo`) y se pueda comparar con el port paso a paso.

| Archivo | Qué es |
|---|---|
| `X.opgrab` | La grabación del port (`replay generar ... --mando 1`). |
| `X.nativo` | La traza del nativo con esa entrada, tomada a la salida de `Frame_Sync` (`--traza-tras-espera`, desde N3), filtrada (`oraculo filtrar`): solo números, solo los campos que vuelca el port (`g.g_TickCount`, `rand.semilla`, las estadísticas `g_Level*`, `jugador.obj`, `jugador.ctl` (el `PlayerCtl`: vista, mira, zum, munición, empujón y causa del último daño; desde T3) y `obj[H]` de soldados, perros, proyectiles, recogibles, explosiones y objetos del escenario). Ningún dato del juego. |
| `X.presentacion` | La presentación del nativo (`--presentacion`, `oraculo filtrar-presentacion`): por paso, el resumen de la tabla de ordenación, los encendidos de la SPU y cada `Sound_Play`. `replay oraculo` compara los sonidos con los del port (comparador P) y lo añade al `.estado`. |
| `X.estado` | Lo que da hoy `replay oraculo` para ese escenario (primera diferencia, primera de cada campo, objetos sin pareja). Se compara en cada pasada: si cambia, `replay oraculo` sale con 1. |
| `shell_X.nativo` | El volcado de `nativo_shell` con la entrada `shell_X.entrada`, filtrado (`oraculo filtrar-shell`): por fotograma de la shell, pantalla y elemento elegido como FNV-1a de su nombre, opción, misión y nivel que se lanzan, `g_ShellDone`, los botones que leyó el juego, el progreso y las opciones (`tools/nativo/FORMATO.md`, «Volcado») y si suena la voz del título. Los fotogramas iguales al anterior no se escriben. Sin `.opgrab`: el port repite esos botones (`oraculo::shell`). |
| `shell_X.entrada` | La entrada de `nativo_shell` (por fotogramas, `tools/nativo/src/entrada.rs`). |
| `shell_X.gt3` | Los triángulos de los actores del título que dibujó el nativo en cada paso (F8): cuántos y la huella FNV-1a de sus puntos, UV, colores, página y paleta (`oraculo filtrar-modelos`). Ningún dato del juego. |
| `shell_X.ot` | El resumen de cada tabla de ordenación que dibujó el nativo en cada paso (`--presentacion`, solo las líneas `@` y `ot`: cuántas primitivas de cada clase). Ningún dato del juego. |
| `shell_X.vuelta` | Si está, la shell arrancó como al volver de un nivel (`nativo_shell --vuelta`): el resultado del nivel y el progreso de antes; el port arranca igual (`oraculo::shell::vuelta`). |

## Comandos

Comparar el port con las trazas guardadas (no hace falta el nativo):

```text
cargo run --release -p replay -- oraculo <imagen.cue>                  # compara con X.estado
cargo run --release -p replay -- oraculo <imagen.cue> --actualizar 1   # reescribe X.estado
```

Regenerar un escenario (hace falta el nativo compilado; `ORACULO_TARGET` es el `CARGO_TARGET_DIR`
con el que se compiló `tools/nativo`, u `ORACULO_NATIVO` la ruta al ejecutable):

```text
replay generar grabaciones/oraculo/nivel_1_1.opgrab --nivel 1_1 --pasos 1800 --semilla 1 --piloto <imagen.cue> --mando 1
oraculo nativo <imagen.cue> grabaciones/oraculo/nivel_1_1.opgrab <carpeta fuera del repo>
oraculo filtrar <carpeta>/nivel_1_1.traza.txt grabaciones/oraculo/nivel_1_1.nativo
oraculo nativo <imagen.cue> grabaciones/oraculo/nivel_1_1.opgrab <carpeta> --presentacion 1
oraculo filtrar-presentacion <carpeta>/nivel_1_1.presentacion.txt grabaciones/oraculo/nivel_1_1.presentacion
replay oraculo <imagen.cue> --actualizar 1
```

`oraculo nativo` deja en la carpeta la entrada del nativo, la traza completa, el registro de
llamadas por paso y la cobertura; con `--vectores <lista>`, los vectores de las funciones de la
lista. `oraculo comparar <imagen> X.opgrab <traza> --llamadas <registro>` da además qué funciones
corrieron en el nativo en el paso de la primera diferencia.

## Niveles en que caía el nativo

Hasta N3, en `4_1`, `4_2`, `4_3`, `5_3` y `9_2` el nativo caía con la entrada (acceso indebido en
`Enemy_UpdateAttachments`, el mismo fallo que N2 vio en `5_2` y `8_1`): `Attachment_Fall` le pasa a
`Coll_WorldFloorAt` un `s32` donde escribe un `SVECTOR`, y en el x86 los 4 bytes de más pisaban un
registro guardado (`tools/nativo/parches/n3_marcos.txt`). Desde N3 sus `X.nativo` llegan a los 1800
pasos; los otros 17 escenarios regenerados con el nativo arreglado salen idénticos.

## La escalera de lado en LEVEL2P (F7)

`escalera_level2p_12_3.opgrab` es la grabación `dig_12_3` de T9 (`oraculo_moh\vectores_t9\dig_12_3`, hecha con el
nativo en el bucle; sin `.nativo` aquí): el jugador 1 sube de lado por una escalera desde el paso 627. La prueba
`escalera_de_lado_level2p` de `tools/oraculo/tests/t9_level2p.rs` compara su posición en los pasos 620 a 640 con la
del nativo (`jugadores.txt` de T9, copiada en la prueba).

## Apuntar (T3)

`apuntar_1_1`: la grabación de `nivel_1_1` con el jugador apuntando (R2) entre los pasos 60 y 700: mueve la mira
a los lados y arriba y abajo (con triángulo y la cruceta: mirar a ±127 es un botón, y sin triángulo la cruceta
no mira), la suelta, la centra con L3 y dispara. La hace el programa `apuntar` de
`oraculo_moh\t3\apuntar` (cambia los comandos de esos pasos de la grabación de `nivel_1_1`); su `.nativo` se saca
como el de los demás. Compara la mira (`crossX`, `crossY`, `crossRange`), el zum y la vista al apuntar.

`arma_fija_9_4`: 280 pasos de 9_4 en los que el jugador va hasta la ametralladora fija, la toca desde detrás
sin la acción (paso 172), se sube (240), gira y dispara. La hace el programa `fija` de `oraculo_moh\t3\fija`
con el nativo en el bucle (`iterar.py`): cada 30 pasos planea el tramo siguiente desde donde dejó el nativo al
jugador, para que los soldados (distintos desde el paso 1) no lo desvíen. Acaba antes de que el jugador muera
subido al arma: ahí el nativo se caía hasta T6 (`tools/nativo/tests/arma_fija.rs`). Compara el toque del arma (`lastHitBy` 0x1772) y la subida.

`arma_cabeceo_9_4` (T6): la de `arma_fija_9_4` con el jugador subido moviendo la vista arriba y abajo sin
triángulo: con la cruceta (pasos 242 a 261) y con el stick izquierdo al tope (262 a 279), que cabecean el arma
(`FixedGun_Update`, `CtlDigitalUpdate(pad, AXIS_PITCH, 0)` y `CtlAxisValueWith(pad, 0, 2, 0)`). La hace el
programa `cabeceo` de `oraculo_moh\t6\cabeceo`. La prueba `fixed_gun_update_cabeceo` de
`tools/oraculo/tests/t6_m05.rs` compara el cabeceo del arma y la altura a la que mira la cámara con sus vectores.

`apuntar_level2p_12_1`: la de `level2p_12_1` con el jugador 0 apuntando como en `apuntar_1_1` y, entre los pasos
630 y 690, con el stick izquierdo al tope y triángulo (el stick mueve la mira con triángulo o sin él:
`PlayerAxisWith`). La hace el mismo programa con `apuntar level2p_12_1.opgrab apuntar_level2p_12_1.opgrab andar`. En la partida a dos se compara
del `PlayerCtl` del jugador 0 solo la mira (`crossX`, `crossY`, `crossRangeX`, `crossRangeY`); la prueba
`mira_level2p` de `tools/oraculo/tests/t3_m01.rs` exige que sea igual en todos los pasos.

`apuntar_stick_1_1` y `lanzar_stick_1_1` (T3, E5): el stick izquierdo mueve la mira o la vista apuntando, sin
triángulo (`CtlAxisValueWith(pad, 0, 2, 1)`: el stick de andar con la configuración del cabeceo, que no lleva
botón).
- `apuntar_stick_1_1`: como `apuntar_1_1`, y entre los pasos 630 y 690 con R2 y el stick al tope, adelante y atrás
  (`PlayerAxisWith`, la mira móvil). La hace `apuntar nivel_1_1.opgrab apuntar_stick_1_1.opgrab stick`.
- `lanzar_stick_1_1`: 400 pasos de `nivel_1_1` quieto; cambia a la granada (círculo, paso 60), apunta (120 a 260)
  y, entre 150 y 230, el stick al tope (`PlayerAxisWithFlag`, el modo de lanzar). La hace
  `apuntar nivel_1_1.opgrab lanzar_stick_1_1.opgrab lanzar`.

La prueba `mira_stick` de `tools/oraculo/tests/t3_m01.rs` exige la mira y la vista (`crossX/Y`, `pitch`, `yaw`)
iguales en todos los pasos de las dos.

En el comando, ±127 es un botón y el stick al tope da ±126 (`mando::STICK_MAX`). Las dos de LEVEL2P llevaban el
stick al tope con triángulo como ±127: `apuntar ENTRADA SALIDA migrar` las pasó a ±126, con la misma entrada del
nativo (`oraculo entrada` da los mismos bytes), así que sus `.nativo` no cambian.

## La partida a dos (N3)

`level2p_12_1`: dos jugadores en el primer mapa de LEVEL2P (`12_1`, el escenario 5 de la shell), 1800
pasos de mando. `oraculo nativo` la corre en `nativo_level2p` (junto a `nativo_level` en el
`ORACULO_TARGET`) con los dos mandos en el mismo archivo de entrada (el 2 tras `|`) y las opciones de
la partida de la grabación (`--escenario`, `--personaje1`, `--personaje2`, `--limite`, `--armas`;
sin límite en el port, la opción 0 en el nativo). El port solo vuelca el jugador 0: el 2 no se
compara todavía.

## La shell (N3, T10)

Cada `shell_X` compara el estado de los menús, el progreso y las opciones fotograma a fotograma
(`g_ShellFrame`); los vídeos acaban al momento en los dos lados (el nativo no decodifica STR:
`tools/nativo/README.md`) y la tarjeta de memoria empieza vacía. Desde el arranque: `shell_1_1` (los vídeos de
EA, DWI y MOH, START en el título, el vídeo de la misión y las tres páginas del informe hasta lanzar
1_1), `shell_opciones` (opciones, sonido y créditos), `shell_guerra` (sala de guerra, condecoraciones,
cargar), `shell_titulo` (el vídeo de espera y la opción 3) y `shell_enigma` (F4: las contraseñas, con el
teclado arriba y abajo, borrar, una mala, ocho buenas y los créditos del equipo a los que lleva la de
todas; la entrada la hace `gen.py` de `oraculo_moh\f4`). Desde la vuelta de un nivel
(`shell_vuelta_*`, con su `.vuelta`): continuar, repetir, la pregunta de salir, el nivel incompleto, el
abandonado, el último de una misión (1_3), el 8_2, una medalla de misión, las de la campaña, el registro
de misiones y guardar. `shell_vuelta_galeria` (F5) abandona un nivel con las series 2, 4, 6 y las de las dos
medallas abiertas y recorre la galería: las diapositivas de la serie 1 (sin cambiar de serie), las diez de la 7,
los vídeos de una misión y de las dos medallas, las diapositivas que no valen, las vueltas de las series y la
vuelta al título (la entrada la hace `gen.py` de `oraculo_moh\f5`); su volcado trae además la serie y la
diapositiva (`galeria`, `diapositivas`, `diapositiva`) y la prueba `f5_galeria` de `tools/oraculo` la compara.
`shell_nombre` (F6, desde el arranque) y `shell_vuelta_nombre` (F6, 1_1 ganado sin nombre: `con_nombre 0`) guardan
sin nombre desde la sala de guerra y desde el fin de misión: la pantalla del nombre con las flechas, aceptar sin
letras, once letras, borrar, el triángulo, un nombre aceptado y guardar ya con nombre (las entradas las hace
`gen.py` de `oraculo_moh\f6`); sus volcados traen el nombre (`nombre`, `con_nombre`, `tecleado`, `largo`,
`desde_mision`) y la prueba `f6_nombre` de `tools/oraculo` los compara.
`mando_0_1_1`, `mando_2_1_1`, `mando_3_1_1`, `mando_4_1_1` y `mando_level2p_12_1` (F7) son `apuntar_stick_1_1`,
`apuntar_1_1` y `apuntar_level2p_12_1` con otros esquemas y opciones del mando, recortadas antes de donde la de
base se separa del nativo por otra cosa: `oraculo mando <grabación> <salida> --esquema N --invertir 1 --zoom 1
--pasos 400` (lo que no cabe en los botones del esquema pasa a lo que dan los botones más parecidos). El oráculo le
pasa al nativo las opciones de la grabación (`--esquema`, `--invertir`, `--ayuda`, `--rapida`, `--zoom`); la prueba
`f7_mando_nivel` exige que ningún campo del jugador difiera.
`shell_mando` y `shell_mando2` (F7, desde el arranque) recorren las pantallas del mando: con un mando digital, el
esquema (cambiado y dejado como estaba, y aceptado), las filas y el jugador 2 sin su mando; con el mando 1
analógico y el 2 digital, el jugador 2 con su mando, la calibración de los dos sticks (posiciones buenas y malas,
SELECT, el triángulo y la izquierda del stick que queda por leer) y la salida sola al volverse digital el mando 1
(las entradas las hace `gen.py` de `oraculo_moh\f7`). Sus volcados traen los dos mandos (`mando2`, `conectados`,
`tipos`, `sticks`), que el port repite, y el control (`jugador`, `control`, `calibracion`, `calib`), que se compara;
la prueba es `f7_mando` de `tools/oraculo`.
Desde F8, los volcados traen `cuenta_titulo` y `titulo` (`g_TitleCount` y `g_TitleVariant`), que se comparan en
todas, y cada `shell_X.gt3` (de las que pasan por el título) los triángulos de los actores del nativo por paso:
cuántos y su huella (`oraculo filtrar-modelos` de la presentación de `nativo_shell`, sin los datos del disco), que
`replay oraculo` compara con los del port (sección `actores` del `.estado`). `shell_modelos` (desde el arranque,
`mtitle2`) y `shell_vuelta_titulo1` (al volver de un nivel con `cuenta_titulo 0x10`: `mtitle1`) recorren el cursor
del título entran y salen de opciones y esperan al vídeo
de demostración (las entradas las hace `gen.py` de `oraculo_moh\f8`); la prueba es `f8_modelos`.
`shell_pmeval` (F9) vuelve de 1_1 ganado y se queda en la evaluación de fin de misión sin tocar nada; su
`shell_pmeval.ot` (las líneas `@` y `ot` de la presentación) dice cuántos `POLY_FT4` dibuja el nativo en cada paso
(33: las imágenes de la pantalla, las cifras de los números y el «0» suelto de `m_pmeval_dummy_numbers`), y la
prueba `f9_pantallas` de `tools/oraculo` exige que el port dibuje las mismas imágenes.
`shell_dos_partida`, `shell_dos_titulo` y `shell_dos_guerra` (F10b, desde el arranque) son de los dos mandos: la
primera va del título al nivel por las tres pantallas de dos jugadores (`m_play` sin el mando 2, con su aviso y su
negativa; los personajes, fijados, soltados y negados; todas las opciones; y empezar con el START del 2); la segunda
prueba lo que el título deja al 2 y lo mueve todo con los sticks de los dos; y la tercera, lo que le dejan la sala de
guerra y las misiones. `shell_vuelta_dos` (`modo 2`) vuelve de una partida a dos a `m_play` con lo elegido, pasa por
todas y la lanza otra vez. Las entradas las hace `gen.py` de `oraculo_moh\f10b`; los volcados traen `limite`, `armas`,
`escenario`, `personajes`, `fijados`, `marcados`, `jugar` y `razon_dos`, y la prueba es `f10_dos`.
`shell_tarjeta` (F13, desde el arranque, grabada con `--tarjeta-falla 5,7`) guarda tres partidas, sustituye una (antes
dice que no), elige una línea libre en cargar, carga con un fallo y sin él, y acaba con un fallo al guardar;
`shell_vuelta_tarjeta` guarda tras una misión y vuelve sola, y `shell_vuelta_trucos` recorre la pantalla de trucos con
cinco ganados. Las entradas de las dos primeras las hace `gen.py` de `oraculo_moh\f13`. Desde F13 todos los volcados de la shell
traen lo que cada pantalla tiene oculto y deshabilitado, y la prueba `f13_tarjeta` lo exige igual en todas. Regenerar una:

```text
nativo_shell --pasos N --entrada grabaciones/oraculo/shell_X.entrada [--vuelta grabaciones/oraculo/shell_X.vuelta] --volcado <carpeta>/shell.vol
oraculo filtrar-shell <carpeta>/shell.vol grabaciones/oraculo/shell_X.nativo
oraculo shell <imagen.cue> grabaciones/oraculo/shell_X.nativo [grabaciones/oraculo/shell_X.vuelta]
```

Con los actores, además `--presentacion <carpeta>/shell.pres` en `nativo_shell` y:

```text
oraculo filtrar-modelos <carpeta>/shell.pres grabaciones/oraculo/shell_X.gt3
oraculo modelos <imagen.cue> <carpeta>/shell.vol <carpeta>/shell.pres [grabaciones/oraculo/shell_X.vuelta]
```
