//! El HUD del jugador que mira (`docs/motor/hud.md` del decomp): el anillo de salud con las flechas de
//! golpe y la aguja (`hit_indicator.c`), el icono del arma con las balas del cargador y la reserva
//! (`Player_InitHud`, `Player_SetHudIcon`, `Player_UpdateAmmoText`), el aviso de lo recogido y la mira
//! al apuntar (`Player_DrawCrosshair`). En un mapa de partida (LEVEL2P), en vez del anillo, la aguja y
//! las flechas, el radar (`radar.c`), y además el marcador, los resultados, la lista de potenciadores
//! y el nombre de lo recogido (`Player_ShowScore`, `Match_ShowResults`, `Powerups_ShowList`,
//! `Powerup_Announce`). Todo sale del estado de la simulación; las imágenes, de la VRAM del nivel
//! (páginas de x 0x3C0).

use assets::armas::Tables;
use assets::bsd::ObjDef;
use render::{Prim2d, Tex2d};
use sim::Mundo;
use sim::armas::tipo;
use sim::escenario::Escenario;
use sim::trig::{rcos, rsin};

/// `getClut(x, y)`.
const fn clut(x: u16, y: u16) -> u16 {
    (y << 6) | (x >> 4)
}

/// `getTPage(0, abr, x, 0)`: página de 4 bits.
const fn tpage(abr: u16, x: u16) -> u16 {
    ((abr & 3) << 5) | ((x & 0x3FF) >> 6)
}

/// Centro del anillo de salud y sus radios (`HealthRing_Init`); la X se dobla.
const ANILLO: (i32, i32) = (0x3C, 0x2C);
const RADIO_FUERA: i32 = 0x14;
const RADIO_DENTRO: i32 = 0xE;
/// Pasos finales de una flecha de golpe en los que es semitransparente.
const FLECHA_SEMI: u8 = 25;
/// Dónde cae el origen de la aguja: el centro de la pantalla (256, 120) menos (197, 76).
const AGUJA: (i32, i32) = (256 - 197, 120 - 76);
/// La aguja se gira, se aleja 201 y se proyecta a 400 (`HitIndicator_SetQuad`).
const AGUJA_Z: i32 = 201;
const PROYECCION: i32 = 400;
/// Textos de munición: cargador y reserva (`Player_InitHud`), gris 100.
const CARGADOR: [i16; 2] = [380, 18];
const RESERVA: [i16; 2] = [453, 18];
const GRIS: [u8; 3] = [100; 3];
/// Aviso de lo recogido (`Text_AddFading(…, 10, 0x46, 0, 0, 0, 1, …, 0xB, 10, 8, 4)`).
const AVISO: [i16; 2] = [10, 0x46];
const AVISO_PASOS: u16 = 0xB;
const AVISO_COLOR: [u8; 3] = [10, 8, 4];
/// Centro de la mira (`crossX`, `crossY`) y su color.
const MIRA_COLOR: [u8; 3] = [0x80, 0x20, 0x20];

/// Radios del anillo de salud del radar (`Radar_InitRing`), con el mismo centro.
const RADAR_FUERA: i32 = 0x10;
const RADAR_DENTRO: i32 = 0xC;
/// Pasado esto (en planta, `Obj_ApproxDistXZ`), el rival se queda en el borde del radar.
const RADAR_LEJOS: i32 = 0x1400;
/// Colores de la cruz propia y de la del rival (`Radar_InitFrame`; el rojo y el verde de la del rival
/// cambian con la altura).
const RADAR_PROPIA: [u8; 3] = [0x40, 0x40, 0xDC];
const RADAR_RIVAL_AZUL: u8 = 0x20;
/// El marcador (`Player_ShowScore`): una fila cada 12 desde (0xAA, 0x30), gris 0x80.
const MARCADOR: [i16; 2] = [0xAA, 0x30];
const MARCADOR_FILA: i16 = 0xC;
/// Los resultados (`Match_ShowResults`): el nombre y las bajas, y cómo salir.
const RESULTADO: [i16; 2] = [0xAD, 0x28];
const RESULTADO_SALIR: [i16; 2] = [0x87, 0x50];
const RESULTADO_COLOR: [u8; 3] = [0x80, 0x80, 0x20];
/// La lista de potenciadores (`Powerups_ShowList`): desde (0x50, 0x12), cada uno 10 más abajo y a la
/// derecha.
const POTENCIADORES: [i16; 2] = [0x50, 0x12];
/// El nombre de lo recogido (`Powerup_Announce`) y el rechazo (`Powerup_ShowRefused`): su color, que
/// baja cada paso lo que dicen sus pasos de fundido.
const ANUNCIO_COLOR: [u8; 3] = [0x7F, 0x7F, 0xFF];

/// Lo de la partida que el HUD no saca del mundo: las tablas de LEVEL2P, el nombre del personaje de
/// cada jugador (`Match_CharacterName`) y las líneas del marcador que se enseñan (vacío, ninguna), que
/// se escriben al enseñarlo y, mientras se ve, las reescribe la vista (`VistaEscena::paso`).
pub struct Partida<'a> {
    pub tablas2p: &'a assets::dos_jugadores::Tables2p,
    pub nombres: &'a [String],
    pub marcador: &'a [String],
}

