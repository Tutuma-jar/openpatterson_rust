/*
 * Arranque directo de un nivel y volcado mínimo, en C con los tipos de level.h.
 *
 * Sin la shell, el arnés deja g_GameOpts como lo dejaría ella al empezar una partida nueva en la misión y el nivel
 * pedidos: Opts_SetDefaults (memset de 0x780 y valores por defecto), Opts_NewGame (progreso nuevo) y Game_SetLaunch
 * (misión y nivel). Los valores salen del C de la shell del decomp (src/shell), no del port.
 */
#include "game.h"

/* Calib_ResetRange de la shell: centro y cuatro esquinas de una palanca. */
static void calib(u8 *p) {
    p[0] = 0x80; p[1] = 0x80; /* centro */
    p[2] = 0x00; p[3] = 0x00; /* mínimo */
    p[4] = 0xFF; p[5] = 0x00; /* arriba a la derecha */
    p[6] = 0xFF; p[7] = 0xFF; /* máximo */
    p[8] = 0x00; p[9] = 0xFF; /* abajo a la izquierda */
}

/* Ranura de g_GameOpts.mis de una misión (desde 0): las cinco primeras van seguidas, las tres últimas saltan una. */
static s32 ranura(s32 mision) {
    return mision < 5 ? mision : mision + 1;
}

/* Solo la shell vuelve de un nivel (--vuelta, c/shell/arranque.c): aquí no hace nada. */
void nat_shell_vuelta(const s32 *kv, s32 n) {
    (void) kv;
    (void) n;
}

void nat_arranque_opciones(s32 mision, s32 nivel, s32 dificultad) {
    GameOpts *o = &g_GameOpts;
    u8 *b = (u8 *) o;
    s32 i, j, k;

    /* Opts_SetDefaults. */
    for (i = 0; i < 0x780; i++) {
        b[i] = 0;
    }
    o->musicVolume = 4;
    o->sfxVolume = 4;
    o->lives = 5;
    o->sfxStatus = 0;
    o->p1DualShock = 1;
    o->p1Vibration = 1;
    o->p1AutoAim = 1;
    o->p2DualShock = 1;
    o->p2Vibration = 1;
    o->p2AutoAim = 1;
    o->p1Config = 1;
    o->p2Config = 1;
    calib(&o->p1Pad1CenterX);
    calib(&o->p1Pad2CenterX);
    calib(&o->p2Pad1CenterX);
    calib(&o->p2Pad2CenterX);
    /* Opts_NewGame. */
    o->unlocked = 0x7F;
    o->mpStages = 0x1F;
    for (i = 0; i < 9; i++) {
        for (j = 0; j < 4; j++) {
            LevelRec *l = &o->mis[i].lv[j];

            l->open = 0;
            l->rating = -1;
            for (k = 0; k < 13; k++) {
                l->ammo[k] = 0xFFFF;
            }
            l->health = j == 0 ? 0x800000 : 0;
        }
    }
    o->mis[0].lv[0].open = 1;
    o->medalCode = 0;
    /* Game_SetLaunch. */
    o->mission = ranura(mision);
    o->level = nivel;
    o->difficulty = dificultad;
}

/* Escribe en `out` la línea del volcado: paso, semilla de rand, y posición y salud del jugador (en LEVEL2P, de los dos).
 * Devuelve su longitud. */
extern u32 nat_semilla_rand(void);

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

s32 nat_volcado(char *out) {
    char *p = out;
    Obj *pl = g_pPlayerObj;

    p = texto(p, "paso=");
    p = hex(p, (u32) g_TickCount);
    p = texto(p, " semilla=");
    p = hex(p, nat_semilla_rand());
    if (pl != NULL) {
        p = texto(p, " pos=");
        p = hex(p, (u32) pl->pos.x);
        *p++ = ',';
        p = hex(p, (u32) pl->pos.y);
        *p++ = ',';
        p = hex(p, (u32) pl->pos.z);
        p = texto(p, " salud=");
        p = hex(p, (u32) pl->health);
    } else {
        p = texto(p, " sin_jugador");
    }
#ifdef LEVEL2P
    /* La partida a dos: también el segundo jugador. */
    pl = g_pPlayerObj2;
    if (pl != NULL) {
        p = texto(p, " pos2=");
        p = hex(p, (u32) pl->pos.x);
        *p++ = ',';
        p = hex(p, (u32) pl->pos.y);
        *p++ = ',';
        p = hex(p, (u32) pl->pos.z);
        p = texto(p, " salud2=");
        p = hex(p, (u32) pl->health);
    } else {
        p = texto(p, " sin_jugador2");
    }
#endif
    *p = 0;
    return p - out;
}

/* Paso de la lógica (g_TickCount) y si hay jugador, para el arnés. */
s32 nat_tick(void) {
    return g_TickCount;
}

/* La salida del jugador (su entidad de inicio, como Player_PlaceAtStart): para comprobar la posición inicial. */
s32 nat_salida_jugador(s32 *xyz) {
    Obj *pl = g_pPlayerObj;
    SceneCtl *scene;
    Entity *ent;
    s32 i;

    if (pl == NULL || g_pSceneObj == NULL) {
        return 0;
    }
    scene = g_pSceneObj->ctl;
    ent = scene->entityList;
    for (i = 0; i < scene->numEntities; i++, ent++) {
        if (ent->def != NULL && ent->def->type == ETYPE_START && ent->def->var5 == ((PlayerCtl *) pl->ctl)->pad) {
            xyz[0] = ent->def->pos.vx << 16;
            xyz[1] = ent->def->pos.vy << 16;
            xyz[2] = ent->def->pos.vz << 16;
            return 1;
        }
    }
    return 0;
}
