/*
 * Volcado de la shell (nativo_shell), en C con los tipos de shell.h.
 *
 * La shell arranca como en la consola: el SLUS con su .bss a cero y g_GameOpts a cero, que Shell_Init rellena. El
 * paso del arnés es g_ShellFrame (un fotograma de la shell por vuelta de shell_entry). Formato en FORMATO.md.
 */
#include "game.h"

extern s32 g_ShellFrame;
extern s32 g_TitleVoiceChan;
extern u32 g_PadBits1;
extern u32 g_PadBits2;
extern s32 g_PadType[];
extern s32 g_PadType2;
extern u8 g_PadBuf0[];
extern u8 g_PadBuf1[];
extern u8 g_Pad1LeftX, g_Pad1LeftY, g_Pad1RightX, g_Pad1RightY;
extern u8 g_Pad2LeftX, g_Pad2LeftY, g_Pad2RightX, g_Pad2RightY;
extern s32 g_CurPlayer;
extern s32 g_CalibStick;
extern s32 g_CalibStep;
extern u8 g_CalibLeaving;
extern u32 nat_semilla_rand(void);
/* La pantalla del nombre (pname_menu.c) y lo que la abre (F6). */
extern s32 g_PNameLen;
extern u8 g_PNameText[];
/* La variante del título (title_menu.c, F8); g_TitleCount está en globals.h. */
extern s32 g_TitleVariant;
/* La partida entre jugadores (play_menu.c, uniform_menu.c, mult_opt_menu.c, F10b); g_MultStage y los personajes están
 * en globals.h. */
extern s32 g_MultLimit;
extern s32 g_MultWeapons;
extern s32 g_MultExitReason;
extern u8 g_UniformLocked1;
extern u8 g_UniformLocked2;

/* Las pantallas de guardar y de cargar (save_menu.c, load_menu.c, F13). */
extern u8 g_SaveListOn;
extern s32 g_SaveStep;
extern s32 g_SavePrompt;
extern s32 g_SaveDelay;
extern s32 g_SaveStepDelay;
extern s32 g_SaveSlot;
extern u8 g_LoadListOn;
extern s32 g_LoadStep;
extern s32 g_LoadPrompt;
extern s32 g_LoadDelay;
extern s32 g_LoadStepDelay;
extern s32 g_LoadSlot;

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

