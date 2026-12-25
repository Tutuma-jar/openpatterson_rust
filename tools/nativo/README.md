# Nativo del decomp (`tools/nativo`)

El C del decomp de Medal of Honor (`moh99_decomp`, solo lectura) compilado con clang para Windows de 32 bits
(`i686-pc-windows-msvc`), con un arnés propio en Rust que hace de hardware y de SDK. Son tres programas, uno por
overlay: `nativo_level` arranca directamente una misión de LEVEL, `nativo_level2p` una partida a dos de LEVEL2P y
`nativo_shell` la shell (los menús) como al encender la consola; los tres corren sin pantalla y de forma determinista. Sirve de oráculo para
comparar el port con el juego: corre el código del juego (el C del decomp), no el del port.

Va fuera del workspace del port (`exclude` en el `Cargo.toml` raíz), con su propio `Cargo.lock` y su objetivo i686
(`.cargo/config.toml`). No usa nada de `crates/`.

## Compilar y correr

Hace falta clang de LLVM con `llvm-nm` y `llvm-ar` (por defecto `C:/msys64/clang64/bin/clang.exe`; si no, la variable
`NATIVO_CLANG`), y el objetivo `i686-pc-windows-msvc` de Rust (`rustup target add i686-pc-windows-msvc`).

```powershell
$env:OPENPATTERSON_DECOMP = "C:\ruta\moh99_decomp"
$env:OPENPATTERSON_DISC = "C:\ruta\Medal of Honor (USA).cue"
$env:CARGO_TARGET_DIR = "C:\ruta\oraculo_moh\target"
cargo build --release
```

```powershell
nativo_level --mision 1 --nivel 1 --pasos 10000 --volcado volcado.txt --registro registro.txt
```

