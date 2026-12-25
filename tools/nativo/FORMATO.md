# Formatos de salida del nativo (fase N2)

Todos son texto UTF-8 con una línea por dato, pensados para compararlos con `diff` y para que los lea otra
herramienta (la del port, fase O2). Los nombres de los campos no se escriben a mano: salen de las tablas que el script
de compilación genera desde clang (`build/generador.rs` → `gen/tipos.c`, `gen/funciones.c`; `src/tablas.rs` las lee).
Si el decomp cambia una estructura, el formato la sigue solo.

| Opción | Archivo | Qué es |
|---|---|---|
| `--traza ARCHIVO` | traza por paso | el estado del juego al final de cada paso lógico |
| `--llamadas ARCHIVO` | registro de llamadas | cuántas veces se llamó cada función en cada paso |
| `--cobertura ARCHIVO` | cobertura | cada función con sus llamadas y el primer paso en que corrió |
| `--vectores LISTA --vectores-dir DIR` | vectores por función | entradas, salida y efectos de las llamadas a esas funciones |
| `--ubsan ARCHIVO` | UBSan (modo `ubsan`) | cada sitio de comportamiento indefinido (UBSAN.md) |
| `--bajas ARCHIVO` | accesos bajos | lecturas y escrituras en la memoria baja, por función e instrucción |
| `--png PASO:DIR` | imagen | la pantalla y la VRAM en ese paso (`paso_N.png`, `paso_N_vram.png`) |

## Cuándo se escribe: el paso lógico

Con `--traza-tras-espera` (fase N3) el punto es la salida de `Frame_Sync` (`parches/n3_tras_espera.txt`): tras el
trabajo de fondo de la espera al VSync, donde se atienden los mensajes de los guiones (`Frame_IdleStep`:
`MsgSys_ProcessNextMessage`) y la cola de aparición (`SpawnQueue_Step`). Así lo que hacen los guiones sale en el mismo
paso que en el port, que los corre dentro del paso. `g_TickCount` no cambia en `Frame_Sync`: el bloque lleva el mismo
número. En el nativo `Frame_IdleWork` (`MsgSys_ProcessPendingMessages`, `SpawnQueue_Flush`) no corre nunca: cada
`VSync(-1)` hace pasar un VSync y el fotograma siempre llega tarde a la espera (README, «Riesgos» del informe N3).

El punto de volcado es la entrada de `Frame_Sync` (parche `parches/n2_fotograma.txt`); en la shell, cada vuelta de
`shell_entry` tras contar `g_ShellFrame` (`parches/shell.txt`). Frame_Sync es lo primero que
hace cada vuelta de `MainLoop` al acabar un fotograma: ya han corrido los pasos de objetos, `DrawFrame` y
`Sound_Update`, y aún no se ha esperado al VSync. `nat_fin_fotograma()` solo lee.

Se escribe un bloque si cambió `g_TickCount` desde el anterior, o si apareció o desapareció el jugador. Un fotograma
puede avanzar más de un paso (Frame_Sync reparte los VSync de espera): en 1_1 el primer bloque es el paso 1 y el
siguiente el 3, y eso es del juego (README, «Pendiente de N1»).

## Volcado (`--volcado`)

Una línea por cada paso nuevo (`nat_tick`), una de inicio al aparecer el jugador (`inicio vsync=… salida=…`) y una de
fin (`fin <motivo> vsync=…`). Todos los números en hexadecimal de 8 cifras.