/// El modelo de la máscara de la mira telescópica (`Player_Init`: `ObjDef_Find(0x3C8662)`).
pub const MODELO_MASCARA: u32 = 0x3C_8662;

/// Lo que tapa la pantalla entera encima del icono, del panel de la pausa y del anillo, y debajo de
/// los textos: el fundido a negro de `InitNewLife` y el destello.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pantalla {
    /// Quedan pasos del fundido de `InitNewLife` (`ScreenFade_Create(FADE_ON, 0, 0xF, 0, 0xFF…)`):
    /// en LEVEL resta blanco hasta que se borra.
    pub negro: bool,
    /// El gris del destello (`ScreenFlash_Draw`), que suma.
    pub destello: Option<u8>,
    /// Con varios jugadores, pasos desde que reapareció el propio ([`fundidos_reaparicion`]).
    pub reaparicion: Option<u8>,
    /// En la pantalla partida, su mitad; `None`, la pantalla entera.
    pub mitad: Option<Mitad>,
}

/// La media pantalla de un jugador (`DrawFrame` de LEVEL2P, display.c:131-182): 512 × 120.
#[derive(Debug, Clone, Copy)]
pub struct Mitad {
    /// 0, la de arriba (el jugador 1), o 1, la de abajo.
    pub k: usize,
    /// Los jugadores a los que les falta el mando (`g_PadModeReset`), que lo dice la pausa.
    pub faltan: [bool; 2],
}

/// Alto de la pantalla y de cada mitad.
const ALTO: i16 = 0xF0;
const ALTO_MITAD: i16 = 0x78;
/// La línea de separación (`DrawSplitLine`, display.c:106): su color y sus dos líneas en cada mitad.
const SEPARACION_COLOR: [u8; 3] = [0x1E, 0x1E, 0x22];
const SEPARACION: [[i16; 2]; 2] = [[0x76, 0x78], [0, 2]];

/// El último paso en que se ve algún fundido de la reaparición.
pub const FIN_REAPARICION: u8 = 5 + 0x19;

/// Lo que restan, `n` pasos después de reaparecer, los dos fundidos que crea `Player_UpdateDead` de
/// LEVEL2P en la vista de ese jugador (en LEVEL2P, `ScreenFade_Draw` pone el color en cada dibujo):
/// `ScreenFade_Create(FADE_ON, 0, 5, 0, 0…, 0xFF…)`, 5 pasos de 51 hacia el negro, y
/// `ScreenFade_Create(FADE_ON, 5, 0x19, 0, 0xFF…, 0…)`, que tras 5 de espera vuelve de 10 en 10. Los
/// dos se borran en el paso siguiente al último de color (`hold` 0).
pub fn fundidos_reaparicion(n: u8) -> [Option<u8>; 2] {
    let n = i32::from(n);
    let a = (n <= 5).then(|| 0xFF / 5 * n);
    let b = (5..=i32::from(FIN_REAPARICION))
        .contains(&n)
        .then(|| 0xFF + -0xFF / 0x19 * (n - 5));
    [a, b].map(|k| k.filter(|&k| k > 0).map(|k| k as u8))
}