| Opción | Qué es | Por defecto |
|---|---|---|
| `--disco` | imagen del disco (`.cue` o `.bin` de una pista MODE2/2352) | `OPENPATTERSON_DISC` |
| `--mision`, `--nivel` | misión 1-8 y nivel 1-4 | 1 y 1 |
| `--dificultad` | `GameOpts.difficulty` (0-2) | 1 |
| `--semilla` | semilla de `rand` de PSY-Q al empezar | 0 |
| `--pasos` | se para al llegar `g_TickCount` a este paso | 10000 |
| `--entrada` | archivo con los botones (y, si acaso, los ejes) de los mandos por paso o por fotograma (`src/entrada.rs`) | sin pulsar nada |
| `--fotogramas` | la entrada va por fotograma (VSync/2 desde el arranque), no por `g_TickCount` (igual que la línea `@fotogramas`) | por paso |
| `--volcado` | volcado mínimo: una línea por paso (`g_TickCount`, semilla de `rand`, posición y salud del jugador) | — |
| `--registro` | `printf` del juego y lo que apunta el arnés | — |
| `--traza` | traza por paso: el estado del juego campo a campo, solo lo que cambia (`FORMATO.md`) | — |
| `--llamadas` | registro de llamadas: cuántas veces corrió cada función en cada paso | — |
| `--cobertura` | cada función con sus llamadas y el primer paso en que corrió | — |
| `NATIVO_RAND=ARCHIVO` (variable de entorno) | con `--llamadas` o `--cobertura`: una línea «paso función» por cada `rand` del SDK, con la última función del juego en la que se entró (quién gasta la semilla) | — |
| `--vectores`, `--vectores-dir`, `--vectores-max` | vectores de las funciones de una lista: argumentos, vuelta y efectos en memoria de hasta N llamadas distintas | —, —, 20 |
| `--vectores-repetidas` | los vectores son de las N primeras llamadas, aunque repitan los argumentos (para `inl_Rand`, que depende de la semilla) | distintas |
| `--vectores-ctl` | de cada `Obj` de los vectores, también su `ctl` (`*o.ctl.<campo>`, con el tipo de la creadora de su `onUpdate`): el estado de los soldados que no está en el `Obj` | sin `ctl` |
| `--vectores-jugador` | en cada llamada de los vectores, antes, también los campos del `Obj` del jugador (`*g_pPlayerObj.<campo>`, sin piezas, animación ni `ctl`): lo que leen sin argumento las órdenes de los soldados | sin jugador |
| `--vectores-pasos A-B` | los vectores son solo de las llamadas de los pasos A a B, para llegar a las que se dan tarde sin gastar antes `--vectores-max` | todos los pasos |
| `--vectores-mem N` | cuántas líneas `mem` se escriben como mucho por llamada, para las funciones de carga que reubican tablas enteras | 300 |
| `--bajas` | accesos a la memoria baja por función e instrucción | — |
| `--presentacion` | por paso: la tabla de ordenación dibujada, los encendidos de voces de la SPU y cada `Sound_Play` (`FORMATO.md`; el comparador P de `tools/oraculo`) | — |
| `--traza-tras-espera` | la traza se vuelca a la salida de `Frame_Sync`, tras los mensajes de guion y la cola de aparición que se atienden mientras se espera al VSync (`parches/n3_tras_espera.txt`) | a la entrada |
| `--pausa RUTA` | cada llamada a `Pause_Update`: lo que lee de los mandos (START, izquierda/derecha, X, analógico y los ejes lateral y de giro), lo que devuelve, el estado de la pausa al volver y los `Sound_Play` de la llamada (`parches/t1_pausa.txt`, `FORMATO.md`; la prueba `igual_que_la_del_nativo` de `crates/app/src/pausa.rs`) | — |
| `--esquema`, `--invertir`, `--ayuda`, `--rapida`, `--zoom` (y con un 2 detrás, las del jugador 2) | LEVEL y LEVEL2P: las opciones del mando en `g_GameOpts` (`p1Config` 0-4, `p1InvertY`, `p1AutoAim`, `p1FastAim`, `p1ZoomAim`, y las `p2*`); la traza las dice en su cabecera (`mando1=E,I,A,R,Z`) si no son las de serie. Con la entrada sin ejes (mando digital) `PlayerApplyOptions` carga el esquema 5 sea cual sea | 1, 0, 1, 0, 0 (`Opts_SetDefaults`) |
| `--vuelta ARCHIVO` | solo `nativo_shell`: la shell arranca como al volver de un nivel, con el resultado y el progreso del archivo (`FORMATO.md`, «Volcado») | como al encender |
| `--tarjeta-falla N,M…` | solo `nativo_shell`: las lecturas y escrituras enteras de la tarjeta que fallan, contadas desde 1 (abajo, «Tarjeta de memoria») | ninguna |
| `--ubsan` | avisos de UBSan (solo en el modo `ubsan`, `UBSAN.md`) | — |
| `--png PASO:DIR` | la pantalla y la VRAM de ese paso en PNG (`src/visor.rs`) | — |
| `--sdk-prueba N:ARCHIVO` | N entradas al azar de `rsin`, `rcos`, `ratan2`, `SquareRoot0/12`, `RotMatrix`, `RotMatrixYXZ`, `RotMatrixX`, `ApplyRotMatrix`, `ApplyMatrixLV`, `MulMatrix2`, `TransposeMatrix`, `VectorNormal`, `VectorNormalSS` y el lanzamiento de la granada (`RotMatrixX` y `ApplyMatrixLV`) del SLUS, con sus salidas (para `tests/gte_cruzado.rs`); no arranca el juego | — |
| `--retardo-carga` | comprueba que el código del SLUS que interpreta no dependa del retardo de carga del R3000 (abajo); no arranca el juego | — |

Sale con 0 al hacer los pasos (en la shell, también si `shell_entry` vuelve al lanzar una partida), 2 si la lógica no
llega (tope de VSync) o `level_entry` vuelve, y 3 si el juego para
(`break`: `ASSERT_FAIL`, `FATAL_STOP`). Con `NATIVO_REGISTRO_INMEDIATO=1` el registro se vacía en cada línea, y las
excepciones no atendidas se apuntan con su EIP y la pila; el enlazador deja `nativo_level.map` en el `OUT_DIR` para
traducirlas a funciones.