- LEVEL: `paso=… semilla=… pos=X,Y,Z salud=…` (o `sin_jugador`); `semilla` es la de `rand` de PSY-Q.
- LEVEL2P: lo mismo y `pos2=X,Y,Z salud2=…` (o `sin_jugador2`) del jugador 2 (`g_pPlayerObj2`).
- Shell (`c/shell/arranque.c`), un estado de los menús por fotograma (`g_ShellFrame`):

  ```text
  paso=00000177 semilla=9CFBAE39 menu=m_movie_b1 cursor=00000000:m_i_b1 opcion=FFFFFFFF lanzar=00000001
    mision=00000000 nivel=00000000 dificultad=00000000 hecho=00000000 opciones=AF35FC3B mando=00000000
    musica=00000004 efectos=00000004 estereo=00000000 fondo=00000000 en_curso=00000000 niveles=00000000
    medallas=00000000 trucos=00000000 activos=00000000 abiertos=0000007F escenarios=0000001F totales=397A9E35
    misiones=E162AA85 sin_guardar=00000000 razon=00000004 nota=00000000 voz=00000000 galeria=FFFFFFFF
    diapositivas=00000001 diapositiva=00000001 nombre=6E6F6E616D650000000000 con_nombre=00000000
    tecleado=0000000000000000000000 largo=00000000 desde_mision=00000000
  ```

  (en una sola línea) `menu`: el nombre de `g_pCurMenu` (`-` si aún no hay); `cursor`: `id:nombre` del elemento
  elegido (`menu->cur`); `opcion`: el índice (`MenuImage.index`) de la opción actual del elemento, o `FFFFFFFF`;
  `lanzar`, `mision`, `nivel`: `g_LaunchMode`, `g_LaunchMission` y `g_LaunchLevel` (`Game_SetLaunch`, lo que se pasa a
  LEVEL); `dificultad`: la de `g_GameOpts`; `hecho`: `g_ShellDone` (1 al lanzar); `opciones`: FNV-1a de 32 bits de los
  0x780 bytes de `g_GameOpts` (opciones y progreso guardado); `mando`: `g_PadBits1`, los botones del mando 1 que leyó
  `Pad_Update` en ese fotograma. Después, el progreso y las opciones campo a campo (lo que el port lleva en su
  `Progreso`): `musica`, `efectos`, `estereo`, `fondo` (`musicVolume`, `sfxVolume`, `sfxStatus`, `ambienceOnly`),
  `en_curso` (`curMission`), `niveles` (el `g_Missions[i].level` de las 8 misiones, una cifra hexadecimal cada una),
  `medallas`, `trucos`, `activos`, `abiertos`, `escenarios` (`medals`, `cheats`, `cheatsOn`, `unlocked`, `mpStages`),
  `totales` (FNV-1a de los totales: `shots`, `hits`, `hitsTaken`, `propsBroken`, `kills`, las siete zonas,
  `weaponKills[13]`, `evalPicNew` y `medalCode`, 4 bytes cada uno), `misiones` (FNV-1a de `GameOpts.mis`: por nivel la
  munición, 13 de 2 bytes, la nota en 2, la salud y si está abierto en 4; tras los cuatro niveles, `done` y `played`
  en 4), `sin_guardar` (`g_UnsavedProgress`), `razon` (`g_LevelExitReason`), `nota` (`g_OverallRating`) y `voz`
  (`g_VoiceStatus[g_TitleVoiceChan]`, el byte que lee el título tras la opción 3). Desde F5, la galería: `galeria`
  (`GalleryData.set` de `m_gallery`, la serie elegida; `FFFFFFFF` sin serie o sin la pantalla), `diapositivas` y
  `diapositiva` (`g_SlideSet` y `g_SlideIndex`). Desde F6, el nombre: `nombre` (los 0xB bytes de `GameOpts.name`,
  dos cifras hexadecimales cada uno, en orden), `con_nombre` (`g_PlayerNamed`), `tecleado` y `largo` (`g_PNameText`,
  0xB bytes como `nombre`, y `g_PNameLen`, de la pantalla del nombre) y `desde_mision` (`g_SaveFromMission`). Desde
  F7, el mando: `mando2` (`g_PadBits2`), `conectados` (`g_PadBufN[0] == 0`, un nibble por mando, el 1 abajo),
  `tipos` (`g_PadType` de los dos, igual: 0 digital, 1 analógico, 2 DualShock, 3 ninguno), `sticks` (8 bytes:
  izquierdo x e y y derecho x e y del 1 y luego del 2, como los deja `Pad_Update`), `jugador` (`g_CurPlayer`),
  `control` (los 0x34 bytes de `g_GameOpts` de `p1InvertY`, 0xDC, a `p2Config`, 0x10C), `calibracion` (los 0x14
  bytes de 0x114 y los 0x14 de 0x129: las calibraciones de los dos sticks de cada jugador, sin `p2DualShock`) y
  `calib` (`g_CalibStep`, `g_CalibStick` en el nibble siguiente y `g_CalibLeaving` en el otro). Desde F8, el título:
  `cuenta_titulo` (`g_TitleCount`: lo suman cada `TitleMenu_Create` y cada flanco de un botón en `Pad_Update`) y
  `titulo` (`g_TitleVariant`, 1 o 2: `mtitle1` o `mtitle2`). Desde F10b, las pantallas de dos jugadores: `limite`,
  `armas` y `escenario` (`g_MultLimit`, `g_MultWeapons`, `g_MultStage`), `personajes` (`g_MultChar1` en los 16 bits de
  abajo y `g_MultChar2` en los de arriba), `fijados` (`g_UniformLocked1` y `g_UniformLocked2`, un nibble cada uno),
  `marcados` (la opción de los dos elementos de `m_uniform`, como `personajes`; 0 sin la pantalla), `jugar` (el bit i,
  si se ve la imagen i del fondo de `m_play`: 3 a 8, el ventilador; 9 y 10, el aviso; 0 sin la pantalla) y `razon_dos`
  (`g_MultExitReason`). Desde F13, las pantallas de guardar y de cargar, con ceros fuera de ellas y hasta que entran:
  `tar_paso` (`g_SaveStep` o `g_LoadStep`), `tar_mensaje` (`g_SavePrompt`), `tar_lista` (`g_SaveListOn`), `tar_elegida`
  (`g_SaveSlot`), `tar_esperas` (`g_SaveStepDelay` en los 16 bits de abajo y `g_SaveDelay` en los de arriba) y
  `tar_lineas` (FNV-1a de las quince líneas, 10 bytes de nombre y 4 de número; 0 sin la lista a la vista); y de
  cualquier pantalla, `deshabilitados` y `ocultos` (el bit i, el elemento i: `MenuItem.disabled` y `hidden`) e `imagenes`
  (FNV-1a de `MenuImage.hidden`, un byte por imagen, del fondo y luego de cada elemento). Los volcados de antes no los
  traen y entonces no se comparan.

  La línea del fotograma `n` se escribe en el primer VSync tras contar `g_ShellFrame` (`src/sistema.rs`, `tick`): de
  ordinario el de `Gfx_EndFrame`, ya hecho el `Menu_RunFrame` del fotograma, así que su estado es el que deja el
  fotograma `n` y su mando, el que leyó. Un vídeo espera al VSync mientras se reproduce, antes de que
  `MovieMenu_OnCommand` elija la pantalla siguiente: esa línea aún tiene la pantalla del vídeo. En los nombres, los
  espacios y lo no imprimible van como `_`. `tools/oraculo` (`oraculo::shell`) repite esos botones en la shell del port
  y compara.

  Con `--vuelta ARCHIVO`, la shell no arranca como al encender sino como al volver de un nivel (`nat_shell_vuelta`): una
  partida nueva (`Opts_SetDefaults`, `Opts_NewGame`) con el progreso pedido y, en las globales del SLUS que llena LEVEL,
  el resultado del nivel (`g_LevelResult`, las estadísticas `g_Level*`, `g_LevelExitReason`) y lo lanzado
  (`g_LaunchMode`, `g_LaunchMission`, `g_LaunchLevel`). El archivo tiene una línea «clave valor» por dato (`#`
  comenta; decimal o `0x` hexadecimal): `mision` y `nivel` (desde 0, índices de `g_Missions`), `razon` (0 ganado, 1
  abandonado desde la pausa), `modo` (1 campaña, 2 partida a dos), `completo`, `salud`, `objetivos`, `cumplidos`, `disparos`, `aciertos`,
  `recibidos`, `rotos`, `bajas`, `parte.P` (los golpes en la pieza P del enemigo, 0-16), `bajas_arma.I` y `municion.I`
  (arma I, 0-12), y el progreso de antes: `medallas`, `trucos`, `codigo_medalla`, `guardado` (`g_SaveDone`),
  `sin_guardar`, `con_nombre` (`g_PlayerNamed`), `cuenta_titulo` (el `g_TitleCount` que dejó la shell antes del nivel;
  sin él, el del SLUS, 1), `nota.S.L` y `abierto.S.L` (ranura S de `GameOpts.mis`, nivel L),
  `jugada.S`, `hecha.S` y `nivel_de.M` (`g_Missions[M].level`). De la partida a dos: `limite`, `armas`, `escenario`,
  `personaje.J` (0 y 1) y `razon_dos` (`g_MultExitReason`, que `Shell_Init` repone con `modo 2`). Las claves están en `src/principal.rs` (`VUELTA`).