/* `n` bytes en hexadecimal, dos cifras cada uno, en orden. */
static char *bytes(char *p, const u8 *b, s32 n) {
    s32 i;

    for (i = 0; i < n; i++) {
        u32 d = b[i] >> 4;

        *p++ = d < 10 ? '0' + d : 'A' + d - 10;
        d = b[i] & 0xF;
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

/* FNV-1a de 32 bits que sigue con los bytes de `v` (little endian, `n` bytes). */
static u32 fnv(u32 h, u32 v, s32 n) {
    s32 i;

    for (i = 0; i < n; i++) {
        h = (h ^ ((v >> (i * 8)) & 0xFF)) * 0x01000193;
    }
    return h;
}

/* Los totales de la partida (lo que suma Progress_AddStats y lo que pone la contraseña de la medalla), en este orden:
 * shots, hits, hitsTaken, propsBroken, kills, los siete por zona, weaponKills[13], evalPicNew y medalCode, cada uno
 * en 4 bytes (FORMATO.md). */
static u32 suma_totales(void) {
    GameOpts *o = &g_GameOpts;
    u32 h = 0x811C9DC5;
    s32 i;

    h = fnv(h, o->shots, 4);
    h = fnv(h, o->hits, 4);
    h = fnv(h, o->hitsTaken, 4);
    h = fnv(h, o->propsBroken, 4);
    h = fnv(h, o->kills, 4);
    h = fnv(h, o->hitsHead, 4);
    h = fnv(h, o->hitsTorso, 4);
    h = fnv(h, o->hitsPart8, 4);
    h = fnv(h, o->hitsLegA, 4);
    h = fnv(h, o->hitsArmA, 4);
    h = fnv(h, o->hitsLegB, 4);
    h = fnv(h, o->hitsArmB, 4);
    for (i = 0; i < 13; i++) {
        h = fnv(h, o->weaponKills[i], 4);
    }
    h = fnv(h, o->evalPicNew, 4);
    h = fnv(h, o->medalCode, 4);
    return h;
}

/* Los registros de las 10 misiones (GameOpts.mis): por nivel, la munición (13 de 2 bytes), la nota (2), la salud (4)
 * y si está abierto (4); tras los cuatro niveles, done y played (4 y 4). */
static u32 suma_misiones(void) {
    u32 h = 0x811C9DC5;
    s32 m, l, i;

    for (m = 0; m < 10; m++) {
        MisRec *r = &g_GameOpts.mis[m];

        for (l = 0; l < 4; l++) {
            for (i = 0; i < 13; i++) {
                h = fnv(h, (u16) r->lv[l].ammo[i], 2);
            }
            h = fnv(h, (u16) r->lv[l].rating, 2);
            h = fnv(h, (u32) r->lv[l].health, 4);
            h = fnv(h, (u32) r->lv[l].open, 4);
        }
        h = fnv(h, (u32) r->done, 4);
        h = fnv(h, (u32) r->played, 4);
    }
    return h;
}

/* Lo que se ve de la pantalla actual (F13): los elementos deshabilitados y los ocultos (un bit por elemento, en orden)
 * y las imágenes ocultas del fondo y luego de cada elemento (FNV-1a, un byte por imagen). */
static char *visible(char *p, Menu *m) {
    u32 deshabilitados = 0;
    u32 ocultos = 0;
    u32 imagenes = 0x811C9DC5;
    MenuItem *it;
    MenuImage *im;
    s32 i;

    if (m != NULL) {
        if (m->backdrop != NULL) {
            for (im = m->backdrop->firstOption; im != NULL; im = im->next) {
                imagenes = fnv(imagenes, im->hidden != 0, 1);
            }
        }
        for (i = 0, it = m->first; it != NULL; it = it->next, i++) {
            deshabilitados |= (u32) (it->disabled != 0) << (i & 31);
            ocultos |= (u32) (it->hidden != 0) << (i & 31);
            for (im = it->firstOption; im != NULL; im = im->next) {
                imagenes = fnv(imagenes, im->hidden != 0, 1);
            }
        }
    }
    p = texto(p, " deshabilitados=");
    p = hex(p, deshabilitados);
    p = texto(p, " ocultos=");
    p = hex(p, ocultos);
    p = texto(p, " imagenes=");
    return hex(p, imagenes);
}

/* La pantalla de guardar o la de cargar, si es la actual (F13): el paso, el mensaje, si se dibuja la lista, la línea
 * elegida, las dos esperas (la de la máquina abajo) y las líneas de la lista (FNV-1a de los 10 bytes del nombre y el
 * número de cada una; 0 sin la lista a la vista). Sin la pantalla, o hasta que entra (OnEnter reserva `work`), ceros. */
static char *tarjeta(char *p, Menu *m) {
    s32 guardar = m != NULL && m == FindMenuByName("m_save");
    s32 cargar = m != NULL && m == FindMenuByName("m_load");
    u32 v[6];
    static const char *const campos[6] = {" tar_paso=",    " tar_mensaje=", " tar_lista=",
                                          " tar_elegida=", " tar_esperas=", " tar_lineas="};
    s32 i, j;

    for (i = 0; i < 6; i++) {
        v[i] = 0;
    }
    if ((guardar && ((SaveData *) m->data)->work != NULL) || (cargar && ((LoadData *) m->data)->work != NULL)) {
        SaveData *s = (SaveData *) m->data;
        LoadData *c = (LoadData *) m->data;

        v[0] = (u32) (guardar ? g_SaveStep : g_LoadStep);
        v[1] = (u32) (guardar ? g_SavePrompt : g_LoadPrompt);
        v[2] = guardar ? g_SaveListOn : g_LoadListOn;
        v[3] = (u32) (guardar ? g_SaveSlot : g_LoadSlot);
        v[4] = (u32) (guardar ? g_SaveStepDelay : g_LoadStepDelay) |
               ((u32) (guardar ? g_SaveDelay : g_LoadDelay) << 16);
        v[5] = v[2] ? 0x811C9DC5 : 0;
        for (i = 0; v[2] && i < 15; i++) {
            for (j = 0; j < 10; j++) {
                v[5] = fnv(v[5], guardar ? s->lineName[i][j] : c->lineName[i][j], 1);
            }
            v[5] = fnv(v[5], (u32) (guardar ? s->lineNum[i] : c->lineNum[i]), 4);
        }
    }
    for (i = 0; i < 6; i++) {
        p = texto(p, campos[i]);
        p = hex(p, v[i]);
    }
    return p;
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
    /* El progreso y las opciones de g_GameOpts campo a campo (FORMATO.md), lo que el port lleva en su Progreso. */
    p = texto(p, " musica=");
    p = hex(p, (u32) g_GameOpts.musicVolume);
    p = texto(p, " efectos=");
    p = hex(p, (u32) g_GameOpts.sfxVolume);
    p = texto(p, " estereo=");
    p = hex(p, (u32) g_GameOpts.sfxStatus);
    p = texto(p, " fondo=");
    p = hex(p, (u32) g_GameOpts.ambienceOnly);
    p = texto(p, " en_curso=");
    p = hex(p, (u32) g_GameOpts.curMission);
    p = texto(p, " niveles=");
    {
        s32 i;

        for (i = 0; i < 8; i++) {
            u32 d = (u32) g_Missions[i].level & 0xF;

            *p++ = d < 10 ? '0' + d : 'A' + d - 10;
        }
    }
    p = texto(p, " medallas=");
    p = hex(p, (u32) g_GameOpts.medals);
    p = texto(p, " trucos=");
    p = hex(p, (u32) g_GameOpts.cheats);
    p = texto(p, " activos=");
    p = hex(p, (u32) g_GameOpts.cheatsOn);
    p = texto(p, " abiertos=");
    p = hex(p, (u32) g_GameOpts.unlocked);
    p = texto(p, " escenarios=");
    p = hex(p, g_GameOpts.mpStages);
    p = texto(p, " totales=");
    p = hex(p, suma_totales());
    p = texto(p, " misiones=");
    p = hex(p, suma_misiones());
    p = texto(p, " sin_guardar=");
    p = hex(p, (u32) g_UnsavedProgress);
    p = texto(p, " razon=");
    p = hex(p, (u32) g_LevelExitReason);
    p = texto(p, " nota=");
    p = hex(p, (u32) (s32) g_OverallRating);
    /* El estado de la voz que vigila el título tras la opción 3, g_VoiceStatus[g_TitleVoiceChan] (1 si suena), el
       mismo byte que lee TitleMenu_OnCommand (sin voz libre, g_TitleVoiceChan es -1): el port lo recibe de la
       aplicación. */
    p = texto(p, " voz=");
    p = hex(p, (u32) g_VoiceStatus[g_TitleVoiceChan]);
    /* La galería (F5): la serie elegida (GalleryData.set de m_gallery; -1 sin serie, o sin la pantalla creada) y las
       diapositivas, g_SlideSet y g_SlideIndex. */
    {
        Menu *g = FindMenuByName("m_gallery");
        GalleryData *d = g != NULL ? (GalleryData *) g->data : NULL;

        p = texto(p, " galeria=");
        p = hex(p, d != NULL ? (u32) d->set : 0xFFFFFFFF);
        p = texto(p, " diapositivas=");
        p = hex(p, (u32) g_SlideSet);
        p = texto(p, " diapositiva=");
        p = hex(p, (u32) g_SlideIndex);
    }
    /* El nombre (F6): los 0xB bytes de GameOpts.name, g_PlayerNamed, lo tecleado en la pantalla del nombre
       (g_PNameText, 0xB bytes, y g_PNameLen) y g_SaveFromMission (se guarda desde el fin de misión). */
    p = texto(p, " nombre=");
    p = bytes(p, (const u8 *) g_GameOpts.name, 0xB);
    p = texto(p, " con_nombre=");
    p = hex(p, (u32) g_PlayerNamed);
    p = texto(p, " tecleado=");
    p = bytes(p, g_PNameText, 0xB);
    p = texto(p, " largo=");
    p = hex(p, (u32) g_PNameLen);
    p = texto(p, " desde_mision=");
    p = hex(p, (u32) g_SaveFromMission);
    /* El mando (F7): el segundo mando (g_PadBits2), la conexión de los dos (g_PadBufN[0] == 0) y su tipo
       (g_PadType), los sticks de cada uno como los deja Pad_Update (izquierdo x e y, derecho x e y), g_CurPlayer, la
       parte del mando de g_GameOpts (de p1InvertY, 0xDC, a p2Config, 0x10C, incluido: trece s32) y las calibraciones
       (p1Pad1 a p2Pad2, 0x114 a 0x13C, sin p2DualShock en 0x128), y el estado de la calibración (g_CalibStep,
       g_CalibStick, g_CalibLeaving). */
    p = texto(p, " mando2=");
    p = hex(p, (u32) g_PadBits2 & 0xFFFF);
    p = texto(p, " conectados=");
    p = hex(p, (u32) (g_PadBuf0[0] == 0) | ((u32) (g_PadBuf1[0] == 0) << 4));
    p = texto(p, " tipos=");
    p = hex(p, (u32) g_PadType[0] | ((u32) g_PadType2 << 4));
    {
        u8 e[8];

        e[0] = g_Pad1LeftX;
        e[1] = g_Pad1LeftY;
        e[2] = g_Pad1RightX;
        e[3] = g_Pad1RightY;
        e[4] = g_Pad2LeftX;
        e[5] = g_Pad2LeftY;
        e[6] = g_Pad2RightX;
        e[7] = g_Pad2RightY;
        p = texto(p, " sticks=");
        p = bytes(p, e, 8);
    }
    p = texto(p, " jugador=");
    p = hex(p, (u32) g_CurPlayer);
    p = texto(p, " control=");
    p = bytes(p, (const u8 *) &g_GameOpts.p1InvertY, 0x34);
    p = texto(p, " calibracion=");
    p = bytes(p, &g_GameOpts.p1Pad1CenterX, 0x14);
    p = bytes(p, &g_GameOpts.p2Pad1CenterX, 0x14);
    p = texto(p, " calib=");
    p = hex(p, (u32) g_CalibStep | ((u32) g_CalibStick << 4) | ((u32) g_CalibLeaving << 8));
    /* El título (F8): g_TitleCount (del SLUS: cuenta las creaciones del título y los flancos de los botones de la
       shell) y la variante que eligió TitleMenu_Create con su paridad (g_TitleVariant: mtitle1 o mtitle2). */
    p = texto(p, " cuenta_titulo=");
    p = hex(p, (u32) g_TitleCount);
    p = texto(p, " titulo=");
    p = hex(p, (u32) g_TitleVariant);
    /* La partida entre jugadores (F10b): las opciones que lee LEVEL2P (g_MultLimit, g_MultWeapons, g_MultStage y los
       personajes, g_MultChar1 y g_MultChar2, el 1 en los 16 bits de abajo), quién ha fijado el suyo en m_uniform (un
       nibble por jugador, el 1 abajo), qué imágenes se ven del fondo de m_play (los bits 3 a 8, el ventilador; el 9 y
       el 10, el aviso) y g_MultExitReason. */
    p = texto(p, " limite=");
    p = hex(p, (u32) g_MultLimit);
    p = texto(p, " armas=");
    p = hex(p, (u32) g_MultWeapons);
    p = texto(p, " escenario=");
    p = hex(p, (u32) g_MultStage);
    p = texto(p, " personajes=");
    p = hex(p, ((u32) g_MultChar1 & 0xFFFF) | ((u32) g_MultChar2 << 16));
    p = texto(p, " fijados=");
    p = hex(p, (u32) g_UniformLocked1 | ((u32) g_UniformLocked2 << 4));
    {
        Menu *g = FindMenuByName("m_uniform");
        MenuItem *u = g != NULL ? g->first : NULL;

        /* El uniforme que marca cada jugador en m_uniform (sus dos elementos, en orden). */
        p = texto(p, " marcados=");
        p = hex(p, u != NULL && u->next != NULL ? (u32) u->option->index | ((u32) u->next->option->index << 16) : 0);
    }
    {
        Menu *g = FindMenuByName("m_play");
        u32 v = 0;
        s32 i;

        for (i = 3; g != NULL && i < 11; i++) {
            MenuImage *im = FindOption(g->backdrop, i);

            v |= (u32) (im != NULL && im->hidden == 0) << i;
        }
        p = texto(p, " jugar=");
        p = hex(p, v);
    }
    p = texto(p, " razon_dos=");
    p = hex(p, (u32) g_MultExitReason);
    p = tarjeta(p, m);
    p = visible(p, m);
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

/* La vuelta de un nivel (--vuelta): la shell arranca como al volver de LEVEL, no como al encender. Pone una partida
 * nueva (Opts_SetDefaults, Opts_NewGame), le aplica el progreso pedido y deja el resultado del nivel en las globales
 * del SLUS que llena LEVEL (UpdateLevelStats, Level_Exit, Enemy_OnDamage): g_LevelResult, g_LevelExitReason, las
 * estadísticas g_Level* y lo lanzado (g_LaunchMode, g_LaunchMission, g_LaunchLevel). `kv` son pares (clave, valor);
 * las claves, en src/principal.rs (`VUELTA`). */
extern s32 g_LevelHitsPart3, g_LevelHitsPart4, g_LevelHitsPart7, g_LevelHitsLegs, g_LevelHitsArms;

void nat_shell_vuelta(const s32 *kv, s32 n) {
    s32 parte[17];
    s32 i;
    s32 mision = 0;
    s32 nivel = 0;
    s32 *p[17];

    for (i = 0; i < 17; i++) {
        parte[i] = 0;
    }
    Opts_SetDefaults();
    Opts_NewGame();
    g_ShowLegal = 0;
    g_LaunchMode = LAUNCH_MISSION;
    g_LevelExitReason = REASON_WON;
    memset(&g_LevelResult, 0, sizeof(g_LevelResult));
    for (i = 0; i < 13; i++) {
        g_LevelResult.weapons[i].ammo = -1;
    }
    for (i = 0; i < n; i++) {
        s32 k = kv[2 * i];
        s32 v = kv[2 * i + 1];

        if (k == 1) {
            mision = v;
        } else if (k == 2) {
            nivel = v;
        } else if (k == 3) {
            g_LevelExitReason = v;
        } else if (k == 4) {
            g_LevelResult.complete = v;
        } else if (k == 5) {
            g_LevelResult.health = v;
        } else if (k == 6) {
            g_LevelResult.numObjectives = v;
        } else if (k == 7) {
            g_LevelResult.numDone = v;
        } else if (k == 8) {
            g_LevelShots = v;
        } else if (k == 9) {
            g_LevelHits = v;
        } else if (k == 10) {
            g_LevelHitsTaken = v;
        } else if (k == 11) {
            g_LevelPropsBroken = v;
        } else if (k == 12) {
            g_LevelKills = v;
        } else if (k == 13) {
            g_LaunchMode = v;
        } else if (k == 14) {
            g_GameOpts.medals = v;
        } else if (k == 15) {
            g_GameOpts.cheats = v;
        } else if (k == 16) {
            g_GameOpts.medalCode = v;
        } else if (k == 17) {
            g_SaveDone = v;
        } else if (k == 18) {
            g_UnsavedProgress = v;
        } else if (k == 19) {
            g_PlayerNamed = v;
        } else if (k == 20) {
            g_TitleCount = v; /* lo que contó la shell antes del nivel; Shell_Init le suma la creación del título */
        } else if (k == 21) {
            g_MultLimit = v;
        } else if (k == 22) {
            g_MultWeapons = v;
        } else if (k == 23) {
            g_MultStage = v;
        } else if (k == 24) {
            g_MultChar1 = (void *) v;
        } else if (k == 25) {
            g_MultChar2 = v;
        } else if (k == 26) {
            g_MultExitReason = v; /* la razón de antes de la partida, que Shell_Init repone (LAUNCH_MULTI) */
        } else if (k >= 100 && k < 117) {
            parte[k - 100] = v;
        } else if (k >= 200 && k < 213) {
            g_LevelResult.weapons[k - 200].kills = v;
        } else if (k >= 300 && k < 313) {
            g_LevelResult.weapons[k - 300].ammo = v;
        } else if (k >= 400 && k < 440) {
            g_GameOpts.mis[(k - 400) / 4].lv[(k - 400) % 4].rating = v;
        } else if (k >= 500 && k < 540) {
            g_GameOpts.mis[(k - 500) / 4].lv[(k - 500) % 4].open = v;
        } else if (k >= 600 && k < 610) {
            g_GameOpts.mis[k - 600].played = v;
        } else if (k >= 700 && k < 710) {
            g_GameOpts.mis[k - 700].done = v;
        } else if (k >= 800 && k < 808) {
            g_Missions[k - 800].level = v;
        }
    }
    /* Lo lanzado, como lo deja Game_SetLaunch: la misión en curso y su nivel. */
    g_GameOpts.curMission = mision;
    g_Missions[mision].level = nivel;
    g_GameOpts.curLevel = nivel;
    g_LaunchMission = mision;
    g_LaunchLevel = nivel;
    g_GameOpts.mission = g_Missions[mision].slot;
    g_GameOpts.level = nivel;
    /* Los golpes por pieza como los cuenta Enemy_OnDamage: la cabeza es la pieza 0; el tronco, las 3, 4, 7 y 8; los
       brazos, las 1, 2, 5 y 6; las piernas, de la 9 a la 16. */
    p[0] = &g_LevelHitsHead;
    p[1] = &g_LevelHitsPart1;
    p[2] = &g_LevelHitsPart2;
    p[3] = &g_LevelHitsPart3;
    p[4] = &g_LevelHitsPart4;
    p[5] = &g_LevelHitsPart5;
    p[6] = &g_LevelHitsPart6;
    p[7] = &g_LevelHitsPart7;
    p[8] = &g_LevelHitsPart8;
    p[9] = &g_LevelHitsPart9;
    p[10] = &g_LevelHitsPart10;
    p[11] = &g_LevelHitsPart11;
    p[12] = &g_LevelHitsPart12;
    p[13] = &g_LevelHitsPart13;
    p[14] = &g_LevelHitsPart14;
    p[15] = &g_LevelHitsPart15;
    p[16] = &g_LevelHitsPart16;
    for (i = 0; i < 17; i++) {
        *p[i] = parte[i];
    }
    g_LevelHitsTorso = parte[3] + parte[4] + parte[7] + parte[8];
    g_LevelHitsArms = parte[1] + parte[2] + parte[5] + parte[6];
    g_LevelHitsLegs = 0;
    for (i = 9; i < 17; i++) {
        g_LevelHitsLegs += parte[i];
    }
}