/// Las primitivas del HUD del jugador `yo`, de la de debajo a la de encima, en el orden de la entrada
/// 0 de la tabla de orden (lo último que se enlaza se dibuja primero: `Player_DrawHud` con el icono y
/// el panel, `Obj_DrawAll` y `Text_Draw`). En `pausa`, el panel y sus textos, y sin el anillo, las
/// flechas ni la aguja (`HitIndicator_Draw`: `g_Paused`), ni el aviso ni los textos de los guiones
/// (`SaveLayers`). `mascara` es el modelo de la máscara de la mira telescópica del nivel
/// ([`MODELO_MASCARA`]), si lo tiene.
///
/// En la pantalla partida ([`Pantalla::mitad`]), las de la vista de `yo` como en LEVEL2P: el radar y la
/// línea de separación van encima de todo, y en la pausa solo faltan ellos (los demás textos siguen).
#[allow(clippy::too_many_arguments)]
pub fn primitivas(
    mundo: &Mundo,
    esc: &Escenario,
    tablas: &Tables,
    yo: usize,
    pausa: Option<&crate::pausa::Pausa>,
    pantalla: Pantalla,
    mascara: Option<&ObjDef>,
    partida: Option<&Partida>,
) -> Vec<Prim2d> {
    let partida = partida.filter(|_| esc.partida.activa);
    let mut out = Vec::new();
    let mitad = pantalla.mitad;
    let alto = if mitad.is_some() { ALTO_MITAD } else { ALTO };
    let textos_pausa = |p: &crate::pausa::Pausa| match (mitad, partida) {
        (Some(m), Some(t)) => p.textos_mitad(m, tablas, t.tablas2p),
        _ => p.textos(mundo, tablas),
    };
    let tapar = |out: &mut Vec<Prim2d>| {
        if pantalla.negro {
            out.push(restar(0xFF));
        }
        for k in pantalla
            .reaparicion
            .map(fundidos_reaparicion)
            .into_iter()
            .flatten()
            .flatten()
        {
            out.push(restar(k));
        }
        // El destello (`ScreenFlash_Create`).
        if let Some(k) = pantalla.destello {
            out.push(toda_la_vista([k; 3], 1));
        }
    };
    let (Some(j), Some(e)) = (mundo.jugadores.get(yo), mundo.entidad_jugador(yo)) else {
        if let Some(p) = pausa {
            out.extend(p.panel(alto));
        }
        tapar(&mut out);
        if let Some(p) = pausa {
            out.extend(textos_pausa(p));
        }
        return out;
    };
    let arma = j.armas.arma(&esc.armas).map(|d| d.tipo);
    // La mira (entrada 1 de la tabla de orden: debajo de lo demás); con la mira telescópica, su
    // máscara (`Player_Draw`: `PL_SCOPE_MASK`). La de `Player_DrawAimCross` va a la entrada 0.
    let mut mira_tiro = Vec::new();
    if j.armas.mira && j.muerte == 0 {
        if let Some(def) = mascara {
            if mitad.is_some() {
                mascara_mitad(&mut out, def);
            } else {
                mascara_mira(&mut out, def);
            }
        }
    } else if j.armas.apuntando && j.muerte == 0 {
        // Con las armas de tiro a tiro, en el punto al que apunta, proyectado (`Player_DrawAimCross`):
        // la mira llevada al mundo con el retroceso subiéndola (`Player_UpdateAim`); con una animación
        // que suelta la mira, en el último sitio, que es el mismo.
        // En la partida a dos la mira es la de la media pantalla de LEVEL2P; en la pantalla entera (en
        // red), a la misma altura respecto a su centro.
        let subida = if mitad.is_some() { 0 } else { j.subida_mira() };
        let mut cruz = [j.cruz[0], j.cruz[1] + subida].map(|c| c as i16);
        let tiro = j.modo(esc) == sim::jugador::modo::APUNTAR_TIRO;
        if tiro {
            cruz[1] = cruz[1].wrapping_sub((j.armas.retroceso >> 16) as i16);
        }
        if tiro && !j.sin_mira {
            // `Player_DrawAimCross` (level/player.c:1399). En la pausa cae entre el `DR_MODE` del panel, que quita el
            // tramado, y el de los textos, que lo vuelve a poner.
            mira(&mut mira_tiro, arma, cruz, pausa.is_none());
        } else {
            mira(&mut out, arma, cruz, true);
        }
    }
    // Entrada 0: el icono, el panel de la pausa, la mira de tiro a tiro, la aguja, las flechas, el anillo, el
    // fundido, el destello y encima los textos. El fundido de la muerte no se ve: en LEVEL su color no llega a la
    // pantalla hasta acabar sus pasos, y entonces se borra (`ScreenFade_Update` con `hold` 0).
    let ranura = usize::from(j.armas.slot());
    icono(&mut out, ranura);
    if let Some(p) = pausa {
        out.extend(p.panel(alto));
    }
    out.append(&mut mira_tiro);
    if pausa.is_some() {
        // Sin el anillo ni el radar (`g_Paused`).
    } else if partida.is_some() {
        // En la pantalla partida va encima de los textos.
        if mitad.is_none() {
            radar(&mut out, mundo, yo, j.vida, j.vida_max);
        }
    } else {
        aguja(&mut out, tablas, e.rot[1].unidades());
        flechas(&mut out, &j.golpes);
        anillo(&mut out, j.vida, j.vida_max, RADIO_FUERA, RADIO_DENTRO);
    }
    tapar(&mut out);
    // En la pausa de un jugador los textos de la partida se guardan (`SaveLayers`); en la de dos, no.
    let con_textos = pausa.is_none() || mitad.is_some();
    let mut textos: Vec<([i16; 2], String, [u8; 3], bool)> = Vec::new();
    // Los textos de la munición siempre están; el saludo los deja en blanco.
    if arma != Some(tipo::SALUDO) {
        let cargador = j.armas.cargador.get(ranura).copied().unwrap_or(0);
        let reserva = j.armas.municion.get(ranura).copied().unwrap_or(0);
        textos.push((RESERVA, cifras(i32::from(reserva), 3), GRIS, false));
        textos.push((CARGADOR, cifras(i32::from(cargador), 2), GRIS, false));
    }
    if con_textos
        && let Some(a) = j.aviso
        && let Some(c) = esc.recogibles.get(usize::from(a.clase))
        && let Some(texto) = aviso(tablas, c.efecto)
    {
        let k = (a.pasos + 1).min(AVISO_PASOS) as u8;
        let color = AVISO_COLOR.map(|s| s.saturating_mul(k));
        textos.push((AVISO, texto, color, true));
    }
    if con_textos && let Some(p) = partida {
        textos.extend(textos_partida(mundo, esc, p, yo));
    }
    // Los textos de los guiones (`ShowScriptText`): gris 0x80, semitransparentes.
    for t in mundo.guiones.textos.iter().filter(|_| con_textos) {
        if let Some(s) = usize::try_from(t.indice)
            .ok()
            .and_then(|k| tablas.script_texts.get(k))
        {
            textos.push(([sim::guion::TEXTO_X, t.y], s.clone(), [0x80; 3], true));
        }
    }
    for (xy, s, color, semi) in &textos {
        texto(&mut out, tablas, *xy, s, *color, *semi);
    }
    if let Some(p) = pausa {
        out.extend(textos_pausa(p));
    } else if let Some(m) = mitad {
        radar(&mut out, mundo, yo, j.vida, j.vida_max);
        let [a, b] = SEPARACION[m.k.min(1)];
        out.push(Prim2d::F4 {
            xy: [[0, a], [512, a], [0, b], [512, b]],
            color: SEPARACION_COLOR,
            blend: None,
        });
    }
    out
}