## Traza (`--traza`)

```
# traza del nativo v1 mision=1 nivel=1 dificultad=1 semilla=0
@ 1
rand.semilla=2359694016
g.g_TickCount=1
+ jugador.obj
jugador.obj.handle=196610
jugador.obj.pos.x=-850788352
...
@ 3
rand.semilla=...
jugador.obj.updateStamp=3
- obj[00070006]
```

- `# traza del nativo v1 ...`: versión del formato y lo que se pidió por la línea de órdenes (`semilla` es la de
  `--semilla`, no la de rand).
- `@ N`: empieza el bloque del paso `N` (`g_TickCount`).
- `rand.semilla=`: la semilla del `rand` de PSY-Q (`seed = seed * 1103515245 + 12345`, devuelve
  `(seed >> 16) & 0x7FFF`), sin signo, en cada bloque.
- `clave=valor`: un campo hoja que cambió desde el bloque anterior (comparación byte a byte). El primer bloque lleva
  todos. Enteros en decimal con su signo, según el tipo del campo; campos de bits ya extraídos; tablas campo a campo
  (`chan[1].frame`).
- `+ región` / `- región`: la región aparece o desaparece. Al aparecer se escriben todos sus campos.

### Regiones

| Región | Qué es |
|---|---|
| `g.<global>` | cada global de datos del juego de 4 KiB o menos, salvo las de la lista `FUERA` |
| `jugador.obj`, `jugador.ctl` | el `Obj` de `g_pPlayerObj` y su `PlayerCtl`, enteros |
| `obj[HANDLE]`, `obj[HANDLE].ctl` | cada objeto de la lista `g_pObjectList` salvo el jugador, por su handle en hex, y su control con el tipo que le toca (abajo) |
| `ent[i]` | cada `Entity` de `SceneCtl.entityList` (las entidades del nivel: disparadores, guiones, objetivos) |

