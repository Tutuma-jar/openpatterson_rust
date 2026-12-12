# UBSan en el nativo (fase N2)

## Cómo se compila

```
NATIVO_MODO=ubsan cargo build --release        # en un CARGO_TARGET_DIR aparte
nativo_level --ubsan ubsan.txt [...]
```

El modo `ubsan` (build/main.rs) compila el C del juego como el normal y añade:

- `-fsanitize=undefined -fsanitize=signed-integer-overflow`. El desbordamiento con signo se pide aparte porque
  `-fwrapv`, necesario para dar el resultado de la consola, lo saca de `undefined`;
- `-fsanitize-recover=all`: cada aviso se apunta y el programa sigue;
- `-fno-sanitize=function`: no aplica a C;
- `-fno-sanitize=null`: ver «Decisiones».

clang no trae la biblioteca de UBSan para `i686-pc-windows-msvc`. Los manejadores (`__ubsan_handle_*`) son propios y
están en `c/ubsan.c`. El enlazador ignora la biblioteca que clang pide (`/NODEFAULTLIB:clang_rt.ubsan_standalone*`).
Cada aviso pasa a `src/ubsan.rs`, que guarda cada sitio una sola vez, con las veces, el primer paso y el primer valor.
Al acabar escribe:

```
# archivo:línea:columna	caso	veces	primer_paso	primer_valor
src/level/sky.c:203:24	mul_overflow	8	0	0x00000000
```

Las líneas son las de la copia del decomp que se compila, después de aplicar los parches (`OUT_DIR/c/src/...`), que
pueden no coincidir con las del decomp.

## Resultado

Se corrió 1_1 durante 10 000 pasos sin entrada y cada nivel que existe en el disco durante 2 000 pasos (la lista y la
salida, en `oraculo_moh/ubsan/`). El modo `ubsan` da el mismo estado final que el normal: en 1_1, al paso 10 000,
`semilla=C0A8D786 pos=CD4A0000,01E40000,42450000 salud=00800000` en los dos.

| Sitio | Caso | Qué es | Decisión |
|---|---|---|---|
| `src/level/sky.c:203:24` y `:204:24` (Stars_Init; 152 y 141 veces en todos los niveles) | `mul_overflow` | `len * cos` y `len * sin`. `len = SquareRoot0(r)` con `r = (0x6FFF - y) * (y + 0x6FFF)`; cuando la estrella queda por debajo de `-0x6FFF`, `r` es negativo y `SquareRoot0` del SLUS devuelve un número grande (hasta 0x10000 y pico). El producto se sale de 32 bits. | **Se deja.** En la consola `mult` + `mflo` se quedan con los 32 bits bajos, y el nativo compila con `-fwrapv`: da lo mismo. Para T1: el port tiene que hacer lo mismo con un `r` negativo. Su `raiz0` devuelve 0, mientras que el SLUS devuelve otra cosa (comprobación cruzada del GTE, `SquareRoot0 extremo`). |

| `src/level/inlines.h:115:20` (`inl_Rand`, 2 veces) | `mul_overflow` | `(rand() * n) >> 15` con un `n` grande. | **Se deja.** Envuelve como `mult` + `mflo`. |
| `src/level/projectile.c:407:38` (24 veces) | `add_overflow` | `(partPos[0] << 16) + obj->pos.x` al chocar una bala con un soldado. Con `part = -1` (`Obj_Move`), `partPos` señala delante de la tabla `parts` (lo dice el decomp) y el valor es basura. | **Se deja.** Envuelve como `addu`. El punto medio no se usa con `part = -1`. |
| `src/level/anim.c:513:9` (22 072 veces) | `type_mismatch_alineacion` | `gte_ldsvrtrow0(to)` lee el SVECTOR `to` como palabras de 4 bytes, y `to` está en la pila del x86 alineado a 2. | **Se deja.** En el x86 da igual. En la consola `lwc2` necesita 4 bytes de alineación y el original tiene la variable alineada en su pila: no es un fallo del juego, es la pila del nativo. |
| `src/level/trigger.c:260:17` (`Obj_UpdateTriggers`, 2 343 veces) | `type_mismatch_alineacion` | `set = g_PropertySets[obj->cell]; ents = set->ents;` se lee antes de mirar si `obj->cell == 0xFFFF` (fuera de toda celda): `g_PropertySets[0xFFFF]` cae fuera de la tabla y `set` es basura. | **Se deja.** Con `cell == 0xFFFF` el juego no usa `ents`. En el nativo la lectura no falla porque la basura cae en memoria legible. En la consola `lh` desde una dirección impar daría una excepción de dirección: el original tiene la lectura después de la comprobación, o lee algo par. Para T1: el port no debe leer `ents` con `cell == 0xFFFF`. |

