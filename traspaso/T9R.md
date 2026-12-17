# Traspaso: revisión T9R (a medias)

Revisión de la tanda T9 (M08 y M09, LEVEL2P) de la auditoría frente al nativo. **Está a medias y aún no tiene veredicto.**
`revision\informes\T9R.md` no está escrito y `funciones.csv` no se ha tocado. Este archivo dice lo que hay hecho, lo
que sale y lo que falta, para seguir en otra computadora.

- Revisado: b44f8b0, 0204125, 3e79537 y d8fd4ee, sobre 6661073. El informe de T9 está en
  `auditoria_openpatterson\revision\informes\T9.md`.
- Los guiones y los resultados parciales están en `traspaso/t9r/`. Los originales están en `oraculo_moh\t9r\`, que no
  está en git.
- **Hace falta, fuera de git:**
  - `auditoria_openpatterson\revision\` (CSV e informes);
  - `oraculo_moh\vectores_t1` … `vectores_t9` y `vectores_t6c`/`t8e`, que son datos del nativo y del disco: no van
    al repo;
  - el decomp (`moh99_decomp`, se lee en local);
  - la imagen del disco.
  
  Las rutas de los guiones son las de esta máquina: hay que ajustarlas.
- Reglas: no se mira `moh99_native_making`; ventanas en segundo plano; como mucho 2 subagentes a la vez.

## Lo que ya está comprobado

### Los arreglos frente al decomp (`src/level2p/`, `src/level/`)

- **A1 (salud 32, culatazo 8).** Sigue al C:
  - player.c:1882-1883 y :2614-2615;
  - powerup.c:131 y :505;
  - el radar: radar.c:171-180, `0x20 − health` segmentos oscuros, que es lo que da `anillo` con `vida_max` 32.
- **A2 (agachado 150, ojo −0x96).** Sigue al C: player.c:132, :149, :175, :1219 y :1251.
- **A4 (altura del modelo del arma).** Sigue al C: `InitRenderObject` pone `obj->height = def->height`
  (level/objects.c:539), y luego Player_SelectWeapon pone 0x960000 si está agachado (player.c:2606).
  - LEVEL hace lo mismo con 0x500000 (level/player.c:1835), así que el cambio también vale en LEVEL.
- **A6 (la recta de la mira).** Lo he comprobado a mano, y es correcto también en LEVEL: el C es el mismo salvo
  `centerY` (0x78 frente a 0x3C).
  - `Camera_BuildMatrix` pone las filas ×2 y la de arriba ×5/4; la columna 1 de la inversa va ×64/25.
  - Con eso, `aim = ojo + 16·dx·r + 25,6·dy·up + 16·zoom·dn`: la profundidad es ·16 y la vertical 8/5.
  - Las fórmulas viejas (·8 y 64/25) estaban mal también en LEVEL. Ninguna prueba de LEVEL miraba el punto lejano:
    `t2 mira_del_jugador` lo toma del nativo.
- **A7 (el modo antes de cambiar de arma).** Sigue al C: player.c:1050-1064.
- **A5 NO sigue al C del todo (error).** `Player_UpdateAim` corre en los modos 0, 1, 7 y 8:
  - `mode < CMODE_AIM_SNIPER` (player.c:3151, la llamada en :3226);
  - `mode - 7 < 2` (:3289-3291).
  
  El port pone `girando = false` en todo lo que no es TIRO/AUTOMATICA (7 y 8), así que también en APUNTAR_TIRO y
  APUNTAR_AUTOMATICA (0 y 1), donde el C sí mueve `spin.y`. Lo mismo dicen mal el comentario de `jugador.rs`, el de
  `docs/divergencias.md:248` y el informe de T9. Falta correr la mutación s16 (abajo).

### Mutaciones mías (`traspaso/t9r/mut.py`, en d8fd4ee, `t9_level2p` con `vectores_t9`)

| id | cambio en el juego | resultado |
|---|---|---|
| s01 | A1: tope de OnTouchHealth con VIDA_MAX | **no falla nada** |
| s02 | A1: al reaparecer, el culatazo de LEVEL | **no falla nada** |
| s03 | A4: al reaparecer no toma la altura del arma | **no falla nada** |
| s04 | A2: altura agachado de cada paso a 80 | falla partida_dos_jugadores |
| s05 | A4: agachado también toma la altura del modelo | **no falla nada** |
| s06 | A5: girando a falso solo en PESADA | falla partida_dos_jugadores |
| s07 | A6: profundidad ·20 | **no falla nada** (T9 ya decía que ·12 tampoco) |
| s08 | A6: cabeceo +4 | falla |
| s09 | A6: vertical 3/2 | falla |
| s10 | A7: modo después del cambio de arma | falla |
| s11 | A1: Player_Init, salud 128 | fallan player_init y partida_dos_jugadores |
| s12 | Obj_ApproxDistXZ min/4 | falla obj_approx_dist_xz |
| s13–s16 | NextSlot, BAR→tiro, centro de pie −99, **A5 como el C (modos 0/1)** | **sin correr** (se paró aquí) |

### `t6_m05 guiones_eventos` (punto 5 del encargo)

`traspaso/t9r/t6bis.sh`, con `vectores_t6`; resultados en `t6bis_estado.txt`.
- Pasa en 093c5c7 (el final de T6) y en 7ac494e.
- **Falla desde 2167477** («sim: La explosión daña 9 pasos y tiembla en su primera actualización», de T7): sale un
  evento de muerte solo en el nativo, en 5_3 paso 1180. Sigue fallando en todos los commits de T7, hasta d6abaf8.
- En 7adf8a5 falla 1 evento; en 6661073, 4 (muertes en 4_3 789, 5_4 907, 7_1 858 y 9_2 426); en d8fd4ee, 3 (T9
  movió el corte de 7_1).
- **Falta** seguir la bisección en los commits de T8 (e363ab3 … 3efafdd) para ver cuál pasa de la diferencia de 5_3
  a las de 4_3, 5_4, 7_1 y 9_2.
- Es una regresión de T7 (y la cambia T8): va como error para el REHAZ.
- T7R y T8R no la vieron porque solo corrieron `cargo test --workspace` con `vectores_t7`. Con otros vectores, las
  pruebas tN se saltan o no encuentran nada y pasan. La verificación tiene que correr cada tN con SUS vectores.
  - T9 (`t9/verificar.sh`) lo hace, salvo t4_m04, t5_m03 y t7_m06 en HEAD.

### Verificación de HEAD (d8fd4ee, `traspaso/t9r/verif.sh`)

| comprobación | resultado |
|---|---|
| fmt | 0 |
| clippy | 0 |
| clippy wasm32 | 0 |
| `cargo test --release --workspace` (vectores_t7) | 0 |
| t1_m13 (vectores_t1) | ok |
| t2_m02 (vectores_t2) | ok |
| t3_m01 (vectores_t3) | ok |

Se paró en t4_m04. **Falta:** t4, t5, t6 (falla, ver arriba), t6_carga, t7, t8, t8e, t9, `replay todas`,
`replay oraculo` y comprobar_funciones.

Otras comprobaciones:
- `equivalente_port` de las 170 filas T9 con referencia: 0 mal (`refs_t9.py`, en d8fd4ee). Las otras 53 son
  «ninguno».

### Excepciones

- **Las 48 «sin ejecutar»:** 0 llamadas, también con `asm_`, en los 53 `.llamadas.txt` (`sin_ejecutar.py`).
  `Compartment_CullTree` no corre porque LEVEL2P usa `Compartment_CullTreeAsm` (g_TspCullAsm; 2,27 M llamadas).
  Pero:
  - 7 motivos dicen «gcc -O2 la puede poner en línea». Es falso: el nativo se compila con `-fno-inline`
    (`tools/nativo/build/main.rs:214`).
  - **Ningún potenciador se coge en ninguna corrida.** Todas las llamadas a OnTouch de potenciador devuelven 0:
    FireRate 76, Ricochet 13, DamageUp 65, SwapAmmo 43, Freeze 66, Slow 9, Reverse 42, Random 53, Force 31 y
    Drop 167. Las toca el muerto justo al soltarlas.
    - Por eso no corren Powerup_Grant, Expire, ShowList, CtlLoadSchemeAltered, CtlAxisSetStick y
      CtlDigitalSetButtons.
    - Las corridas «pot» no cumplen su fin. Hacen falta corridas en las que un jugador vivo coja cada potenciador.
- **Las 12 «sin prueba con datos» (Powerup_OnTouch\*):** el motivo no se sostiene.
  - OnTouchHealth tiene 2357 llamadas, `other` tipado. 2 cogen salud (pot_12_5_305 llamada 138: 1743259 →
    2005403) y 2355 la rechazan.
  - Los demás OnTouch tienen el camino del rechazo en sus datos.
  - Hacen falta pruebas por llamada.
- **Las 77 «sin prueba en T9»** (62 más 15 de golpes): no son un motivo válido en bloque.
  - 19 son de método V, con miles o millones de llamadas: inl_DistV 483906, inl_ApproxLen2, inl_MinOf, inl_ToSV,
    PlayerScale, PlayerPitch, Pose_Blend, Powerup_InitAmmo (335) y Powerup_InitWeaponAmmo (340, que se prueban
    como InitHealth), y otras.
  - 31 no tienen fila en ninguna otra tanda: Player_PickSpawnPoint, Player_StartDeath, Player_Respawn,
    Match_ShowResults, Powerup_\*…
  - Hacen falta vectores por llamada, con el estado del nativo de antes y de después, como en T5-T8. Por ejemplo,
    para Player_OnDamage (4472 llamadas), Obj_Hurt (221) y Player_AddKills (128).
  - Lista en `sinprueba.txt`.
- **Radar (parte de A1):** cambia sin prueba del nativo. Radar_Draw es P; se podría contar los segmentos (1,1,1) en
  sus vectores.

### Pasos de acuerdo y hallazgos

- dig_12_2 1162 (la recta de la mira por ángulos): es la divergencia declarada (`divergencias.md:294`). Esa misma
  frase dice que la mira no mira a los otros jugadores, y está desfasada.
- dig_12_5 893: el cuerpo gira con UpdateAim y el jugador anda según ese giro. Contradice
  `divergencias.md:232-242` («la vista … es la que mueve al jugador»): hay que corregir el texto.
- dig_12_3 627: el eje digital (0x22E000 frente a 0x230000) contradice el «igual» de T3 en CtlDigitalUpdate (L+2P).
  Hay que reabrirlo.
- Nota c (el orden de las balas frente a Obj_CollideAll, `mundo.rs`: choques → disparos → proyectiles) no está en
  `divergencias.md`.
- Para comprobar los pasos de acuerdo está preparado `acuerdo.sh`, con las carpetas `oraculo_moh\t9r\acuerdo\vN`
  (cada dig sin `acuerdo.txt`). **Sin correr.**

## Lo que falta

1. Correr s13–s16 (`python mut.py s13 s14 s15 s16`). Sobre todo s16: si `partida_dos_jugadores` pasa con los modos
   0 y 1, A5 debe seguir al C.
2. Acabar la verificación de HEAD (`verif.sh`) y `comprobar_funciones.py`.
3. `commits.sh b44f8b0 0204125 3e79537` (d8fd4ee es HEAD) para ver los commits sanos uno a uno.
4. Seguir la bisección de t6 en T8: `t6bis.sh e363ab3 0d78df7 28d0de1 1b5545e ab63586 e818d0c ff92751 3b9b80c
   061e745 af9d699 d8d72b1 d7266c5 c2c00fd 2378322 0977014 3efafdd`.
5. `acuerdo.sh`: que cada primera diferencia sea la que dice `acuerdo.txt`.
6. Escribir `revision\informes\T9R.md`. Con lo que hay, el veredicto va a ser **SE REHACE**, con estos errores:
   - E1: A5 no sigue al C (modos 0 y 1).
   - E2: arreglos sin prueba que falle: s01, s02, s03, s05 y el radar.
   - E3: las 77 «sin prueba en T9» no valen en bloque.
   - E4: OnTouch\* tienen datos; las corridas pot no cogen ningún potenciador.
   - E5: motivos falsos de «gcc en línea» en 7 filas.
   - E6: la regresión de `t6_m05` (desde 2167477, de T7, y cambiada en T8), que hay que arreglar en el REHAZ.
   - E7: la verificación tiene que correr cada tN con sus vectores.
   - Observaciones: la profundidad de A6 no queda fijada (s07); los textos de `divergencias.md`; el eje digital
     de T3.
7. Los worktrees `T9R`, `T9R_c` y `T9R_mut` ya están quitados: los guiones los crean con `git worktree add --detach`.