El estado del nivel y los objetivos están en las globales (`g_LevelFlags`, `g_LevelResult`, `g_ObjectiveCount`,
`g_ObjectiveDone`, `g_bPrimaryObjectivesComplete`, `g_LevelKills`…). Los guiones corren sobre objetos y entidades:
su estado está en el `ctl` de cada objeto y en las banderas de cada `ent[i]`.

El tipo del `ctl` de un objeto sale de su `onUpdate`: se busca el prefijo de la función (`Enemy_Update` → `Enemy`) en
la tabla `nat_clases_ctl` (sacada de los comentarios «la reserva Obj_Create en X_Create» de `level.h`); si no está, se
prueba `<Prefijo>Ctl`. Los `Powerup_*` de LEVEL2P (`Powerup_Update`, `Powerup_UpdateFalling`,
`Powerup_UpdateHidden`) son de los recogibles que crea `Pickup_Create`: su `ctl` es el `PickupCtl`. Sin tipo conocido
no se escribe el `ctl`.

Globales que no entran (`FUERA`, en `src/traza.rs`): `g_SectorBuf` (búfer del CD), `g_PrimNext` (puntero de
primitivas), `g_GteSaveStack` y `g_GteSaveTop` (pila del GTE), `g_LastVSync` (reloj del arnés), `g_DrawCtx` (contexto
de dibujo), `g_VisNodes`, `g_NumVisNodes`, `g_VisMask0`, `g_VisMask1` (visibilidad, del dibujo) y `g_HeapFree`. Cambian
cada fotograma sin ser lógica del juego, o dependen del arnés.

### Punteros

Un campo puntero se escribe por lo que señala, para que dos ejecuciones o dos programas (nativo y port) se puedan
comparar aunque las direcciones x86 cambien:

