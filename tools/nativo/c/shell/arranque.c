/*
 * Volcado de la shell (nativo_shell), en C con los tipos de shell.h.
 *
 * La shell arranca como en la consola: el SLUS con su .bss a cero y g_GameOpts a cero, que Shell_Init rellena. El
 * paso del arnés es g_ShellFrame (un fotograma de la shell por vuelta de shell_entry). Formato en FORMATO.md.
 */
#include "game.h"

extern s32 g_ShellFrame;
extern u32 g_PadBits1;
extern u32 nat_semilla_rand(void);

extern u32 nat_interpreta(u32 dir, u32 a0, u32 a1, u32 a2, u32 a3);

/* SetBackColor de libgte (registros de control del GTE), interpretada del SLUS (src/sdk.rs). En LEVEL hay una
 * función del juego con el mismo nombre, por eso esta va aquí y no en la lista de src/sdk.rs. */
void SetBackColor(s32 r, s32 g, s32 b) {
    nat_interpreta(0x80020A58, (u32) r, (u32) g, (u32) b, 0);
}

/* Sin uso en la shell: la arranca vacía, como el SLUS. Está para que el arnés común enlace. */
void nat_arranque_opciones(s32 mision, s32 nivel, s32 dificultad) {
    (void) mision;
    (void) nivel;
    (void) dificultad;
}

static char *hex(char *p, u32 v) {
    s32 i;

    for (i = 7; i >= 0; i--) {
        u32 d = (v >> (i * 4)) & 0xF;

        *p++ = d < 10 ? '0' + d : 'A' + d - 10;
    }
    return p;
}

static char *texto(char *p, const char *s) {
    while (*s) {
        *p++ = *s++;
    }
    return p;
}

/* Un nombre de pantalla o de elemento (hasta 0x1C bytes), con '_' en lugar de espacios para que la línea se parta
 * por espacios. */
static char *nombre(char *p, const char *s) {
    s32 i;

    for (i = 0; i < 0x1C && s[i] != 0; i++) {
        *p++ = (s[i] == ' ' || s[i] < 0x21 || s[i] > 0x7E) ? '_' : s[i];
    }
    if (i == 0) {
        *p++ = '-';
    }
    return p;
}

/* FNV-1a de 32 bits de las opciones y el progreso guardados (los 0x780 bytes de g_GameOpts). */
static u32 suma_opciones(void) {
    u8 *b = (u8 *) &g_GameOpts;
    u32 h = 0x811C9DC5;
    s32 i;

    for (i = 0; i < 0x780; i++) {
        h = (h ^ b[i]) * 0x01000193;
    }
    return h;
}

/* Línea del volcado de la shell: fotograma, semilla de rand, pantalla, cursor (id y nombre del elemento), opción
 * del elemento (su índice o -1), lo que se lanza (g_LaunchMode, g_LaunchMission, g_LaunchLevel: Game_SetLaunch),
 * la dificultad, g_ShellDone, la suma de g_GameOpts y los botones del mando 1 que leyó Pad_Update en el fotograma
 * (g_PadBits1, a lógica positiva): con ellos el port repite la entrada fotograma a fotograma (tools/oraculo). */
s32 nat_volcado(char *out) {
    char *p = out;
    Menu *m = g_pCurMenu;
    MenuItem *it = m != NULL ? m->cur : NULL;

    p = texto(p, "paso=");
    p = hex(p, (u32) g_ShellFrame);
    p = texto(p, " semilla=");
    p = hex(p, nat_semilla_rand());
    p = texto(p, " menu=");
    if (m != NULL) {
        p = nombre(p, m->name);
    } else {
        p = texto(p, "-");
    }
    p = texto(p, " cursor=");
    if (it != NULL) {
        p = hex(p, (u32) it->id);
        *p++ = ':';
        p = nombre(p, it->name);
        p = texto(p, " opcion=");
        p = hex(p, it->option != NULL ? (u32) it->option->index : 0xFFFFFFFF);
    } else {
        p = texto(p, "- opcion=-");
    }
    p = texto(p, " lanzar=");
    p = hex(p, (u32) g_LaunchMode);
    p = texto(p, " mision=");
    p = hex(p, (u32) g_LaunchMission);
    p = texto(p, " nivel=");
    p = hex(p, (u32) g_LaunchLevel);
    p = texto(p, " dificultad=");
    p = hex(p, (u32) g_GameOpts.difficulty);
    p = texto(p, " hecho=");
    p = hex(p, (u32) g_ShellDone);
    p = texto(p, " opciones=");
    p = hex(p, suma_opciones());
    p = texto(p, " mando=");
    p = hex(p, (u32) g_PadBits1 & 0xFFFF);
    *p = 0;
    return p - out;
}

/* El paso del arnés: el fotograma de la shell. */
s32 nat_tick(void) {
    return g_ShellFrame;
}

/* La shell no tiene jugador. */
s32 nat_salida_jugador(s32 *xyz) {
    (void) xyz;
    return 0;
}