Sin `OPENPATTERSON_DECOMP` el build no compila nada del juego: avisa, el programa sale con 4 y las pruebas se saltan
con un aviso. Sin `OPENPATTERSON_DISC` las pruebas también se saltan.

Pruebas:

- `tests/nivel_1_1.rs`:
  - 1_1 corre 10 000 pasos sin entrada, y dos corridas dan el mismo volcado;
  - la salud inicial es 128 (`0x800000`) y la posición inicial es la de la entidad de salida (`docs/motor/jugador.md`:
    `Player_Init`, `Player_PlaceAtStart`);
  - dos corridas de 2 000 pasos dan la misma traza, y con `--llamadas`, `--cobertura` y `--vectores` también.
- `tests/gte_cruzado.rs`: la comprobación cruzada del GTE (abajo).
- `tests/niveles.rs`: los 24 niveles de un jugador que hay en el disco corren 2 000 pasos sin entrada.
- `tests/pausa.rs`: con `entradas/pausa_salir_1_1.txt` (por fotogramas) 1_1 pausa, continúa, vuelve a pausar, sale y
  el nivel acaba; cubre 11 de las 12 funciones de pausa y fin de nivel de M13 (`UpdateLevelStats` solo corre al ganar).
- `tests/programas.rs`: `nativo_level2p` y `nativo_shell` corren 10 000 pasos sin entrada con dos corridas iguales; la
  shell pasa los vídeos del arranque y llega al título; la partida a dos avanza sin entrada (con un mando se pausaba).

### Modos (`NATIVO_MODO`, al compilar)

| Modo | Opciones del C del juego | Para qué |
|---|---|---|
| (vacío) | `-finstrument-functions-after-inlining -fno-inline` | el de siempre: con los ganchos de `--llamadas`, `--cobertura` y `--vectores` (apagados solo cuentan) |
| `limpio` | las de N1, sin ganchos | comprobar que los ganchos no cambian nada: da la misma traza que el normal |
| `ubsan` | las del normal y UBSan con recuperación | `UBSAN.md`; mejor en otro `CARGO_TARGET_DIR` |

`NATIVO_CFLAGS` añade opciones de clang al C del juego (solo para depurar).

Con `-finstrument-functions` a secas (antes de inlinear) la pila del x86 se desbordaba; `-after-inlining` y `-fno-inline`
dejan un gancho por función de verdad, con su propio marco, de donde salen los argumentos (cdecl) para los vectores.

### Comprobación cruzada del GTE

`tests/gte_cruzado.rs` es el único sitio donde entra el GTE del port (`crates/sim/src/gte.rs` y `crates/libgte`,
incluidos con `#[path]` solo en la prueba). Hace dos cosas:

1. NCLIP y MVMVA (RT · V0 sin traslación, `sf` 0 y 1, `lm` 0 y 1) de `src/gte.rs` contra `nclip`, `punto` y `girar`
   del port, con 2 millones de entradas al azar. No hay ninguna diferencia.
2. Las funciones de libgte que el port reescribe, contra las del SLUS corridas por el intérprete
   (`--sdk-prueba 100000`, semilla 7). La mitad de las entradas son del rango del juego y la otra mitad
   («extremo») de todo el rango. Desde T1 no hay ninguna diferencia en las comprobaciones (antes: `ratan2`
   22 131, `SquareRoot12` 49 902, `SquareRoot0` extremo 24 971, `RotMatrix` 47 788, `RotMatrixYXZ` 46 755; y en la
   segunda tanda de T1, con las funciones de matrices del port de antes: `ApplyMatrixLV` 49 990, `ApplyRotMatrix`
   extremo 49 429, `MulMatrix2` extremo 49 999, `VectorNormal` 49 345, `VectorNormalSS` 49 302 y la granada 49 379).
   `VectorNormal` y `VectorNormalSS` son las transliteraciones del nativo (`src/libgte.c` no las tiene del SLUS). La
   prueba lee la tabla de `ratan2` del SLUS del disco, como el port, y falla si sale alguna diferencia. Los ejemplos
   se escriben en `CARGO_TARGET_TMPDIR/gte_cruzado.txt`.