| Forma | Qué es |
|---|---|
| `0` | nulo |
| `&Funcion` | una función del juego o del SDK (por la tabla de funciones) |
| `obj[H]`, `obj[H]+0xOFF` | dentro de un objeto vivo (handle `H`) |
| `ram:800XXXXX` | otra dirección de la RAM de la consola |
| `scratch:1F80XXXX` | el scratchpad |
| `x86:XXXXXXXX` | memoria del arnés (no es del juego; solo en los vectores, para argumentos en la pila) |

## Registro de llamadas (`--llamadas`)

Necesita el modo normal (`-finstrument-functions-after-inlining`, `-fno-inline`). Una línea por paso:

```
1: InitHeap=2 LoadOverlayFile=1 CdLoadFile=2 ...
3: Obj_UpdateAll=2 ...
```

`N:` es el paso (`g_TickCount` al escribir) y detrás cada función que corrió desde la línea anterior con sus veces, en
el orden de la primera llamada. Las funciones del SDK interpretadas cuentan por su envoltorio. Apagarlo no cambia
nada: el gancho corre siempre y solo cuenta (las trazas son iguales con y sin `--llamadas`, prueba
`tests/nivel_1_1.rs`).

## Cobertura (`--cobertura`)

```
# función	veces	primer_paso	dónde
Abs	0	-1	src/level/ai_sight.c:90
AddPrim	12	1	SDK 0x8001DD10
```

Todas las funciones de la tabla, con las llamadas totales y el primer paso (`-1`: no corrió). `dónde` es el
archivo y la línea del decomp, o `SDK 0x...` para las del SDK.

## Vectores por función (`--vectores LISTA`)

`LISTA` es un archivo con un nombre de función por línea (`#` comenta). Para cada una se escribe `DIR/<función>.txt`
con sus primeras `--vectores-max` llamadas (20 por omisión) **distintas**: dos llamadas son la misma si coinciden los
argumentos y lo que señalan (hash FNV), así que no se repiten las de cada fotograma.

```
# Obj_Create src/level/objects.c:754 firma: p.Obj createFlags:s32 ctlSize:s32 ... objDef:p.ObjDef
llamada 1 paso=0
  desde Scene_Create
  arg createFlags:s32=0
  arg objDef:p.ObjDef=0
  *objDef.<campo>=...
  vuelve=ram:801693E0
  despues *objDef.<campo>=...
  mem g_HeapSerial (ram:80039D70): 196608 -> 262144
  mem g.g_ObjectTable[0]: 0 -> ram:801693E0
  mem obj[00010000].pos.x: 0 -> 1234
```

- La cabecera da el nombre, dónde está y la firma (`retorno arg:tipo ...`, códigos de `include/gen.h`: `v`, `s8`…`u64`,
  `f32`, `p`, `p.Estructura`, `fp` puntero a función, `r.Estructura.tam` estructura por valor).
- `llamada N paso=P`: el número de la llamada guardada y el paso.
- `desde`: la función que llama (por la dirección de vuelta).
- `arg`: cada argumento con su tipo; si es un puntero a una estructura conocida, detrás van sus campos antes de la
  llamada (`*arg.campo=`).
  Si es un `Obj`, también los campos de sus piezas (`*arg.parts[i].campo=`, las `numParts`, hasta 64), antes de
  la llamada.
- `*arg[0..32]=XX XX …`: de un puntero sin tipo de estructura (`p`, o `p.` de un tipo simple), sus primeros 32 bytes
  en hexadecimal, si se pueden leer (fase N3).
- `gte rot=… tras=… luz=… color=… fondo=… ofs=X,Y h=…`: los registros de control del GTE al entrar (fase N3): las
  matrices de rotación, luz y color (3×3 en 1.3.12, por filas: `R11,R12,R13,R21,…`), la traslación y el color de
  fondo, el desplazamiento de pantalla (`OFX`, `OFY`, 16.16) y la distancia `H`. `despues gte …` da lo mismo al
  volver, si cambió.
- `vuelve=`: el valor devuelto (`eax`, o `edx:eax` en 64 bits). `(no vuelve antes de acabar el programa)` si la
  función no volvió.
