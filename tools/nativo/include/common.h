/*
 * Envoltorio del include/common.h del decomp para el nativo. Va delante en la ruta de búsqueda (-I), así que los
 * `#include "common.h"` del decomp llegan aquí; el original entra con `#include_next`.
 * - include_asm.h: sin el asm de splat (INCLUDE_ASM/INCLUDE_RODATA no dejan nada: los datos y cadenas que citan los
 *   carga el arnés del disco en su dirección original) ni el relleno (ASM_PAD/RODATA_PAD).
 * - gte.h: lo sustituye gte_nativo.h (cada macro, llamadas al GTE en software del arnés).
 * gpu.h y pad.h del decomp entran tal cual: son C llano.
 */
#ifndef NATIVO_COMMON_H
#define NATIVO_COMMON_H

#define INCLUDE_ASM_H
#define INCLUDE_ASM(FOLDER, NAME)
#define INCLUDE_RODATA(FOLDER, NAME)
#define ASM_PAD(N)
#define RODATA_PAD(N)

#define GTE_H

#include_next "common.h"

#include "gte_nativo.h"

#endif /* NATIVO_COMMON_H */