/// La lista de potenciadores de un jugador (`Powerups_ShowList`, powerup.c:775): la posición, el nombre, el color y
/// si se apaga, semitransparente, de cada uno. Los pausados en gris; los que se acaban (200 pasos o menos) se
/// apagan. Pública para las pruebas del oráculo.
pub fn lista_potenciadores(
    potenciadores: &[sim::partida::Potenciador],
    tablas2p: &assets::dos_jugadores::Tables2p,
) -> Vec<([i16; 2], String, [u8; 3], bool)> {
    let [mut x, mut y] = POTENCIADORES;
    let mut out = Vec::new();
    for q in potenciadores {
        let nombre = tablas2p.powerup_name(q.poder.clase()).to_owned();
        let (color, semi) = match q.tiempo {
            t if t < 0 => ([0x20; 3], false),
            t if t <= 0xC8 => ([t as u8; 3], true),
            _ => ([0xC8; 3], false),
        };
        out.push(([x, y], nombre, color, semi));
        x += 10;
        y += 10;
    }
    out
}

/// Los textos de la partida del jugador `yo`: el marcador o los resultados, sus potenciadores y lo
/// último que cogió.
fn textos_partida(
    mundo: &Mundo,
    esc: &Escenario,
    p: &Partida,
    yo: usize,
) -> Vec<([i16; 2], String, [u8; 3], bool)> {
    let mut out = Vec::new();
    let Some(j) = mundo.jugadores.get(yo) else {
        return out;
    };
    if mundo.partida.acabada {
        // Cada uno ve sus bajas.
        let nombre = p.nombres.get(yo).map_or("", String::as_str);
        let linea = assets::dos_jugadores::linea_marcador(nombre, i32::from(j.partida.bajas));
        out.push((RESULTADO, linea, RESULTADO_COLOR, false));
        out.push((
            RESULTADO_SALIR,
            p.tablas2p.press_select.clone(),
            RESULTADO_COLOR,
            false,
        ));
    } else {
        for (k, l) in p.marcador.iter().enumerate() {
            let y = MARCADOR[1] + MARCADOR_FILA * k as i16;
            out.push(([MARCADOR[0], y], l.clone(), [0x80; 3], false));
        }
    }
    out.extend(lista_potenciadores(&j.partida.potenciadores, p.tablas2p));
    if let Some(a) = j.partida.anuncio {
        let n = i32::from(a.pasos);
        // `Text_AddFading(…, 0, 0, 1, 1, 2)` y, el rechazo, `(…, 0, 0, 4, 4, 8)`: baja desde el primer
        // paso.
        let (texto, k) = match a.clase {
            Some(c) => {
                let nombre = esc
                    .recogibles
                    .get(usize::from(c))
                    .and_then(|c| p.tablas2p.pickup(c.tipo))
                    .map(|k| k.name.clone());
                (nombre, 1)
            }
            None => (Some(p.tablas2p.refused_text.clone()), 4),
        };
        if let Some(t) = texto {
            let pasos = [k, k, 2 * k];
            let color =
                std::array::from_fn(|c| (i32::from(ANUNCIO_COLOR[c]) - pasos[c] * n).max(0) as u8);
            out.push(([a.x, a.y], t, color, true));
        }
    }
    out
}