- `despues`: los campos de las estructuras de los argumentos que cambiaron.
- `mem`: cada palabra de la RAM (2 MB) o del scratchpad que cambió durante la llamada (incluidas las llamadas que hizo),
  con su nombre: objeto y campo, global, símbolo del decomp (`nombre+off`) o la dirección. Como mucho 300 líneas; si
  hay más, la última es `mem ... (N cambios más)`.

Lo que se añade para las funciones de animación (fase T4):

- De un `Obj`: su `render` (hojas, y la pose: `*o.render.def.id`, `*o.render.jointPos[i]=x,y,z`, `*o.render.pose[i]`,
  `prevPose[i]` y `poseBuf[i]=x,y,z,w`, las `numJoints`, hasta 64), su `ai`, los canales (`chan[j].anim` con sus hojas,
  `chan[j].trig[i]` de los `numTriggers`), los disparadores del modelo (`def.firstAnim`, `def.numTriggers`,
  `def.triggers[i]`, `def.anims[k].chance`), `def.id` y, de cada llamada a subrutina, el programa
  (`chan[j].calls[k].prog`: el primer `AnimDef` con ese `cmds` y ese `numCmds`; −1 si no hay; hasta 1024 programas).
- De un `ObjDef`: `*def.triggers[i].flags` y, de cada programa, `*def.anims[k].classes`, `chance`, `numCmds` y
  `*def.anims[k].cmds=` con sus palabras en hexadecimal separadas por espacios.
- De un `RenderObj` suelto: su pose, como en el `render` de un `Obj`.
- `Pose_Unpack`: `*src.w=` las palabras empaquetadas y, después, `*dst[i]=x,y,z,w`. `inl_Slerp*`, `Pose_SlerpQuarter`
  y `Pose_Blend`: `*pa[i]`, `*pb[i]` y, después, `*pd[i]`. `RenderObj_UnpackPose`: después, `*dst[i]`.
- Si devuelve un puntero a una estructura conocida, sus campos (`*vuelve.campo=`).

Con `--vectores-ctl` (fase T5), de cada `Obj` también su `ctl` (`*o.ctl.campo=`), con el tipo de la creadora de su
`onUpdate` como en la traza (`Enemy_Update` -> `EnemyCtl`): el disparo, los acoples, el polvo y la sangre de los
soldados; de lo que suelta un jugador en LEVEL2P (`onTouch` `Powerup_OnTouchDrop`), también los campos propios de su
`DropCtl` (`*o.ctl.drop.campo=`: la munición y la ranura de sus cuatro armas). Con `--vectores-jugador`, en cada llamada, antes, también los campos del `Obj` del jugador
(`*g_pPlayerObj.campo=`, sin sus piezas, su animación ni su `ctl`). Con `--vectores-pasos A-B`, solo las llamadas de
los pasos A a B: el número de llamada sigue contando desde 1 dentro del tramo.
- Las órdenes `AnimCmd_*` que no reciben el objeto llevan el del canal en curso (`g_AnimChan`, `g_AnimChanIdx`) como
  `arg obj:p.Obj`, y `AnimCmd_Null49` también la orden (`arg op:p.AnimOp`).

Las funciones del SDK interpretadas llevan como argumentos `a0`-`a3` y como vuelta `v0`.

## Presentación (`--presentacion`, fase N3)

Por paso (el bloque `@ paso` se escribe en el mismo punto que la traza; reúne lo de los fotogramas desde el anterior):

```text
# presentación del nativo v1 programa=nativo_level
@ 50
ot n=457 F4:16 FT4:2 G4:8 GT3:414 MODO:1 TILE:3 TILE1:13
  TILE 0,0 320x240 rgb=000000
  SPRT16 12,200 uv=1020 rgb=808080
spu voz=0 dir=01010 tono=0800 vol=12288,12288
sonido banco=0 muestra=24 vol=65536 vol_azar=0 tono=32768 tono_azar=13108 bucle=0 alcance=0 banderas=0
```

