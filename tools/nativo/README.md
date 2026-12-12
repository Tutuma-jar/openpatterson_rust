# Nativo del decomp (`tools/nativo`)

El C del decomp de Medal of Honor (`moh99_decomp`, solo lectura) compilado con clang para Windows de 32 bits
(`i686-pc-windows-msvc`), con un arnés propio en Rust que hace de hardware y de SDK. El programa `nativo_level` arranca
directamente una misión de LEVEL y corre pasos de lógica sin pantalla, de forma determinista. Sirve de oráculo para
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
| `--entrada` | archivo con los botones (y, si acaso, los ejes) del mando 1 por paso (`src/entrada.rs`) | sin pulsar nada |
| `--volcado` | volcado mínimo: una línea por paso (`g_TickCount`, semilla de `rand`, posición y salud del jugador) | — |
| `--registro` | `printf` del juego y lo que apunta el arnés | — |
| `--traza` | traza por paso: el estado del juego campo a campo, solo lo que cambia (`FORMATO.md`) | — |
| `--llamadas` | registro de llamadas: cuántas veces corrió cada función en cada paso | — |
| `--cobertura` | cada función con sus llamadas y el primer paso en que corrió | — |
| `--vectores`, `--vectores-dir`, `--vectores-max` | vectores de las funciones de una lista: argumentos, vuelta y efectos en memoria de hasta N llamadas distintas | —, —, 20 |
| `--bajas` | accesos a la memoria baja por función e instrucción | — |
| `--ubsan` | avisos de UBSan (solo en el modo `ubsan`, `UBSAN.md`) | — |
| `--png PASO:DIR` | la pantalla y la VRAM de ese paso en PNG (`src/visor.rs`) | — |
| `--sdk-prueba N:ARCHIVO` | N entradas al azar de `rsin`, `rcos`, `ratan2`, `SquareRoot0/12`, `RotMatrix` y `RotMatrixYXZ` del SLUS, con sus salidas (para `tests/gte_cruzado.rs`); no arranca el juego | — |
| `--retardo-carga` | comprueba que el código del SLUS que interpreta no dependa del retardo de carga del R3000 (abajo); no arranca el juego | — |

Sale con 0 al hacer los pasos, 2 si la lógica no llega (tope de VSync) o `level_entry` vuelve, y 3 si el juego para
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
   («extremo») de todo el rango. Diferencias:

   | Función | Rango del juego | Extremo |
   |---|---|---|
   | `rsin`, `rcos` | 0 de 50 000 | 0 |
   | `ratan2` | 22 131 (±1) | 21 865 |
   | `SquareRoot0` (`raiz0`) | 0 | 24 971 (las de entrada negativa: el port da 0) |
   | `SquareRoot12` (`raiz12`) | 49 902 (el port da la raíz exacta) | 50 000 |
   | `RotMatrix` (`rot_xyz`) | 47 788 (±1 a ±3 en `m[1][0]`, `m[1][1]`, `m[2][0]`, `m[2][1]`) | 47 847 |
   | `RotMatrixYXZ` (`rot_yxz`) | 46 755 (±1) | 46 728 |

   Son hallazgos del port para T1: no se arreglan aquí. La prueba falla si cambia algún número, para que un cambio en
   cualquiera de los dos lados se vea. Los ejemplos se escriben en `CARGO_TARGET_TMPDIR/gte_cruzado.txt`.

### Retardo de carga del R3000

El intérprete no modela el hueco de una carga (en el R3000 la instrucción que sigue a `lw` aún ve el valor de antes).
`--retardo-carga` lo demuestra innecesario para el código que corre. Recorre en el SLUS las funciones interpretadas y
todo lo que alcanzan por `jal` y por las tablas de saltos de los `switch` (sin las que tienen versión nativa), y
busca una carga (`lb`…`lwr`, `mfc0`/`mfc2`/`cfc2`) cuya instrucción siguiente lea el registro cargado; se exceptúan
los pares `lwl`/`lwr`. Resultado: 63 funciones, 2 341 instrucciones, 1 tabla de saltos y **0 casos**.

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
| Arranque | `src/main.rs`, `c/arranque.c` | Carga el SLUS del disco (por `SYSTEM.CNF`), hace lo del crt0 (borra el .bss, base y tamaño del heap de `_ramsize`/`_stacksize`, pila), pone `g_GameOpts` como una partida nueva de la shell en la misión y nivel pedidos (`Opts_SetDefaults`, `Opts_NewGame`, `Game_SetLaunch`) y hace la vuelta de `main` que carga LEVEL (`InitHeap`, `LoadOverlayFile`, `ResetHeap`) y llama a `level_entry`. Corrige en los datos del disco los punteros a función de MIPS. |
| GTE | `src/gte.rs` | Escrito desde la especificación (psx-spx): registros, sus lecturas y escrituras especiales, las 22 órdenes, banderas y división UNR. |
| SDK del disco | `src/mips.rs`, `src/sdk.rs` | Las funciones hoja del SDK que pide el juego (libgte: matrices, `rsin`/`rcos`/`ratan2`/`SquareRoot*` con las tablas del SLUS; `Set*`/`Get*` de libgpu; libc: memoria, cadenas, `rand`, `sprintf`, `new`/`delete`) se ejecutan tal cual están en el SLUS con un intérprete de MIPS y el GTE propio. `printf` va al registro. |
| GPU | `src/gpu.rs`, `src/visor.rs` | VRAM de 1024×512 (`LoadImage`, `MoveImage`, `ClearImage`) y la tabla de ordenación de cada `DrawOTag` recorrida y guardada. Solo en el paso de `--png` se rasterizan (sin precisión de la consola: sin semitransparencia ni tramado) polígonos, líneas, rectángulos y rellenos sobre una copia de la VRAM. |
| CD | `src/cd.rs`, `src/disco.rs` | Lector propio de cue/bin e ISO 9660. `DsRead` copia al momento y su callback llega en el primer punto en que el programa mira si acabó (`g_CdReadBusy`), en `DsReadSync` o en el VSync siguiente. |
| SPU | `src/spu.rs` | RAM de sonido, 24 voces que avanzan por sus bloques ADPCM según el tono (fin, bucle, IRQ) y transferencias con su callback en el VSync siguiente. Las órdenes se cuentan y los encendidos se apuntan. |
| Sistema y mandos | `src/sistema.rs`, `src/entrada.rs` | VSync determinista (abajo), callbacks, contadores, `SetSp` (la pila de MIPS del asm transliterado, no la del x86), mando 1 desde el archivo de entrada (digital, o analógico en los pasos que dan ejes), mando 2 desconectado. |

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

LEVEL2P, la shell y el vídeo no se compilan ni se arrancan. No suena; solo dibuja el paso de `--png`. El ADSR no se modela (apagar una voz la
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