### Retardo de carga del R3000

El intérprete no modela el hueco de una carga (en el R3000 la instrucción que sigue a `lw` aún ve el valor de antes).
`--retardo-carga` lo demuestra innecesario para el código que corre. Recorre en el SLUS las funciones interpretadas y
todo lo que alcanzan por `jal` y por las tablas de saltos de los `switch` (sin las que tienen versión nativa), y
busca una carga (`lb`…`lwr`, `mfc0`/`mfc2`/`cfc2`) cuya instrucción siguiente lea el registro cargado; se exceptúan
los pares `lwl`/`lwr`. Resultado: 63 funciones, 2 341 instrucciones, 1 tabla de saltos y **0 casos**.

## Los tres programas (fase N3)

`src/main.rs`, `src/main_level2p.rs` y `src/main_shell.rs` fijan `PROGRAMA` e incluyen `src/principal.rs`, que es común.
`build/main.rs` compila el C de cada uno por separado (`PROGRAMAS`: las carpetas del overlay, el C propio del arnés en
`c/level` o `c/shell` y las unidades del SDK que van dentro del overlay y se excluyen) y lo enlaza solo con su binario
(`rustc-link-arg-bin`). Los parches se aplican a las copias de cada programa; un bloque cuyo archivo no está en la
copia se salta.

| Programa | Overlay (`g_Overlays`) | Paso del arnés (`nat_tick`) | Arranque |
|---|---|---|---|
| `nativo_level` | 1, LEVEL.BIN, datos 0x80090DE4-0x800CA2A0 | `g_TickCount` | `g_GameOpts` de una partida nueva en `--mision`/`--nivel` (`c/level/arranque.c`), con `g_GameOpts.cheatsOn` de `--trucos` (0 por defecto; los bits `CHEAT_*` de level.h:400-407, y la traza lo dice en su cabecera si no es 0) |
| `nativo_level2p` | 2, LEVEL2P.BIN, datos 0x8008D0B4-0x800B63B0 | `g_TickCount` | lo mismo con la misión 11 y el nivel del escenario (`--escenario`, la tabla de `main`: 0→3, 1→1, 2→2, 3→5, 4→4, 5→0, 6→6), y `g_MultStage`, `g_MultChar1/2`, `g_MultLimit` y `g_MultWeapons` del SLUS (`--escenario`, `--personaje1` 1, `--personaje2` 0, `--limite` 0, `--armas` 0, los de la shell por defecto), y `g_GameOpts.cheatsOn` (`--trucos`, 0 por defecto: 1 es `CHEAT_DROPS`, que al morir suelta un potenciador al azar). Los dos mandos van siempre conectados: con uno solo, `Pause_Update` pausa la partida (mando desconectado) |
| `nativo_shell` | 0, SHELL.BIN, datos 0x8007A210-0x8008FC38 | `g_ShellFrame` (un fotograma de la shell) | el SLUS tal cual, `g_GameOpts` a cero; corre `shell_entry` hasta que vuelve (`g_ShellDone`, al lanzar una partida) |

El volcado de LEVEL2P añade la posición y la salud del jugador 2; el de la shell es el estado de los menús
(`FORMATO.md`). La traza, el registro de llamadas, la cobertura, los vectores y UBSan valen para los tres; en la shell,
que no tiene objetos, la traza y los vectores nombran solo globales.

Lo que la shell pide además al arnés (`src/shell_sdk.rs`, modelo declarado):