Ninguno cambia el comportamiento del nativo: todos tienen el resultado de la consola o no se usan.

## Decisiones

### Locales sin iniciar: `-ftrivial-auto-var-init=zero` en todos los modos

Fue el hallazgo más grave de la fase. `Trigger_InCylinder` (`src/level/trigger.c`) lee `dx` antes de darle valor:
`unsigned char uninit = dx;` y luego `if (uninit) ... else ...`, con las dos ramas iguales. Es un resto de m2c que se
deja para que gcc reparta los registros como en el original.

Para clang, leer una local sin iniciar y saltar según ese valor es comportamiento indefinido. Con `-O1` dio la función
por inalcanzable. Su cuerpo quedó en la llamada al gancho de entrada, seguida de la función siguiente
(`Trigger_InBox`), y en `Trigger_Contains` la rama del cilindro (`var0 == 1`) pasó a devolver 0. En el modo normal del
nativo, **los disparadores cilíndricos no saltaban nunca**. Con UBSan además el programa se colgaba: tras el aviso, la
ejecución caía en la función siguiente.

La solución es `-ftrivial-auto-var-init=zero` para todo el C: las locales sin iniciar empiezan a 0. En la consola valen
lo que quede en el registro. En este caso las dos ramas son iguales y da lo mismo.

Los avisos de clang (`-Wuninitialized -Wsometimes-uninitialized -Wconditional-uninitialized`) encuentran en todo el C
solo una lectura segura sin iniciar (`trigger.c:26`, la de arriba) y tres posibles:

- `objects.c:1229` (`dist`);
- `script.c:1142` (`res`);
- `game_8001F79C.c:121` (`n`).

Con la opción las cuatro quedan deterministas. Para comprobar que ninguna otra función ha perdido el cuerpo, se buscó
en el desensamblado del programa una función del juego que acabe sin `ret` ni salto y caiga en la siguiente: antes de
la opción había una, `Trigger_InCylinder`; después, ninguna.

El estado de 1_1 cambia: al paso 10 000 la semilla de `rand` pasa de `16CD906B` (N1) a `C0A8D786`.

### `-fno-sanitize=null`

En la consola, leer por un puntero nulo es legal: lee la RAM del núcleo, en las direcciones bajas. El juego lo hace a
menudo. `Flash_Init` copia `*(SVECTOR *) NULL` cuando no hay desplazamiento, y varias funciones leen campos de un
`EntityDef` nulo. El arnés atiende esos accesos y los cuenta por función con `--bajas`.

Con el chequeo `null`, cuando clang ve que el puntero es nulo seguro, da por inalcanzable lo que sigue al aviso y la
ejecución cae en la función siguiente (pasó en `Trigger_Contains`). Por eso se quita. Siguen los chequeos de
alineación y de tamaño de objeto (`type_mismatch_alineacion`, `type_mismatch_tamano`).

### Desbordamientos con signo

Se piden aparte (`-fsanitize=signed-integer-overflow`) aunque el nativo compile con `-fwrapv`: así se ven los sitios
en que el resultado depende de que la aritmética envuelva como en el R3000. Ninguno se cambia: con `-fwrapv` el
resultado ya es el de la consola. Cada uno es un punto que el port tiene que hacer con `wrapping_*`.