/// El radar del jugador `yo` (`Radar_Draw`): el anillo de salud pequeño, la cruz propia en el centro y
/// una cruz por cada otro jugador (`Radar_DrawBlip`, que en LEVEL2P es el rival) en su sitio en planta
/// visto desde `yo`, a 1:256 en X y 1:512 en Y hasta 5120 (más lejos, en el borde). Su color dice la
/// altura: más rojo si está por encima, más verde si está por debajo.
fn radar(out: &mut Vec<Prim2d>, mundo: &Mundo, yo: usize, vida: i32, vida_max: i32) {
    anillo(out, vida, vida_max, RADAR_FUERA, RADAR_DENTRO);
    let Some(o) = mundo.entidad_jugador(yo) else {
        return;
    };
    let cruz = |x: i16, y: i16, color: [u8; 3]| {
        let linea = |a: [i16; 2], b: [i16; 2]| Prim2d::LineF2 {
            a,
            b,
            color,
            blend: None,
            tramada: true,
        };
        // En el orden en que se enlazan (la horizontal y la vertical): se dibujan al revés.
        [linea([x - 1, y], [x + 1, y]), linea([x, y - 1], [x, y + 1])]
    };
    // Los ejes del cuerpo del jugador (`obj->rot.y`, radar.c:121), no los de su vista.
    let guinada = mundo.jugadores[yo].giro.unidades()[1];
    let (s, c) = (rsin(-guinada), rcos(-guinada));
    let mut rivales = Vec::new();
    for k in (0..mundo.jugadores.len()).filter(|&k| k != yo) {
        let Some(q) = mundo.entidad_jugador(k) else {
            continue;
        };
        let dx = q.pos.x.0.wrapping_sub(o.pos.x.0) >> 16;
        let dz = q.pos.z.0.wrapping_sub(o.pos.z.0) >> 16;
        // `Obj_ApproxDistXZ`.
        let (ax, az) = (
            q.pos.x.0.wrapping_sub(o.pos.x.0).wrapping_abs(),
            q.pos.z.0.wrapping_sub(o.pos.z.0).wrapping_abs(),
        );
        let dist = ax.wrapping_add(az).wrapping_sub(ax.min(az) >> 1) >> 16;
        let (ix, iz) = if dist > RADAR_LEJOS {
            (((dx * 5) << 10) / dist, ((dz * 5) << 10) / dist)
        } else {
            (dx, dz)
        };
        // `RotMatrixY(−guiñada)` aplicada a (ix, 0, iz).
        let rx = (c * ix + s * iz) >> 12;
        let rz = (-s * ix + c * iz) >> 12;
        let x = (rx >> 8) as i16 + ANILLO.0 as i16;
        let y = (-rz >> 9) as i16 + ANILLO.1 as i16;
        let alto = (o.pos.y.0.wrapping_sub(q.pos.y.0) >> 18).clamp(-100, 100);
        let h = (100 - alto) as u8;
        rivales.push(cruz(x, y, [!h, h.wrapping_add(0x20), RADAR_RIVAL_AZUL]));
    }
    // Las cruces se enlazan antes que el anillo, la propia primero: se dibujan encima, al revés.
    for r in rivales.iter().rev() {
        out.extend(r.iter().rev().copied());
    }
    let propia = cruz(ANILLO.0 as i16, ANILLO.1 as i16, RADAR_PROPIA);
    out.extend(propia.iter().rev().copied());
}

/// Toda la vista restando `k` (modo de mezcla 2): a 255, negro. Es el `POLY_FT4` de `ScreenFade_Create`
/// (fade.c:153-184), con los cuatro téxeles de gris medio de la página 0x3C0: así la GPU lo trama, y no lo haría con
/// una cara sin textura.
pub fn restar(k: u8) -> Prim2d {
    let (a, b) = (-FUERA, FUERA);
    Prim2d::Ft4 {
        xy: [[a, a], [b, a], [a, b], [b, b]],
        uv: [[0xFC, 0], [0xFF, 0], [0xFC, 3], [0xFF, 3]],
        tex: Tex2d {
            clut: clut(0x3E0, 0xFD),
            tpage: tpage(2, 0x3C0),
        },
        color: [k; 3],
        blend: Some(2),
    }
}

/// Hasta dónde llega, por cada lado, lo que tapa toda la vista.
const FUERA: i16 = 0x2000;

/// Un color plano sobre toda la vista del jugador, también lo que en una ventana más ancha o más alta que 4:3 queda
/// fuera de la pantalla del original: mucho más grande que ella, y lo que sobra lo recorta la vista (la ventana o su
/// mitad).
pub fn toda_la_vista(color: [u8; 3], blend: u8) -> Prim2d {
    let (a, b) = (-FUERA, FUERA);
    Prim2d::F4 {
        xy: [[a, a], [b, a], [a, b], [b, b]],
        color,
        blend: Some(blend),
    }
}

/// El texto del aviso de un recogible: el de la munición de su arma o el de su clase de salud.
fn aviso(tablas: &Tables, efecto: sim::recogible::Efecto) -> Option<String> {
    use sim::recogible::Efecto;
    match efecto {
        Efecto::Municion(t) => tablas
            .weapons
            .get(usize::from(t))
            .map(|w| w.ammo_text.clone()),
        Efecto::Salud(s) => {
            let i = sim::recogible::SALUD.iter().position(|&x| x == s)?;
            tablas.health_texts.get(i).cloned()
        }
        Efecto::Mensaje | Efecto::Suelta | Efecto::Potenciador(..) | Efecto::MunicionInicial => {
            None
        }
    }
}