- **libsnd** (`Ss*`): no suena; las órdenes que tocan voces van al modelo de `spu.rs` (`SpuSetKeyOnWithAttr` enciende
  la voz con su dirección, tono y volumen; `SpuGetVoiceAttr` los devuelve), `SsVabOpenHead` da los VAB del 0 al 15 y
  `SsVabTransBody` copia el cuerpo a la RAM de sonido al momento, cada VAB tras el último abierto desde 0x1010
  (`SsUtGetVBaddrInSB`), así que cada voz acaba al llegar al final de su onda. Antes no se copiaba: las voces no
  acababan nunca, a la duodécima ya no quedaba voz libre (`Sfx_AllocVoice` da -1) y el título leía
  `g_VoiceStatus[-1]` tras la opción 3. El resto se apunta en la bitácora de la SPU.
- **Vídeo** (`St*`, `DsControl`, `DsRead2`, `DecDCT*`): no se decodifica STR. La lectura arranca y el anillo da un
  fotograma con la cabecera a cero, así que cada vídeo acaba en su primer fotograma por el camino normal
  (`g_Movie.done`, `Movie_Play` = 1). El modelo de «la lectura no arranca» (`Movie_Play` = 3), que en la consola no se
  da con el disco bueno, dejaba la shell con imágenes rotas tras el vídeo de demo del título: se descartó.
- **Tarjeta de memoria** (`MemCard*`, `src/shell_sdk.rs`): en la shell, una en el puerto 0, en memoria, con formato y
  vacía al arrancar, y ninguna en el 1 (`McErrCardNotExist`). Las órdenes acaban en el acto. No avisa de tarjeta nueva
  (`McErrNewCard`). `--tarjeta-falla` hace fallar las transferencias enteras que se le digan. LEVEL no la pide.
- Se interpretan del SLUS, además: `MulMatrix`, `MulMatrix0`, `RotTransPers`, `SetColorMatrix`, `SetLightMatrix`,
  `SetRotMatrix`, `SetTransMatrix`, `SetTexWindow`, `LoadClut`, `LoadClut2`, `bzero`, `tolower`, `toupper`, `atol` y,
  solo en la shell (en LEVEL esos nombres o direcciones son de otras funciones), `SetBackColor` (de libgte, desde
  `c/shell/arranque.c`), y del propio SHELL.BIN `GsGetTimInfo` y `DecDCTvlcSize`. `PutDrawEnv` lee el DRAWENV por su
  ABI de PSY-Q (la shell lo declara sin nombre de estructura).

Parches de la shell (`parches/shell.txt`): `ASSERT_FAIL` (`break 0, 8`), el fin de fotograma en `shell_entry` y el orden
de evaluación de `Menu_ParseRsc` y `LOAD_STILL` (abajo, en «Diferencias del x86»).

### Diferencias del x86 que se corrigen con parches

- **Locales más pequeñas que lo que se escribe en ellas** (`parches/n3_marcos.txt`): `Attachment_Fall` pasa un `s32`
  como `SVECTOR *` a `Coll_WorldFloorAt`, que escribe 8 bytes. En la consola los 4 de más caen en el relleno del marco
  (0x30 bytes, `t` en sp+0x18); en el x86 pisaban el `esi` guardado de `Enemy_UpdateAttachments`, que caía en 5_2, 8_1
  y con entrada en 4_1, 4_2, 4_3, 5_3 y 9_2. `tests/niveles.rs` corre los 24 niveles 2 000 pasos.
- **Orden de evaluación de los argumentos** (`parches/shell.txt`, 3): en `f(Rsc_Find(r, n, &idx), r->entries[idx].size)`
  gcc de la consola llama antes a `Rsc_Find`; clang (convención de i686 de MSVC) evalúa de derecha a izquierda y lee
  `idx` sin valor. Cada guion de menú se leía con un tamaño ajeno, el montón lineal de la shell (0x57800) se agotaba en
  la primera pantalla y la shell se quedaba en `m_movie_dwi`. Se buscó la forma en todo el C (shell, LEVEL, LEVEL2P y
  SLUS): solo estos dos sitios.
- **Primitivas en la pila** (`src/gpu.rs`, `dir24`): la tabla de ordenación enlaza con 24 bits. En la consola todo está
  en la RAM; en el x86 las locales están en la pila del hilo, por encima de los 16 MB, y `DrawOTag` seguía un enlace a
  la pantalla de fin (`Screen_ShowImage`, sprites locales) hasta una dirección que no es. Lo que no cae en la RAM se
  busca en la ventana de 16 MB de la pila. `tests/pausa.rs`.