- `ot`: cada `DrawOTag`, con el número de primitivas y cuántas de cada clase (por el código de la GPU: `F3`, `FT3`,
  `F4`, `FT4`, `G3`, `GT3`, `G4`, `GT4`, `LF`/`LFP`/`LG`/`LGP` líneas, `TILE`, `TILE1` (punto), `SPRT8`, `SPRT16`
  (rectángulos y sprites de tamaño libre van como `TILE` y `SPRT16` según su código), `MODO` (E0-E4), `OTRA`).
  Debajo, sangradas, las primitivas de pantalla (rectángulos y sprites): posición, tamaño, coordenadas de textura y
  color. En `nativo_shell` (desde F8), también cada `POLY_GT3` (los modelos de los actores del título), en el orden
  de dibujo: `GT3 #k c=34 x0,y0 x1,y1 x2,y2 uv=U0,U1,U2 rgb=C0,C1,C2 tpage=P clut=L`, con `k` su orden en la tabla,
  `c` el código (0x36, semitransparente), las UV como `u | v << 8`, los colores como `r | g << 8 | b << 16` y la
  página y la paleta de la primitiva. `oraculo modelos` los compara con los del port (`oraculo::modelos`); `oraculo
  filtrar-modelos` deja de ellos cuántos hay en cada paso y su huella, sin los datos del disco.
- `spu`: cada voz que se enciende (`SpuSetKey`): voz, dirección en la RAM de sonido, tono (4.12) y volumen.
- `sonido`: cada llamada a `Sound_Play` (`parches/n3_sonido.txt`) con sus argumentos menos el objeto.
- `voces` (desde F15, `parches/f15_voces.txt`): lo que pide a las voces cada jugador (`jugador=1` o `2`), en su orden:
  `voces jugador=1 banco=2 muestra=1`, un `Sound_Play` desde él que encuentra voz, o `voces jugador=1 apaga=10`, un
  `Sound_FadeOutObj` sobre él. Lo compara `tools/oraculo/tests/f15_voces.rs`; `oraculo filtrar-presentacion` las quita.

`tools/oraculo` (`oraculo presentacion`, módulo `presentacion`) compara los `sonido` con los que pide el port en cada
paso (`Mundo::sonidos`). El port no tiene tabla de ordenación ni SPU: de esas dos solo se da el resumen del nativo.

## Pausa (`--pausa`, fase T1)

Con `parches/t1_pausa.txt`, `Level_Run` llama a `Pause_Update` a través de `nat_Pause_Update`, que antes lee lo
mismo que ella de los mandos y después apunta una línea por llamada:

```text
fotograma vuelve | start lados cruz cruz_abajo analógico lateral giro | pausa confirmar continuar no sostenida armada espera lateral_previo giro_previo | sonidos
```

`fotograma` es el de 30 Hz; `vuelve`, lo que devolvió (1: salir del nivel). `start`, `lados` y `cruz` son pulsaciones
(`PAD_PRESSED` de START, izquierda o derecha y X); `cruz_abajo`, X sostenida; `lateral` y `giro`, `CtlAxisValue` de
`AXIS_STRAFE` y `AXIS_YAW`. A la derecha, `g_Paused`, `g_PauseConfirm`, `g_PauseResumeSel`, `g_PauseNoSel`,
`g_PauseKeyHeld`, `g_PauseStartArmed`, `g_PauseStartDelay`, `g_PauseStrafePrev` y `g_PauseYawPrev` al volver.
`sonidos` (desde la v2, fase F3): los `Sound_Play` de la llamada, cada uno `muestra:volumen:tono` (del banco 0), o
`-` sin ninguno.

## Handles caducados (`parches/t1_handles.txt`, fase T1)

`ObjFromHandle` e `inl_ObjFromHandle` no miran la generación del handle. El parche apunta en el registro
(`--registro`) cada vez que un handle caducado da el objeto nuevo de su hueco: `handle caducado: paso N <función>
<pedido> da el objeto <actual>`. No cambia lo que devuelven.

## Accesos bajos (`--bajas`)

```
función	lecturas	escrituras	direcciones
Obj_CalcHitPoints	180000	30000	0x0018-0x0044
    eip 0x0045861F	0	10000	0x0020-0x0020
```

La memoria baja (por debajo de 0x10000) es en la consola la RAM del núcleo; en el nativo la atiende el manejador de
excepciones (`src/mem.rs`) contra una copia que empieza a cero. Cada acceso se cuenta por instrucción x86 y se agrupa por
la función del juego que la contiene (tabla de funciones del generador).