/// `FormatNumber`: modo 2, dos cifras (sin cero delante); modo 3, tres cifras con espacio delante.
pub fn cifras(mut valor: i32, modo: u8) -> String {
    let mut buf = Vec::new();
    if modo == 3 {
        if valor >= 100 {
            let d = valor / 100;
            buf.push((d + i32::from(b'0')) as u8);
            valor -= d * 100;
        } else {
            buf.push(b' ');
        }
    }
    let antes = buf.last().copied();
    if valor >= 10 {
        let d = valor / 10;
        buf.push((d + i32::from(b'0')) as u8);
        valor -= d * 10;
    } else if modo != 2 && antes.is_some_and(|c| c != b' ') {
        buf.push(b'0');
    } else {
        buf.push(b' ');
    }
    buf.push((valor + i32::from(b'0')) as u8);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Un texto con la fuente de 10 × 7 (`Text_Draw`): una letra cada 12 píxeles, sin los espacios.
pub(crate) fn texto(
    out: &mut Vec<Prim2d>,
    tablas: &Tables,
    xy: [i16; 2],
    s: &str,
    color: [u8; 3],
    semi: bool,
) {
    let tex = Tex2d {
        clut: clut(0x3F0, 0xFA),
        tpage: tpage(1, 0x3F8),
    };
    for (i, c) in s.bytes().enumerate() {
        if c == b' ' {
            continue;
        }
        let k = usize::from(c.wrapping_sub(0x21));
        let (Some(&u), Some(&v)) = (tablas.font_u.get(k), tablas.font_v.get(k)) else {
            continue;
        };
        out.push(Prim2d::Sprt {
            xy: [xy[0] + 12 * i as i16, xy[1]],
            size: [10, 7],
            uv: [u, v],
            tex,
            color,
            blend: semi.then_some(1),
        });
    }
}

/// El icono del arma de la ranura (`Player_SetHudIcon`): 415–447 × 15–35.
fn icono(out: &mut Vec<Prim2d>, ranura: usize) {
    let (c, u, v) = match ranura {
        1 => (clut(0x3F0, 0xF7), 0xA0, 0xA0),
        2 => (clut(0x3F0, 0xFF), 0xC0, 0xA0),
        3 => (clut(0x3F0, 0xF9), 0xA0, 0xC0),
        _ => (clut(0x3E0, 0xF7), 0x80, 0xA0),
    };
    out.push(Prim2d::Ft4 {
        xy: [[415, 15], [447, 15], [415, 35], [447, 35]],
        uv: [[u, v], [u + 0x20, v], [u, v + 0x14], [u + 0x20, v + 0x14]],
        tex: Tex2d {
            clut: c,
            tpage: tpage(0, 0x3C0),
        },
        color: [0x80; 3],
        blend: None,
    });
}

/// La aguja que gira con el rumbo (`HitIndicator_SetQuad`): los vértices de la tabla girados en Z al
/// revés que la guiñada y proyectados; el cuadro, simétrico alrededor del primero y con la X doblada.
fn aguja(out: &mut Vec<Prim2d>, tablas: &Tables, guinada: i32) {
    let (s, c) = (rsin(-guinada), rcos(-guinada));
    let proyectar = |v: [i16; 3]| {
        let (x, y) = (i32::from(v[0]), i32::from(v[1]));
        let rx = (c * x - s * y) >> 12;
        let ry = (s * x + c * y) >> 12;
        let z = i32::from(v[2]) + AGUJA_Z;
        (rx * PROYECCION / z, ry * PROYECCION / z)
    };
    let [v0, v1, v2] = tablas.needle;
    let p0 = proyectar(v0);
    let (p1, p2) = (proyectar(v1), proyectar(v2));
    let (dx1, dy1) = ((p1.0 - p0.0) * 2, p1.1 - p0.1);
    let (dx2, dy2) = ((p2.0 - p0.0) * 2, p2.1 - p0.1);
    let (x, y) = (AGUJA.0 + p0.0, AGUJA.1 + p0.1);
    let xy = |dx: i32, dy: i32| [(x + dx) as i16, (y + dy) as i16];
    out.push(Prim2d::Ft4 {
        xy: [xy(dx1, dy1), xy(dx2, dy2), xy(-dx2, -dy2), xy(-dx1, -dy1)],
        uv: [[0x80, 0x60], [0xBF, 0x60], [0x80, 0x9F], [0xBF, 0x9F]],
        tex: Tex2d {
            clut: clut(0x3E0, 0xF8),
            tpage: tpage(0, 0x3C0),
        },
        color: [0x80; 3],
        blend: Some(0),
    });
}

/// Un punto del anillo a `radio` en el ángulo `a` (4096 por vuelta), con la X doblada.
fn punto(a: i32, radio: i32, redondeo: i32) -> [i16; 2] {
    [
        (((rsin(a) * radio + redondeo) >> 12) * 2 + ANILLO.0) as i16,
        (ANILLO.1 - ((rcos(a) * radio + redondeo) >> 12)) as i16,
    ]
}

/// Las flechas de golpe encendidas (`HitIndicator_Draw`): rojas, opacas y semitransparentes en sus
/// últimos 25 pasos. `golpes`: delante, detrás, izquierda y derecha; la flecha `i` apunta a
/// `i · 90°` (0 derecha, 1 detrás, 2 izquierda, 3 delante).
fn flechas(out: &mut Vec<Prim2d>, golpes: &[u8; 4]) {
    // Se enlazan izquierda, derecha, delante y detrás: se dibujan al revés.
    for (cuenta, i) in [
        (golpes[1], 1),
        (golpes[0], 3),
        (golpes[3], 0),
        (golpes[2], 2),
    ] {
        if cuenta == 0 {
            continue;
        }
        let a = i * 0x400;
        out.push(Prim2d::F3 {
            xy: [
                [ANILLO.0 as i16, ANILLO.1 as i16],
                punto(a + 0x200, RADIO_FUERA, 0),
                punto(a + 0x600, RADIO_FUERA, 0),
            ],
            color: [0x40, 0, 0],
            // El original resta el paso al dibujarla y mira lo que queda.
            blend: (cuenta - 1 < FLECHA_SEMI).then_some(0),
        });
    }
}

/// Los colores de los 32 segmentos del anillo de salud, del primero al último (en ángulo): los de la salud
/// perdida casi negros (1, 1, 1) y el resto en degradado de verde a rojo. Pública para las pruebas del oráculo.
pub fn colores_anillo(vida: i32, vida_max: i32) -> [[u8; 3]; 32] {
    let quedan = ((vida.max(0) >> 16) * 32 / (vida_max >> 16).max(1)) as usize;
    let (mut r, mut g) = (0i8, 0x40i8);
    let mut colores = [[0; 3]; 32];
    for (i, c) in colores.iter_mut().enumerate() {
        *c = if i < 32usize.saturating_sub(quedan) {
            [1, 1, 1]
        } else {
            [r as u8, g as u8, 0]
        };
        if i < 16 {
            g = g.wrapping_add(1);
            r = r.wrapping_add(5);
        } else {
            g = g.wrapping_sub(5);
            r = r.wrapping_sub(1);
        }
    }
    colores
}

/// El anillo de salud (`HealthRing_Init`, `HitIndicator_Draw`; en LEVEL2P, `Radar_InitRing` y
/// `Radar_Draw`, más pequeño): 32 segmentos entre los radios `fuera` y `dentro`, uno casi negro por cada
/// 32ª parte de la salud llena `vida_max` perdida (4 de 128 en LEVEL, 1 de 32 en la partida) y el resto en
/// degradado de verde a rojo.
fn anillo(out: &mut Vec<Prim2d>, vida: i32, vida_max: i32, fuera: i32, dentro: i32) {
    let colores = colores_anillo(vida, vida_max);
    let mut segmentos = Vec::with_capacity(32);
    for (i, &color) in colores.iter().enumerate() {
        let a = i as i32 * 0x80;
        segmentos.push(Prim2d::F4 {
            xy: [
                punto(a, fuera, 0x800),
                punto(a, dentro, 0x800),
                punto(a + 0x80, fuera, 0x800),
                punto(a + 0x80, dentro, 0x800),
            ],
            color,
            blend: None,
        });
    }
    // Los pares se enlazan en orden y cada uno lleva el impar siguiente: se dibujan del último par al
    // primero, y dentro de cada uno el par y luego el impar.
    for k in (0..16).rev() {
        out.push(segmentos[2 * k]);
        out.push(segmentos[2 * k + 1]);
    }
}

/// La máscara de la mira telescópica (`Player_DrawScope`): los triángulos de color por vértice de su
/// modelo, con una matriz fija (escala 0x780/0x1000 en Y y a 0xC9 de la cámara) y la distancia de
/// proyección 400, alrededor del centro de la pantalla. Van todos a la entrada 1 de la tabla de orden:
/// se dibujan al revés.
fn mascara_mira(out: &mut Vec<Prim2d>, def: &ObjDef) {
    mascara(out, def, [0x1000, 0x780], 0x78);
}

/// La de la media pantalla (`Player_DrawScope` de LEVEL2P, 0x800777C8): el modelo a la mitad de ancho y a
/// un cuarto de alto alrededor de (0x100, 0x3C), los lados tapados con dos rectángulos y la cruz con dos
/// líneas. Todo va a la misma entrada: se dibuja al revés de como se enlaza. En el disco no llega a verse:
/// ningún mapa de partida trae el fusil ni la máscara.
fn mascara_mitad(out: &mut Vec<Prim2d>, def: &ObjDef) {
    let linea = |a: [i16; 2], b: [i16; 2]| Prim2d::LineF2 {
        a,
        b,
        color: [0x80; 3],
        blend: None,
        tramada: true,
    };
    let lado = |x: i16| Prim2d::F4 {
        xy: [
            [x, 0],
            [x + 0x80, 0],
            [x, ALTO_MITAD],
            [x + 0x80, ALTO_MITAD],
        ],
        color: [0xC, 4, 0],
        blend: None,
    };
    out.push(linea([0x80, 0x3C], [0x180, 0x3C]));
    out.push(linea([0x100, 0], [0x100, ALTO_MITAD]));
    out.push(lado(0x180));
    out.push(lado(0));
    mascara(out, def, [0x800, 0x400], 0x3C);
}

/// Los triángulos de la máscara `def` con la escala `[ex, ey]` (4.12), alrededor de la línea `cy`.
fn mascara(out: &mut Vec<Prim2d>, def: &ObjDef, [ex, ey]: [i32; 2], cy: i32) {
    let Some(tris) = &def.tris_colored else {
        return;
    };
    let proyectar = |i: u16| {
        let v = def.verts.get(usize::from(i)).copied().unwrap_or_default();
        let (x, y) = ((i32::from(v[0]) * ex) >> 12, (i32::from(v[1]) * ey) >> 12);
        let z = (i32::from(v[2]) + 0xC9).max(1);
        [0x100 + x * 400 / z, cy + y * 400 / z].map(|c| c.clamp(-1024, 1023) as i16)
    };
    let color = |i: u16| {
        let c = def.colors.get(usize::from(i)).copied().unwrap_or(0);
        [c as u8, (c >> 8) as u8, (c >> 16) as u8]
    };
    out.extend(tris.iter().rev().map(|t| Prim2d::G3 {
        xy: t.map(proyectar),
        colors: t.map(color),
        blend: None,
    }));
}

/// La mira al apuntar (`Player_DrawCrosshair`): cuatro trazos alrededor de (`crossX`, `crossY`), que se
/// mueve con las armas de tiro a tiro y automáticas; la del lanzacohetes, otra y en otro sitio; con
/// las granadas y el saludo (el mismo modo de apuntar), ninguna. `tramada`, si se dibuja con el tramado puesto.
fn mira(out: &mut Vec<Prim2d>, arma: Option<u8>, [x, y]: [i16; 2], tramada: bool) {
    let linea = |a: [i16; 2], b: [i16; 2]| Prim2d::LineF2 {
        a,
        b,
        color: MIRA_COLOR,
        blend: None,
        tramada,
    };
    let trazos: Vec<([i16; 2], [i16; 2])> = match arma {
        Some(tipo::GRANADA | tipo::GRANADA_ALEMANA | tipo::SALUDO) => Vec::new(),
        Some(tipo::BAZOOKA) => vec![
            ([x, y - 8], [x, y + 6]),
            ([x - 0x18, y - 0x12], [x + 0x18, y - 0x12]),
            ([x - 0x20, y - 0xC], [x - 8, y + 0x10]),
            ([x + 0x20, y - 0xC], [x + 8, y + 0x10]),
        ],
        _ => vec![
            ([x, y - 0xC], [x, y - 5]),
            ([x, y + 0xC], [x, y + 5]),
            ([x - 0x12, y], [x - 8, y]),
            ([x + 0x12, y], [x + 8, y]),
        ],
    };
    // Enlazados en orden a la misma entrada: se dibujan al revés.
    out.extend(trazos.into_iter().rev().map(|(a, b)| linea(a, b)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fundidos_de_la_reaparicion() {
        let f: Vec<_> = (0..=FIN_REAPARICION + 1)
            .map(fundidos_reaparicion)
            .collect();
        assert_eq!(f[0], [None, None]);
        assert_eq!(f[1], [Some(51), None]);
        // En el paso 5, los dos: el negro.
        assert_eq!(f[5], [Some(0xFF), Some(0xFF)]);
        assert_eq!(f[6], [None, Some(245)]);
        assert_eq!(f[usize::from(FIN_REAPARICION)], [None, Some(5)]);
        assert_eq!(f[usize::from(FIN_REAPARICION) + 1], [None, None]);
    }

    #[test]
    fn cifras_como_format_number() {
        assert_eq!(cifras(8, 2), " 8");
        assert_eq!(cifras(12, 2), "12");
        assert_eq!(cifras(7, 3), "  7");
        assert_eq!(cifras(42, 3), " 42");
        assert_eq!(cifras(105, 3), "105");
        assert_eq!(cifras(100, 3), "100");
    }

    #[test]
    fn anillo_lleno_y_vacio() {
        let mut v = Vec::new();
        anillo(&mut v, 0x80_0000, 0x80_0000, RADIO_FUERA, RADIO_DENTRO);
        assert_eq!(v.len(), 32);
        assert!(v.iter().all(|p| !matches!(
            p,
            Prim2d::F4 {
                color: [1, 1, 1],
                ..
            }
        )));
        v.clear();
        anillo(&mut v, 0x40_0000, 0x80_0000, RADIO_FUERA, RADIO_DENTRO);
        let negros = v
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    Prim2d::F4 {
                        color: [1, 1, 1],
                        ..
                    }
                )
            })
            .count();
        assert_eq!(negros, 16);
    }
}