- **Escrituras con un inmediato en la memoria baja** (`src/mem.rs`, `emula`): los punteros nulos leen y escriben la RAM
  del núcleo, y el arnés emula las instrucciones que lo hacen. Faltaban las que operan sobre el campo con un inmediato
  (`or byte [eax+0x11], 0x40`): al morir el jugador subido a la ametralladora fija, `FixedGun_Update` no encuentra
  jinete y hace `inl_ObjFromHandle(obj->hParent)->flags2 |= OBJ2_BLOCKS_SIGHT` con `hParent` 0, y el nativo caía.
  `tests/arma_fija.rs`.

## Qué se compila

`build/main.rs`:

1. Copia a `OUT_DIR/c` las unidades `game` de LEVEL (`config/units.json`) y, del SLUS, `main_text2.c` (arranque,
   heap, CD), `game_80010000.c` (dibujo de compartimentos y modelos) y `game_800169FC.c`. Las demás unidades `game` del
   SLUS son bibliotecas de PSY-Q sin firma escritas contra los registros del hardware (libgpu, libspu, libsnd, libds,
   libpad, libcd, contadores, crt0, FntPrint): las sustituye el arnés, como al resto del SDK.
2. Aplica a las copias los parches de `parches/` (el decomp no se toca). Formato: `@@ archivo:`, después `@@ buscar`
   (texto que aparece una sola vez) o `@@ desde`/`@@ hasta`, `@@ poner` y `@@ fin`; lo de fuera de los bloques es la
   explicación.
   - `level_asm.txt`: las sentencias `__asm__` sueltas de LEVEL (GTE, `break`), pasadas a C.
   - `level_campos_bits.txt`: campos de bits de tipos mezclados de `level.h`, que MSVC dispone distinto que gcc.
   - `slus_main.txt`, `slus_dibujo.txt`: los `.set`, `mfc0`/`mtc0`, `.align` y tablas de saltos del SLUS.
   - `cd_espera.txt`: cada uso de `g_CdReadBusy` pasa por `nat_cd_sondea` (ver CD abajo).
   - `n2_fotograma.txt`: `nat_fin_fotograma()` al entrar en `Frame_Sync`, el punto de la traza por paso.
   - `n3_tras_espera.txt`: `nat_tras_espera()` al salir de `Frame_Sync`, el segundo punto de la traza.
   - `n3_sonido.txt`: `Sound_Play` apunta sus argumentos para `--presentacion`.
   - `f15_voces.txt`: lo que pide a las voces cada jugador (`Sound_Play` y `Sound_FadeOutObj`), en su orden, para
     `--presentacion`.
   - `n3_marcos.txt`, `shell.txt`: ver «Diferencias del x86».
3. Pasa a C el asm transliterado del dibujo del SLUS (`build/traductor.rs`), sobre el C ya preprocesado: registros
   como variables, saltos con su hueco de retardo, la tabla de saltos de `Tri_Subdivide` como `switch`, HI/LO, GTE.
4. Compila cada unidad con clang (`-O1 -fwrapv -fno-strict-aliasing -ftrivial-auto-var-init=zero -msse2 -mfpmath=sse
   -fno-builtin`, `-DPORTABLE`, `-include include/nativo.h`, más las del modo) y el C del arnés (`c/`). Sin
   `-ftrivial-auto-var-init=zero`, clang borraba el cuerpo de `Trigger_InCylinder`, que lee una local sin iniciar
   (`UBSAN.md`).
