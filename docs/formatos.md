# Formatos del disco

Resumen de los formatos que lee `assets` y de dónde sale cada uno en la descompilación
([moh_decomp](https://github.com/Tutuma-jar/moh_decomp)). El detalle campo a campo está en los
comentarios de cada módulo. Todo es little-endian, con punteros de 4 bytes.

## El disco

Una sola pista MODE2/2352 sin audio CD-DA. El juego busca cada archivo por su ruta ISO9660 (no hay tabla
propia ni posiciones fijas: `CdGetRootDir`, `CdFindInDir`, `CdSearchFile`). Casi todos los sectores son
Mode 2 Form 1 (2048 bytes de datos). Los `.STR` mezclan sectores de vídeo Form 1 con audio XA en Form 2,
así que solo se leen enteros desde una imagen `.bin` en bruto.

Crate `disc`: `open_path` (`.cue`, `.bin` o `.iso`), `Disc::files`, `read_file`, `read_entry` y
`read_file_raw`.

## Formatos

| Formato | Dónde está | Módulo | Fuente en el decomp |
|---|---|---|---|
| TIM | Imágenes sueltas (pantallas de fin), dentro de TAF y RSC | `tim` | `Tim_UploadList`, `TexList_Create` |
| RSC | Recursos de los menús (`DATA\GLOBAL*.RSC`, `DATA\SCR*`) | `rsc` | `shell.h` `Rsc`/`RscEntry`, `Rsc_Load` |
| VAB | Bancos de sonido (dentro de TAF y de `GLOBAL.RSC`) | `vab`, `adpcm` | `level.h` `VabHdr`/`VabTone`, `Sound_LoadBank` |
| VB | Música de cada nivel | `vb`, `adpcm` | `Music_Start`, `docs/motor/sonido.md` |
| TAF | Texturas y bancos de sonido de un nivel | `taf` | `LoadScene`, `SceneDef_LoadSoundBanks` |
| TSP | Geometría de un compartimento y su zona de colisión | `tsp` | `level.h` `TspHeader`…`TexAnimDef`, `Zone_Init` |
| BSD | Escena: objetos, esqueletos, animaciones, entidades, puntos, caminos, guiones | `bsd` | `level.h` `SceneDef`/`ObjDef`, `ObjDef_Relocate`, `CdLoadFileBestFit` |
| SST | Guiones de los menús (en `GLOBAL.RSC`) | `sst` | `shell.h` `REC_*`, `Menu_Parse` |
| GFX | Modelos de los menús (en `GLOBAL2.RSC`) | `gfx` | `shell.h` `ModelHdr`, `Model_Load` |
| STR | Vídeos (MDEC versión 2 y audio XA) | `movie` | `shell.h` `StHEADER`, `Movie_Play` |
| EXE | `SLUS_009.74` (PS-X EXE) y los overlays `SHELL`, `LEVEL`, `LEVEL2P` | `exe` | `LoadOverlayFile`, `g_Overlays` |
| Tablas de LEVEL | Armas, clases de recogible y sus textos, la fuente y la aguja del HUD, en el `.data` de `LEVEL.BIN` | `armas` | `g_Weapons`, `g_PickupKinds`, `Weapons_SetAmmoText`, `g_FontU`/`g_FontV`, `g_HitQuadV0` |

No hay compresión general. Lo único empaquetado son los cuaterniones de las poses (12 bits por
componente, `Pose_Unpack`), los índices de vértice de las mallas (10 bits) y el vídeo (VLC del MDEC).

## Lo que no dice el decomp

Hallazgos al leer el disco completo. Cada uno está comentado también junto a su campo.

- **TIM:** cinco TIM de los menús (por ejemplo `mpostmis\redbox.tim`) declaran una longitud menor que
  la de sus píxeles. La SHELL mide por el rectángulo (`GsGetTimInfo`), y aquí se hace igual.
- **TSP:**
  - No hay normales: `numNormals` vale 0 en los 220 archivos. Las únicas están en la zona de colisión.
  - Los vértices son `SVECTOR` de 8 bytes; el cuarto valor siempre es 0x68.
  - `CompPoly` (`comp_draw.h`) tiene los nombres desplazados. El orden real es el de `TspFace`: uv0,
    clut, uv1, tpage, uv2.
  - Las coordenadas de `ZoneFile` llevan signo aunque se declaren `u16`.
  - El plano de un `ZoneTri` es `n · p + d · 32768 = 0`, con la normal en 1.15: `d` va en unidades del
    mundo. La altura del suelo en (x, z) es `−(nx·x + nz·z + (d << 15)) / ny` si `|ny| > 0x100`, y si
    no, la `y` del primer vértice (`Floor_HeightAt`).
  - El corte de un nodo de la rejilla de suelo se mide desde la esquina de la celda en curso, no desde
    el origen: al bajar por la rama `hi`, la esquina avanza lo que diga el corte (`Zone_FindFloor`). La
    raíz empieza en la esquina (`x0`, `z0`) de la zona.
- **BSD:**
  - La palabra que sigue a `SceneDef` es el número de `ObjDef`, que siempre vale el número de partes
    más 1.
  - `MsgTable.unused4` es el número de guiones. Un desplazamiento 0 indica que ese guion falta.
  - La palabra +0x4 de `EntityDef` es su tamaño.
  - El color del cielo va en el orden r, b, g.
  - Los `.BSD` de personajes de LEVEL2P traen una copia de las entidades del nivel de origen, que no
    se usa. Su `animDataSize` se sale del archivo.
  - Los bits 30–31 de los índices de `MeshTri` valen siempre 3.
  - Las listas de `ObjDef` de las entidades (`EntityDefProp` +0x60, `EntityDefEnemy` +0x74) son listas
    contadas sin el número delante: el primer id es el modelo que se crea. En los enemigos, los
    siguientes son su equipo.
  - Muchos `ObjDef` traen a 0 lo que heredan de `parentId`: la geometría, la escala, los huesos, la
    piel… `LoadScene` (`load_scene.c:690`) lo copia del padre al cargar, en el orden de la tabla, y los
    vértices se heredan siempre que el modelo no tiene archivo de vértices propio.
    `Bsd::inherit` lo repite.
  - Hay `ObjDef` sin geometría ninguna que se colocan como objetos (en 2_1, 47 copias de `5151A6DA`):
    no se dibujan.
  - La matriz de `Quat_ToMatrix` es la traspuesta de la habitual de un cuaternión (gira con el
    conjugado). La rotación de cada hueso no se compone con la del padre: el cuaternión ya la da
    respecto al modelo.
  - `k_SlerpLinear` y `k_SlerpEps` (LEVEL.BIN 0x8009EAAC y 0x8009EAB0) valen 140 y 8.
- **GFX:**
  - El campo +0xC coincide con el número de fotogramas de la última animación.
  - Cada cara empieza por 0x0013.
- **SST:** ningún guion usa los registros Box (4), SubImage (6) ni Overlay (0xC); solo se han probado
  con datos sintéticos.
- **STR:**
  - Todos los vídeos son de 320×240 y bitstream versión 2.
  - El audio es XA estéreo de 4 bits a 37 800 Hz.
  - `frameSize` no indica los bytes comprimidos del fotograma.
- **Overlays:** sus ids son 5 (LEVEL), 6 (LEVEL2P) y 7 (SHELL).
- **Tablas de LEVEL:**
  - `g_Weapons` (0x80093640) tiene 13 `WeaponDef` de 0x44 bytes; `ammo` vale 0xFFFF en todas (la pone
    el nivel) y `ammoText` es 0 (lo rellena `Weapons_SetAmmoText` desde `g_AmmoText0`…`12`).
  - `g_PickupKinds` (0x8009E8E8) tiene 20 clases: 0–2 de salud, 3–14 de munición (el arma en +0xA) y
    15–19 de mensaje. Las dos últimas no tienen modelo (0xFFFFFFFF).
  - `g_FontU` y `g_FontV` (0x80099ED4 y 0x80099F10) dan u y v de 58 letras en dos columnas (u 0xE0 y
    0xEA de la página de x 0x3C0, en 4 bits); las dos últimas entradas valen 0.
  - Los vértices de la aguja (`g_HitQuadV0`…`2`, 0x8009A5A0) son (0, 0, 320), (23, −23, 320) y
    (23, 23, 320).
  - Las imágenes del HUD (fuente, iconos de las armas, aguja) y sus CLUT llegan a la VRAM con las
    texturas del `.TAF` de cada nivel: ocupan x 0x3E0–0x3FF en las filas 0–0xFF.

- Sonido: los programas de los bancos de los TAF están vacíos (`ps` = 0), así que cada muestra
  suena con el tono de la nota base (0x800 en `k_VabPitch`, 22050 Hz). Una muestra de menos de 13
  bloques de 8 bytes no suena. La música (`DATA\MSNm\LVLl\Mm_l.VB`) es ADPCM sin cabecera, en bucle
  a 22050 Hz.

## Formatos propios

- **Partida guardada** (`platform::almacen`, nombres `partida`, `partida2`… `partida15`, uno por línea de la lista):
  `OPMOH`, la versión (`u32` en little endian, hoy 4), el título de la lista (las 10 letras del nombre, con espacios detrás,
  y un byte con el porcentaje), `game::shell::progreso::Progreso` en postcard y otra vez `OPMOH`, que delata un archivo
  cortado. El progreso son los campos de `GameOpts` que usa la campaña (totales, zonas de golpe, bajas por arma,
  medallas, trucos, desbloqueos, opciones de sonido y del mando, nombre, misión y nivel en curso, el nivel de cada misión
  de `g_Missions` y los 10 `MisRec` con munición, nota, salud y abierto de cada nivel). Las versiones 1 a 3, sin título
  ni firma final, se leen; una mayor, no. En el navegador van en `localStorage` (`openpatterson/partida`…) en base64.

## Pendiente para fases posteriores

- Los programas de animación (`AnimDef`) se guardan como palabras sin separar: el largo de cada orden
  lo decide su función (`ANIM_NEXT`), no una tabla (`k_AnimOpWords` es solo para copiarlas dentro de
  un disparador, y `AnimCmd_If` ocupa 4 palabras aunque `g_AnimCmds` diga 10). Los interpreta la
  simulación.
- Las tablas de LEVEL2P están en el `.data` de su overlay; se leerán con la fase 9, como `armas` lee
  las de LEVEL (que ya trae las de los enemigos, `g_EnemyWeapons` y `g_AttachmentDefs`, y el tono de
  cada nota de la SPU, `k_VabPitch`).
