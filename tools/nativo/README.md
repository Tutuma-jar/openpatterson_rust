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

Sale con 0 al hacer los pasos, 2 si la lógica no llega (tope de VSync) o `level_entry` vuelve, y 3 si el juego para
(`break`: `ASSERT_FAIL`, `FATAL_STOP`). Con `NATIVO_REGISTRO_INMEDIATO=1` el registro se vacía en cada línea, y las
excepciones no atendidas se apuntan con su EIP y la pila; el enlazador deja `nativo_level.map` en el `OUT_DIR` para
traducirlas a funciones.

Sin `OPENPATTERSON_DECOMP` el build no compila nada del juego: avisa, el programa sale con 4 y las pruebas se saltan
con un aviso. Sin `OPENPATTERSON_DISC` las pruebas también se saltan.

Pruebas (`tests/nivel_1_1.rs`): 1_1 corre 10 000 pasos sin entrada; dos corridas dan el mismo volcado; la salud inicial
es 128 (`0x800000`) y la posición inicial es la de la entidad de salida (`docs/motor/jugador.md`: `Player_Init`,
`Player_PlaceAtStart`).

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
3. Pasa a C el asm transliterado del dibujo del SLUS (`build/traductor.rs`), sobre el C ya preprocesado: registros
   como variables, saltos con su hueco de retardo, la tabla de saltos de `Tri_Subdivide` como `switch`, HI/LO, GTE.
4. Compila cada unidad con clang (`-O1 -fwrapv -fno-strict-aliasing -msse2 -mfpmath=sse -fno-builtin`, `-DPORTABLE`,
   `-include include/nativo.h`) y el C del arnés (`c/`).
5. Resuelve los símbolos: los datos del juego, como símbolos absolutos en su dirección original (el arnés carga el
   SLUS y LEVEL en ella); las funciones del SDK, al arnés. Escribe `tabla_funciones.c` (dirección de MIPS -> función
   nativa) y `pedidas_al_arnes.txt` (lo que el juego pide al arnés).
6. Lo junta en `nativo_c.lib` y lo enlaza con `/WHOLEARCHIVE /LARGEADDRESSAWARE /DYNAMICBASE:NO /FIXED`.

La libc de PSY-Q choca de nombre con la CRT de MSVC: el C del juego la ve con el prefijo `psx_` (`include/nativo.h`).

## El arnés

| Pieza | Archivo | Qué hace |
|---|---|---|
| Memoria | `src/mem.rs` | RAM (2 MB) en `0x80000000` y scratchpad en `0x1F800000`, las direcciones de la consola. Un VEH emula los accesos por debajo de `0x10000` contra la RAM del núcleo (KUSEG, que empieza a cero porque no hay BIOS) y los apunta, y manda los saltos a un puntero a función de MIPS a su versión nativa o al intérprete. |
| Arranque | `src/main.rs`, `c/arranque.c` | Carga el SLUS del disco (por `SYSTEM.CNF`), hace lo del crt0 (borra el .bss, base y tamaño del heap de `_ramsize`/`_stacksize`, pila), pone `g_GameOpts` como una partida nueva de la shell en la misión y nivel pedidos (`Opts_SetDefaults`, `Opts_NewGame`, `Game_SetLaunch`) y hace la vuelta de `main` que carga LEVEL (`InitHeap`, `LoadOverlayFile`, `ResetHeap`) y llama a `level_entry`. Corrige en los datos del disco los punteros a función de MIPS. |
| GTE | `src/gte.rs` | Escrito desde la especificación (psx-spx): registros, sus lecturas y escrituras especiales, las 22 órdenes, banderas y división UNR. |
| SDK del disco | `src/mips.rs`, `src/sdk.rs` | Las funciones hoja del SDK que pide el juego (libgte: matrices, `rsin`/`rcos`/`ratan2`/`SquareRoot*` con las tablas del SLUS; `Set*`/`Get*` de libgpu; libc: memoria, cadenas, `rand`, `sprintf`, `new`/`delete`) se ejecutan tal cual están en el SLUS con un intérprete de MIPS y el GTE propio. `printf` va al registro. |
| GPU | `src/gpu.rs` | VRAM de 1024×512 (`LoadImage`, `MoveImage`, `ClearImage`) y la tabla de ordenación de cada `DrawOTag` recorrida y guardada. No rasteriza. |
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

LEVEL2P, la shell y el vídeo no se compilan ni se arrancan. No dibuja ni suena. El ADSR no se modela (apagar una voz la
calla al momento). La lectura del CD no tarda: la carga de un nivel cuesta los VSync que el juego espera, no los del
lector.