5. Genera desde clang las tablas del arnés (`build/generador.rs`; nada se escribe a mano):
   - las disposiciones de todas las estructuras (`-fdump-record-layouts-complete`), comparadas con las de
     `mipsel-unknown-unknown-elf` sobre el decomp original. El resultado está en `gen/disposicion.txt`: 180 estructuras
     y 0 diferencias; si apareciera alguna, el build avisa;
   - `_Static_assert` de cada desplazamiento y tamaño;
   - `gen/tipos.c`: cada estructura, campo a campo (desplazamiento, bits, tipo, tabla) y cada global de datos con su
     tipo, más la tabla de clases de control;
   - `gen/funciones.c`: cada función del juego con su archivo, su línea y su firma, sacadas del AST de clang
     (`-ast-dump=json`).

   `src/tablas.rs` las lee: con ellas se nombran los campos de la traza y de los vectores.
6. Resuelve los símbolos: los datos del juego, como símbolos absolutos en su dirección original (el arnés carga el
   SLUS y LEVEL en ella); las funciones del SDK, al arnés. Escribe `tabla_funciones.c` (dirección de MIPS -> función
   nativa) y `pedidas_al_arnes.txt` (lo que el juego pide al arnés).
7. Lo junta en `nativo_c.lib` y lo enlaza con `/WHOLEARCHIVE /LARGEADDRESSAWARE /DYNAMICBASE:NO /FIXED`.

La libc de PSY-Q choca de nombre con la CRT de MSVC: el C del juego la ve con el prefijo `psx_` (`include/nativo.h`).

## El arnés

| Pieza | Archivo | Qué hace |
|---|---|---|
| Memoria | `src/mem.rs` | RAM (2 MB) en `0x80000000` y scratchpad en `0x1F800000`, las direcciones de la consola. Un VEH emula los accesos por debajo de `0x10000` contra la RAM del núcleo (KUSEG, que empieza a cero porque no hay BIOS) y los apunta (`mov`, `movzx`/`movsx`, `test`, `cmp`, las ALU, `push` y las copias de 4 u 8 bytes por XMM), y manda los saltos a un puntero a función de MIPS a su versión nativa o al intérprete. |
| Arranque | `src/principal.rs`, `c/level/arranque.c`, `c/shell/arranque.c` | Carga el SLUS del disco (por `SYSTEM.CNF`), hace lo del crt0 (borra el .bss, base y tamaño del heap de `_ramsize`/`_stacksize`, pila), pone `g_GameOpts` como una partida nueva de la shell en la misión y nivel pedidos (`Opts_SetDefaults`, `Opts_NewGame`, `Game_SetLaunch`) y hace la vuelta de `main` que carga LEVEL (`InitHeap`, `LoadOverlayFile`, `ResetHeap`) y llama a `level_entry`. Corrige en los datos del disco los punteros a función de MIPS. |
| GTE | `src/gte.rs` | Escrito desde la especificación (psx-spx): registros, sus lecturas y escrituras especiales, las 22 órdenes, banderas y división UNR. |
| SDK del disco | `src/mips.rs`, `src/sdk.rs` | Las funciones hoja del SDK que pide el juego (libgte: matrices, `rsin`/`rcos`/`ratan2`/`SquareRoot*` con las tablas del SLUS; `Set*`/`Get*` de libgpu; libc: memoria, cadenas, `rand`, `sprintf`, `new`/`delete`) se ejecutan tal cual están en el SLUS con un intérprete de MIPS y el GTE propio. `printf` va al registro. |
| GPU | `src/gpu.rs`, `src/visor.rs` | VRAM de 1024×512 (`LoadImage`, `MoveImage`, `ClearImage`) y la tabla de ordenación de cada `DrawOTag` recorrida y guardada. Solo en el paso de `--png` se rasterizan (sin precisión de la consola: sin semitransparencia ni tramado) polígonos, líneas, rectángulos y rellenos sobre una copia de la VRAM. |
| CD | `src/cd.rs`, `src/disco.rs` | Lector propio de cue/bin e ISO 9660. `DsRead` copia al momento y su callback llega en el primer punto en que el programa mira si acabó (`g_CdReadBusy`), en `DsReadSync` o en el VSync siguiente. |
| SPU | `src/spu.rs` | RAM de sonido, 24 voces que avanzan por sus bloques ADPCM según el tono (fin, bucle, IRQ) y transferencias con su callback en el VSync siguiente. Las órdenes se cuentan y los encendidos se apuntan. |
| Sistema y mandos | `src/sistema.rs`, `src/entrada.rs` | VSync determinista (abajo), callbacks, contadores, `SetSp` (la pila de MIPS del asm transliterado, no la del x86), mandos 1 y 2 desde el archivo de entrada (digital, o analógico en los pasos que dan ejes); sin `|` en la entrada, el mando 2 está desconectado (salvo en LEVEL2P), y con `| -`, en ese paso. |

