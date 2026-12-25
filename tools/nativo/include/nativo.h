/*
 * Incluido a la fuerza (-include) delante de cada unidad del decomp en el nativo.
 *
 * La libc del juego es la de PSY-Q (en el SLUS, en asm), no la del sistema. Sus nombres chocan con los de la CRT de
 * MSVC que enlaza Rust, así que el C del juego los ve con el prefijo `psx_`, y el arnés (c/libc.c y src/) da esas
 * funciones con el comportamiento de la consola. El renombrado es solo de nombres: el C del decomp no cambia.
 */
#ifndef NATIVO_H
#define NATIVO_H

#define memcpy psx_memcpy
#define memset psx_memset
#define memmove psx_memmove
#define memcmp psx_memcmp
#define bzero psx_bzero
#define strcpy psx_strcpy
#define strncpy psx_strncpy
#define strlen psx_strlen
#define strcmp psx_strcmp
#define strncmp psx_strncmp
#define strcat psx_strcat
#define printf psx_printf
#define sprintf psx_sprintf
#define puts psx_puts
#define rand psx_rand
#define srand psx_srand
#define tolower psx_tolower
#define toupper psx_toupper
#define atol psx_atol
#define atoi psx_atoi
#define abs psx_abs
#define labs psx_labs
#define malloc psx_malloc
#define calloc psx_calloc
#define free psx_free
#define exit psx_exit
#define main psx_main
#define __builtin_new psx_builtin_new
#define __builtin_delete psx_builtin_delete

/* Fin del programa: `break` de MIPS (ASSERT_FAIL, FATAL_STOP, el `break` del asm). El arnés lo apunta y para. */
void nat_break(unsigned int code);

/* La pila de MIPS que usa el asm transliterado del SLUS (registro $sp). SetSp la cambia; la del x86 no se mueve. */
extern unsigned int nat_mips_sp;

/* Fin de un fotograma de LEVEL (parches/n2_fotograma.txt): traza por paso y registro de llamadas. */
void nat_fin_fotograma(void);
/* Salida de Frame_Sync (parches/n3_tras_espera.txt): la traza, con --traza-tras-espera. */
void nat_tras_espera(void);
/* Sound_Play, para --presentacion (parches/n3_sonido.txt, src/presentacion.rs). */
void nat_sonido(int banco, int muestra, int vol, int vol_azar, int tono, int tono_azar, int bucle, int alcance,
                int banderas);
/* Lo que pide a las voces el jugador `jugador` (1 o 2; con 0 no apunta nada): un Sound_Play, o con `pasos` un
   Sound_FadeOutObj, para --presentacion (parches/f15_voces.txt). */
void nat_voces(int jugador, int banco, int muestra, int pasos);

/* Pause_Update: lo que lee de los mandos y el estado de la pausa al volver, para --pausa (parches/t1_pausa.txt);
   nat_pausa_empieza, antes de la llamada, empieza a juntar sus Sound_Play. */
void nat_pausa_empieza(void);
void nat_pausa(int vuelve, int start, int lados, int cruz, int cruz_abajo, int analogico, int lateral, int giro,
               int pausa, int confirmar, int continuar, int no, int sostenida, int armada, int espera,
               int lateral_previo, int giro_previo);

/* ObjFromHandle (inline = 0) o inl_ObjFromHandle (1) con un handle caducado que da el objeto nuevo de su hueco
   (parches/t1_handles.txt): se apunta en el registro. */
void nat_handle_caducado(int pedido, int actual, int inl);

/* Entrega los callbacks de CD pendientes (la interrupción del CD) y devuelve `p` (parches/cd_espera.txt). */
void *nat_cd_sondea(void *p);

#endif /* NATIVO_H */