**VSync.** No hay reloj: cada `VSync(-1)` o `VSync(0)` hace pasar un VSync (y `VSync(n)`, n). En cada uno llegan las
lecturas de CD pendientes, los mandos toman la entrada del paso, avanza la SPU y se llama al callback de VSync del
juego. `Frame_Sync` ve así dos VSync por fotograma: un paso de lógica cada dos VSync, sin fotogramas saltados.

**Stubs declarados.** `ResetGraph`, `SetGraphDebug`, `SetDispMask`, `DrawSync` (0), `DrawSyncCallback` (se guarda, no
se llama), `PutDispEnv`/`PutDrawEnv` (se guardan); `DsInit`, `DsClose`, `DsReset`, `DsFlush`, `CdReadCallback`,
`DsDataCallback`/`DsReadyCallback`/`DsSyncCallback` (se guardan, no se llaman: no hay XA ni vídeo); `SsInit`, `SsQuit`,
`SpuInitHot`, `SpuSetCommon*`; `ResetCallback`, `StopCallback`, `InterruptCallback`, `StartRCnt`, `StopRCnt`,
`EnterCriticalSection`, `ExitCriticalSection`, `DisableEvent`, `FlushCache`, `_96_remove`; `PadInfoMode`,
`PadSetMainMode` (0), `PadSetAct`, `PadSetActAlign`. `InitGeom` se interpreta desde la instrucción
que sigue a `_patch_gte` (que parchea el núcleo con la BIOS). La tarjeta de memoria y el MDEC no se piden en LEVEL.

## Lo que no hace

El vídeo no se decodifica (cada STR acaba en su primer fotograma) y la tarjeta de memoria no guarda nada en disco. No suena; solo dibuja el paso de `--png`. El ADSR no se modela (apagar una voz la
calla al momento). La lectura del CD no tarda: la carga de un nivel cuesta los VSync que el juego espera, no los del
lector.

## Pendiente de N1 (resuelto en N2)

- **Del paso 1 al 3.** La traza empieza en el paso 1 y el siguiente bloque es el 3: es del juego. `Frame_Sync` reparte
  los VSync que pasaron desde `g_LastVSync`, y los VSync de la carga hacen que el primer fotograma avance dos pasos.
- **Campos de bits.** Disposición del nativo frente a `mipsel`: 0 diferencias (generador).
- **Lecturas bajas** (`--bajas`, 1_1, 10 000 pasos). Todas vienen de punteros nulos que en la consola leen la RAM del
  núcleo:
  - `Obj_CalcHitPoints`: 180 000 lecturas y 30 000 escrituras, en 0x18-0x44;
  - `Obj_ClearPartsTouched`: 10 000 escrituras en 0x0;
  - `InitRenderObject`: 15 escrituras;
  - `Obj_SetPartKinds`: 10 lecturas y 8 escrituras;
  - `Obj_SetAnim`: 6 lecturas;
  - `Obj_Create`: 2 lecturas.
- **Retardo de carga del R3000.** Demostrado innecesario (arriba).
- **2 000 pasos sin entrada en todos los niveles** (`--mision 1-8 --nivel 1-4`). Los niveles que no existen en el disco
  fallan al cargar, como en la consola. `--mision 6` y `--mision 7` son las carpetas MSN7 y MSN8 del disco; MSN8 no
  existe. Los que existen llegan a 2 000 pasos salvo 5_2 y 8_1. Ver el informe N2.
