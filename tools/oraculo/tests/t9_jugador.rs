//! Tanda T9: las funciones del jugador de LEVEL2P (`src/level2p/player.c` y lo de `src/level` que corre en la partida
//! a dos: `pose.c`, `objects.c`, `load_scene.c`) del port frente a cada llamada que grabó el nativo del decomp
//! (`tools/nativo`, `nativo_level2p`).
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t9`, una
//! subcarpeta por grabación con su `.opgrab` y los `vectores/<función>.txt`; su `LEEME.md` dice cómo se hacen). Sin la
//! variable, sin la función en ninguna grabación o, en las que lo necesitan, sin el disco (`OPENPATTERSON_DISC`), las
//! pruebas se saltan con un aviso.
//!
//! Cada prueba toma de cada llamada sus entradas (los argumentos y lo que señalan antes), corre con ellas la función
//! del port que hace lo mismo y compara lo que devuelve o deja con lo del nativo después (`vuelve=`, los campos de
//! después y las líneas `mem`).

use std::path::{Path, PathBuf};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::entidad::Handle;
use sim::jugador::{Inicio, Jugador, bajo_mira};

// ---------------------------------------------------------------------------------------------------------
// Datos del nativo.

/// La carpeta de una grabación en `ORACULO_VECTORES`.
fn carpeta(grabacion: &str) -> PathBuf {
    Path::new(&std::env::var_os("ORACULO_VECTORES").unwrap()).join(grabacion)
}

/// Las grabaciones de `ORACULO_VECTORES` (sus subcarpetas), en orden.
fn grabaciones() -> Vec<String> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut v: Vec<String> = std::fs::read_dir(raiz)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Si `ORACULO_VECTORES` es la carpeta de los datos de T9 (con su `t9.txt`) y está el disco: solo entonces se exige un
/// mínimo de comparaciones (con la carpeta de otra tanda las pruebas no encuentran nada y no fallan).
fn con_datos() -> bool {
    std::env::var_os("OPENPATTERSON_DISC").is_some()
        && std::env::var_os("ORACULO_VECTORES")
            .is_some_and(|r| Path::new(&r).join("t9.txt").exists())
}

/// Las llamadas de una función en la carpeta de una grabación (vacío si no hay archivo).
fn llamadas(g: &str, funcion: &str) -> Vec<Llamada> {
    let c = carpeta(g).join("vectores");
    if !c.join(format!("{funcion}.txt")).exists() {
        return Vec::new();
    }
    Vectores::de_carpeta(&c, funcion).unwrap().llamadas
}

/// Un campo numérico después de la llamada (el de antes si no cambió): `arg.campo`, como en el archivo.
fn despues(l: &Llamada, campo: &str) -> i64 {
    l.despues
        .get(campo)
        .or_else(|| l.antes.get(campo))
        .and_then(Valor::numero)
        .unwrap_or_else(|| panic!("paso {}: falta el campo {campo}", l.paso))
}

/// Un campo numérico antes de la llamada: `arg.campo`, como en el archivo.
fn antes(l: &Llamada, campo: &str) -> i64 {
    l.antes
        .get(campo)
        .and_then(Valor::numero)
        .unwrap_or_else(|| panic!("paso {}: falta el campo {campo}", l.paso))
}

/// Un número de un argumento.
fn num(l: &Llamada, arg: &str) -> i64 {
    l.arg(arg)
        .and_then(|a| a.valor.numero())
        .unwrap_or_else(|| panic!("paso {}: sin el argumento {arg}", l.paso))
}

/// La vuelta numérica de una llamada.
fn vuelta(l: &Llamada) -> i64 {
    l.vuelve
        .as_ref()
        .and_then(Valor::numero)
        .unwrap_or_else(|| panic!("paso {}: sin vuelta", l.paso))
}

/// Los bytes a los que apunta el argumento `a`, antes o después (si no cambiaron, los de antes).
fn bytes<'a>(l: &'a Llamada, a: &str, despues: bool) -> &'a [u8] {
    let antes = l
        .bytes
        .get(a)
        .unwrap_or_else(|| panic!("llamada {}: sin los bytes de {a}", l.n));
    if despues {
        l.bytes_despues.get(a).unwrap_or(antes)
    } else {
        antes
    }
}

fn s32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// La grabación del port de una carpeta (`<carpeta>/<carpeta>.opgrab`).
fn grabacion(g: &str) -> sim::Grabacion {
    let p = carpeta(g).join(format!("{g}.opgrab"));
    sim::Grabacion::from_bytes(
        &std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// El nivel, el escenario y el mundo recién creado del arranque de una grabación, como los hace el juego
/// (`oraculo::correr::port`). None sin disco.
fn partida(g: &str) -> Option<(game::nivel::Nivel, sim::escenario::Escenario, sim::Mundo)> {
    let p = std::env::var_os("OPENPATTERSON_DISC")?;
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let gr = grabacion(g);
    let o = &gr.arranque.partida;
    let nivel = game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).expect("cargar el nivel");
    let mundo = game::partida::crear(&nivel, &gr.arranque);
    let esc = game::escenario::escenario(&nivel);
    Some((nivel, esc, mundo))
}

/// Como [`partida`], tras el primer paso sin mandos: el jugador ya tiene las armas del juego de la partida
/// (`Player_Restart`).
fn partida_armada(g: &str) -> Option<(sim::escenario::Escenario, sim::Mundo)> {
    let (_, esc, mut m) = partida(g)?;
    m.paso(&esc, &[sim::Comando::default(); 2]);
    Some((esc, m))
}

/// El jugador del objeto `obj[H]` de un argumento: el 0 es `g_pPlayerObj` (el primero que se crea) y el 1 el otro.
fn jugador_de(l: &Llamada, arg: &str, primero: &str) -> usize {
    let Valor::Puntero(t) = &l.arg(arg).unwrap().valor else {
        panic!("{arg} no es un objeto");
    };
    usize::from(t != primero)
}

/// El handle (`obj[H]`) del jugador 0 en una grabación: el del primer `Player_Init`.
fn primer_jugador(g: &str) -> String {
    let l = llamadas(g, "Player_Init");
    let Valor::Puntero(t) = &l[0].arg("obj").unwrap().valor else {
        panic!("Player_Init sin objeto");
    };
    t.clone()
}

/// Un jugador suelto, para las funciones que solo miran lo que se les pasa.
fn jugador() -> Jugador {
    Jugador::new(
        Handle {
            indice: 0,
            generacion: 0,
        },
        Inicio::default(),
    )
}

/// Lo que hace falta para avisar de que no hay disco.
fn sin_disco() {
    eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
}

/// Las banderas de `PlayerCtl.flags` que se miran aquí (`level.h:2180-2193`).
mod pl {
    pub const AIMING: i64 = 0x20;
    pub const SCOPE_MASK: i64 = 0x100;
    pub const HOLSTERING: i64 = 0x800;
    pub const FIRED: i64 = 0x4_0000;
    pub const SLOW_AIM: i64 = 0x8_0000;
    pub const ON_ENEMY: i64 = 0x10_0000;
}

/// Lo que el jugador tiene bajo la mira según `PL_ON_ENEMY` y el bit de signo (`PL_ENEMY_FAR`) de las banderas.
fn bajo_la_mira(flags: i64) -> u8 {
    let flags = flags as i32;
    if i64::from(flags) & pl::ON_ENEMY != 0 {
        bajo_mira::ENEMIGO | if flags < 0 { bajo_mira::LEJOS } else { 0 }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------------------------------------
// Distancias y vectores (`player.c:40-93`).

/// `inl_DistV` (player.c:40): el eje mayor de un `VECTOR` más un cuarto de los otros dos. El port:
/// [`sim::proyectil::distancia_aprox`] con el vector de la llamada.
#[test]
fn inl_dist_v() {
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "inl_DistV") {
            let b = bytes(&l, "v", false);
            let d = [s32(b, 0), s32(b, 4), s32(b, 8)];
            assert_eq!(
                i64::from(sim::proyectil::distancia_aprox(d)),
                vuelta(&l),
                "{g} llamada {} (paso {}): {d:?}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("inl_dist_v: {n} llamadas");
    if con_datos() {
        assert!(n >= 1500, "{n}");
    }
}

/// `inl_ToSV` (player.c:86): el `VECTOR` 16.16 a unidades en un `SVECTOR` (`>> 16`; `setVector` se queda con los 16
/// bits bajos) y el cuarto `s16` (`pad`) sin tocar. El port: [`sim::proyectil::unidades`].
#[test]
fn inl_to_sv() {
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "inl_ToSV") {
            let b = bytes(&l, "v", false);
            let p = sim::fijo::Vec3Fx::new(
                sim::fijo::Fx(s32(b, 0)),
                sim::fijo::Fx(s32(b, 4)),
                sim::fijo::Fx(s32(b, 8)),
            );
            let (a, d) = (bytes(&l, "s", false), bytes(&l, "s", true));
            let s16 = |b: &[u8], o: usize| i16::from_le_bytes([b[o], b[o + 1]]);
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            assert_eq!(
                sim::proyectil::unidades(p).map(|c| c as i16),
                [s16(d, 0), s16(d, 2), s16(d, 4)],
                "{donde}"
            );
            assert_eq!(s16(d, 6), s16(a, 6), "{donde}: pad");
            n += 1;
        }
    }
    eprintln!("inl_to_sv: {n} llamadas");
    if con_datos() {
        assert!(n >= 200, "{n}");
    }
}

/// `inl_ApproxLen2` (player.c:65): la distancia aproximada en planta, |x| + |z| menos la mitad del menor (la de los
/// jugadores que se tocan, `Player_OnTouch`, y la de la cámara y el arma a la mira, `Player_UpdateAim`). El port:
/// [`sim::objetos::distancia_planta`].
#[test]
fn inl_approx_len2() {
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "inl_ApproxLen2") {
            let (x, z) = (num(&l, "x") as i32, num(&l, "z") as i32);
            assert_eq!(
                i64::from(sim::objetos::distancia_planta(x, z)),
                vuelta(&l),
                "{g} llamada {} (paso {}): x {x} z {z}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("inl_approx_len2: {n} llamadas");
    if con_datos() {
        assert!(n >= 1400, "{n}");
    }
}

/// `inl_MinOf` (player.c:78): el menor de dos. Solo la llama `Player_OnTouch` (player.c:1979-1993) con el empuje de
/// cada eje y su tope, 0x320000. El port: el tope del empuje de [`sim::objetos::separar`]
/// ([`sim::objetos::SEPARA_MAX`]) y `min`.
#[test]
fn inl_min_of() {
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "inl_MinOf") {
            let (a, b) = (num(&l, "a") as i32, num(&l, "b") as i32);
            let donde = format!("{g} llamada {} (paso {}): a {a} b {b}", l.n, l.paso);
            assert_eq!(b, sim::objetos::SEPARA_MAX, "{donde}: el tope");
            assert_eq!(
                i64::from(a.min(sim::objetos::SEPARA_MAX)),
                vuelta(&l),
                "{donde}"
            );
            n += 1;
        }
    }
    eprintln!("inl_min_of: {n} llamadas");
    if con_datos() {
        assert!(n >= 12, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// El giro y el cabeceo (`player.c:3027-3073`).

/// `PlayerScale` (player.c:3043): el giro rebajado por la mira telescópica (`PL_SCOPE_MASK`), la mira móvil
/// (`PlayerScaleAim` en los modos 0 y 1) o el enemigo bajo la mira (`PL_ON_ENEMY`, más con el bit de signo). El port:
/// [`sim::jugador::Jugador::escala`] con el modo (`ctlMode`) y las banderas de la llamada. El port no tiene FAST AIM:
/// `PL_SLOW_AIM` va siempre (`PlayerApplyOptions` con las opciones de serie).
#[test]
fn player_scale() {
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "PlayerScale") {
            let flags = antes(&l, "ctl.flags");
            let modo = antes(&l, "ctl.ctlMode") as u8;
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            assert_ne!(flags & pl::SLOW_AIM, 0, "{donde}: sin PL_SLOW_AIM");
            let entra = s32(bytes(&l, "v", false), 0);
            let sale = s32(bytes(&l, "v", true), 0);
            let mut j = jugador();
            j.armas.mira = flags & pl::SCOPE_MASK != 0;
            j.sobre_enemigo = bajo_la_mira(flags);
            assert_eq!(
                j.escala(modo, entra),
                sale,
                "{donde}: modo {modo} flags {flags:#X} v {entra}"
            );
            n += 1;
        }
    }
    eprintln!("player_scale: {n} llamadas");
    if con_datos() {
        assert!(n >= 2000, "{n}");
    }
}

/// `PlayerScaleAim` (player.c:3027): con la mira móvil, el giro a 3/8 con `PL_SLOW_AIM` y, con un enemigo bajo la
/// mira, a la mitad o a la cuarta parte. El port: [`sim::jugador::Jugador::escala_movil`].
#[test]
fn player_scale_aim() {
    let (mut n, mut lejos) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "PlayerScaleAim") {
            let flags = antes(&l, "ctl.flags");
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            assert_ne!(flags & pl::SLOW_AIM, 0, "{donde}: sin PL_SLOW_AIM");
            let entra = s32(bytes(&l, "v", false), 0);
            let sale = s32(bytes(&l, "v", true), 0);
            let mut j = jugador();
            j.sobre_enemigo = bajo_la_mira(flags);
            if j.sobre_enemigo & bajo_mira::LEJOS != 0 {
                lejos += 1;
            }
            assert_eq!(
                j.escala_movil(entra),
                sale,
                "{donde}: flags {flags:#X} v {entra}"
            );
            n += 1;
        }
    }
    eprintln!("player_scale_aim: {n} llamadas, {lejos} con un enemigo lejos bajo la mira");
    if con_datos() {
        assert!(n >= 1400, "{n}");
        // lejos_12_3_6219 (pot_12_3_303): PL_ENEMY_FAR.
        assert!(lejos > 0, "{n} {lejos}");
    }
}

/// `PlayerPitch` (player.c:3058): con el eje (`*v`) distinto de 0, el cabeceo menos su mitad, limitado a ±0x2AA0000.
/// El port: [`sim::jugador::Jugador::girar`] con el cabeceo (`ctl.pitch`) de la llamada y el eje cambiado de signo
/// (el del original es negativo hacia arriba), sin ratón; el cabeceo que deja es el `ctl.pitch` de después.
#[test]
fn player_pitch() {
    let (mut n, mut mueve) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "PlayerPitch") {
            let v = s32(bytes(&l, "v", false), 0);
            let mut j = jugador();
            j.cabeceo = sim::fijo::Angulo(antes(&l, "ctl.pitch") as i32);
            let mut e = entidad();
            j.girar(&mut e, &sim::Comando::default(), 0, v.wrapping_neg());
            let donde = format!("{g} llamada {} (paso {}): v {v}", l.n, l.paso);
            assert_eq!(i64::from(j.cabeceo.0), despues(&l, "ctl.pitch"), "{donde}");
            if v != 0 {
                // El original deja también el cabeceo nuevo en `*v`.
                assert_eq!(j.cabeceo.0, s32(bytes(&l, "v", true), 0), "{donde}: *v");
                mueve += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_pitch: {n} llamadas ({mueve} con el eje)");
    if con_datos() {
        assert!(n >= 2000 && mueve >= 90, "{n} {mueve}");
    }
}

/// Una entidad vacía para [`Jugador::girar`].
fn entidad() -> sim::entidad::Entidad {
    sim::entidad::Entidad {
        pos: Default::default(),
        rot: Default::default(),
        modelo: None,
        anim: None,
        blanco: None,
    }
}

// ---------------------------------------------------------------------------------------------------------
// Los ejes del mando (`PlayerAxis`, `PlayerAxisWith`, `PlayerAxisWithFlag`).

/// Un eje del comando que es un botón (±127, o −128) o nada: lo que lee el control digital (`CtlDigitalUpdate`). Lo de
/// en medio es un stick ([`sim::mando::STICK_MAX`]).
fn digital(e: i8) -> bool {
    matches!(e, 0 | 127 | -127 | -128)
}

/// Hasta qué paso (sin él) van juntos el port y el nativo en una grabación (`acuerdo.txt`: el paso y el porqué de
/// la primera diferencia).
fn acuerdo(g: &str) -> u32 {
    std::fs::read_to_string(carpeta(g).join("acuerdo.txt"))
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .unwrap_or(u32::MAX)
}

/// Lo que se compara y lo que no en [`ejes_jugando`].
#[derive(Default)]
struct Ejes {
    /// Llamadas comparadas.
    n: usize,
    /// Las que leen un stick.
    stick: usize,
    /// Las que quedan desde que el port deja de ir con el nativo.
    fuera: usize,
    /// Las comparadas con un valor distinto de 0.
    no_cero: usize,
    /// Las del stick de andar con el cabeceo suelto que el original no lee (deja 0).
    sin_leer: usize,
    /// Las del stick de andar con el cabeceo suelto que el original lee: se compara el signo.
    con_andar: usize,
    /// Las de un stick que el original no deja en 0 (fuera de la zona muerta): se compara el signo.
    stick_signo: usize,
}

/// Compara las llamadas de uno de los `PlayerAxis*` (player.c:2996-3025) con el port jugando la grabación: tras cada
/// paso, el valor del control digital del eje en el jugador del mando (`ejes[k].valor`, lo que deja
/// [`sim::jugador::EjeDigital`] con el comando del paso, `CtlDigitalUpdate`) es el `*v` que deja la llamada de ese
/// paso (la última, si hay varias del mismo eje). `eje` da, de cada llamada, el eje del original (`AXIS_*`).
///
/// Mientras un jugador mantiene `CTL_FREE_AIM` (L3) el original no lee la guiñada con la mira móvil ni el cabeceo
/// (`Player_CenterCrosshair` en vez de `PlayerAxis(AXIS_YAW)` y `PlayerAxisWith`, player.c:3160-3166, y
/// `PlayerPitchCenter` en vez de `PlayerAxisWithFlag`, player.c:3265-3268): no hay llamadas en esos pasos, y las de
/// después (`centro_12_1`: al soltar L3 el cabeceo sigue con el valor y la velocidad de antes, de −0x3C0000 a 0 y a
/// 0x3C0000 en dos pasos) comparan que el port tampoco los haya leído.
///
/// No se comparan:
/// - Las llamadas en que el original lee un stick (el eje del comando no es un botón, o está suelto con un stick en el
///   eje de andar, que `PlayerAxisWith*` leen con la configuración del cabeceo): el port no tiene la curva del mando
///   (`g_CtlStickCurve`, [`sim::jugador::EjeDigital::stick`]). Con el eje suelto y un stick en el de andar que el
///   original no lee (`PlayerAxisWithFlag` sin `PL_AIMING` fuera de la mira móvil:
///   [`sim::jugador::cabeceo_con_andar`] con el modo y las banderas de la llamada), se comprueba que deja 0.
/// - Desde el paso de `acuerdo.txt`, si lo hay, desde la primera llamada con el jugador muerto en el port (el
///   nativo lo tiene vivo, leyendo el mando) o desde el primer paso en que el nativo mata a un jugador que el port no
///   (`Player_StartDeath`; `azar_12_4`, paso 3153): el port ya no va con el nativo, por otra cosa.
///
/// None sin disco.
fn ejes_jugando(funcion: &str, eje: impl Fn(&Llamada) -> usize) -> Option<Ejes> {
    let mut r = Ejes::default();
    for g in grabaciones() {
        let ls = llamadas(&g, funcion);
        if ls.is_empty() {
            continue;
        }
        let (_, esc, mut m) = partida(&g)?;
        // La última llamada de cada paso, mando y eje.
        let mut por_paso = std::collections::BTreeMap::new();
        for l in &ls {
            por_paso.insert((l.paso, num(l, "pad") as usize, eje(l)), l);
        }
        let hasta = ls.iter().map(|l| l.paso).max().unwrap();
        let fin = acuerdo(&g);
        let gr = grabacion(&g);
        // Las muertes del nativo (paso y jugador): si el port no lo mata en el mismo paso, ya no va con él.
        let primero = primer_jugador(&g);
        let muertes: std::collections::BTreeSet<(u32, usize)> = llamadas(&g, "Player_StartDeath")
            .iter()
            .map(|l| (l.paso, jugador_de(l, "obj", &primero)))
            .collect();
        'pasos: for (i, c) in gr.comandos.iter().enumerate() {
            let paso = i as u32 + 1;
            if paso > hasta {
                break;
            }
            m.paso(&esc, c);
            if (0..2).any(|k| muertes.contains(&(paso, k)) && m.jugadores[k].muerte == 0) {
                r.fuera += por_paso.range((paso, 0, 0)..).count();
                break 'pasos;
            }
            let aqui: Vec<_> = por_paso.range((paso, 0, 0)..(paso + 1, 0, 0)).collect();
            for (n, &(&(_, pad, a), l)) in aqui.iter().enumerate() {
                if paso >= fin || m.jugadores[pad].muerte > 0 {
                    r.fuera += por_paso.range((paso, 0, 0)..).count() - n;
                    break 'pasos;
                }
                // `AXIS_WALK`, `AXIS_STRAFE`, `AXIS_PITCH` y `AXIS_YAW` (`level.h:394`): en el port andar, de lado,
                // cabeceo y guiñada, con el comando de cada uno y el signo del original (andar y cabeceo, negativos
                // hacia delante y hacia arriba).
                let (k, e, signo) = match a {
                    0 => (0, c[pad].andar, -1),
                    1 => (1, c[pad].lateral, 1),
                    2 => (3, c[pad].mirar, -1),
                    _ => (2, c[pad].girar, 1),
                };
                let con_andar =
                    funcion != "PlayerAxis" && c[pad].andar != 0 && !digital(c[pad].andar);
                if e == 0 && con_andar {
                    // El stick de andar con el cabeceo suelto: el original lo lee según el modo de control y
                    // `PL_AIMING` ([`sim::jugador::cabeceo_con_andar`]); si no lo lee, deja 0. `PlayerAxisWith` es
                    // el de la mira móvil, que siempre lo lee.
                    let lee = funcion == "PlayerAxisWith"
                        || sim::jugador::cabeceo_con_andar(
                            antes(l, "ctl.ctlMode") as u8,
                            antes(l, "ctl.flags") & pl::AIMING != 0,
                        );
                    if lee {
                        // La magnitud sigue la curva del mando (divergencia declarada); el signo, el del port.
                        let port = m.jugadores[pad].cabeceo_del_andar(c[pad].andar) * signo;
                        assert_eq!(
                            port.signum(),
                            s32(bytes(l, "v", true), 0).signum(),
                            "{g} {funcion} llamada {} (paso {paso}): mando {pad}, el signo del stick de andar",
                            l.n
                        );
                        r.stick += 1;
                        r.con_andar += 1;
                    } else {
                        assert_eq!(
                            s32(bytes(l, "v", true), 0),
                            0,
                            "{g} {funcion} llamada {} (paso {paso}): mando {pad}, el stick de andar sin leerlo",
                            l.n
                        );
                        r.sin_leer += 1;
                    }
                    continue;
                }
                if !digital(e) {
                    // Un stick: la magnitud sigue la curva del mando, con su zona muerta (divergencia declarada);
                    // si el original no da 0, el signo es el de lo que lee el port
                    // ([`sim::jugador::EjeDigital::lectura`]: el stick si el digital está a 0).
                    let nativo = s32(bytes(l, "v", true), 0);
                    if nativo != 0 {
                        let port = m.jugadores[pad].ejes[k].lectura(e) * signo;
                        assert_eq!(
                            port.signum(),
                            nativo.signum(),
                            "{g} {funcion} llamada {} (paso {paso}): mando {pad}, eje {a}, el signo del stick {e}",
                            l.n
                        );
                        r.stick_signo += 1;
                    }
                    r.stick += 1;
                    continue;
                }
                let valor = m.jugadores[pad].ejes[k].valor * signo;
                assert_eq!(
                    valor,
                    s32(bytes(l, "v", true), 0),
                    "{g} {funcion} llamada {} (paso {paso}): mando {pad}, eje {a}, comando {e}",
                    l.n
                );
                if valor != 0 {
                    r.no_cero += 1;
                }
                r.n += 1;
            }
        }
    }
    Some(r)
}

/// Lo que deja [`ejes_jugando`], para el registro de la prueba.
fn informe_ejes(prueba: &str, r: &Ejes) {
    eprintln!(
        "{prueba}: {} llamadas, {} distintas de 0, {} con el stick de andar sin leer, {} con el stick de andar leído \
         ({} con stick, {} de ellas con su signo; {} con el port fuera, sin comparar)",
        r.n, r.no_cero, r.sin_leer, r.con_andar, r.stick, r.stick_signo, r.fuera
    );
}

/// `PlayerAxis` (player.c:2996): el valor de un eje, el del control digital o, si es 0, el del stick. El port:
/// [`ejes_jugando`].
#[test]
fn player_axis() {
    let Some(r) = ejes_jugando("PlayerAxis", |l| num(l, "axis") as usize) else {
        sin_disco();
        return;
    };
    informe_ejes("player_axis", &r);
    if con_datos() {
        assert!(r.n >= 150, "{}", r.n);
    }
}

/// `PlayerAxisWith` (player.c:3005): el cabeceo (`AXIS_PITCH`), del control digital, del stick o del stick de andar
/// con la configuración del cabeceo. El port: [`ejes_jugando`].
#[test]
fn player_axis_with() {
    let Some(r) = ejes_jugando("PlayerAxisWith", |_| 2) else {
        sin_disco();
        return;
    };
    informe_ejes("player_axis_with", &r);
    if con_datos() {
        assert!(r.n >= 50, "{}", r.n);
        // mirada_12_1_210 (apuntar_level2p_12_1): el cabeceo digital; level2p_12_1 paso 308: el stick de andar.
        assert!(
            r.no_cero > 0 && r.con_andar > 0,
            "{} {} {}",
            r.n,
            r.no_cero,
            r.con_andar
        );
    }
}

/// `PlayerAxisWithFlag` (player.c:3016): como `PlayerAxisWith`, con el stick de andar solo apuntando (`PL_AIMING`).
/// El port: [`ejes_jugando`].
#[test]
fn player_axis_with_flag() {
    let Some(r) = ejes_jugando("PlayerAxisWithFlag", |_| 2) else {
        sin_disco();
        return;
    };
    informe_ejes("player_axis_with_flag", &r);
    if con_datos() {
        assert!(r.n >= 1500 && r.sin_leer >= 20, "{} {}", r.n, r.sin_leer);
    }
}

// ---------------------------------------------------------------------------------------------------------
// La mira de la partida a dos (`Player_CenterCrosshair`).

/// `Player_CenterCrosshair` (player.c:2936): el desvío de la mira (`aimYaw`, `aimPitch`) a 3/4 y la mira
/// (`crossX`, `crossY`) hacia el centro de la pantalla partida (0x100, 0x47), sin salir de su margen
/// (`crossRangeX`, `crossRangeY`). El port: [`sim::jugador::Jugador::centrar_mira`] con la mira de la partida a dos
/// (`mira_2p`), el desvío y el margen de la llamada, y los topes de los ejes de giro y cabeceo del jugador
/// (`CtlDigitalGetMax`), que en el port son los de serie.
#[test]
fn player_center_crosshair() {
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "Player_CenterCrosshair") {
            let mut j = jugador();
            j.mira_2p = true;
            j.desvio = [
                antes(&l, "ctl.aimYaw") as i32,
                antes(&l, "ctl.aimPitch") as i32,
            ];
            j.rango_mira = [
                antes(&l, "ctl.crossRangeX") as i32,
                antes(&l, "ctl.crossRangeY") as i32,
            ];
            j.centrar_mira();
            let port = [j.desvio[0], j.desvio[1], j.cruz[0], j.cruz[1]].map(i64::from);
            let nativo = ["aimYaw", "aimPitch", "crossX", "crossY"]
                .map(|c| despues(&l, &format!("ctl.{c}")));
            assert_eq!(port, nativo, "{g} llamada {} (paso {})", l.n, l.paso);
            n += 1;
        }
    }
    eprintln!("player_center_crosshair: {n} llamadas");
    if con_datos() {
        assert!(n >= 15, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// La postura del cuerpo (`pose.c:45`, `pose.c:492`).

/// Un `Quat` escrito como `x,y,z,w` (`*pa[i]=…`).
fn quat(v: &Valor) -> assets::bsd::Quat {
    let Valor::Puntero(t) = v else {
        panic!("{v:?} no es un cuaternión");
    };
    let c: Vec<i16> = t.split(',').map(|x| x.parse().unwrap()).collect();
    assets::bsd::Quat {
        x: c[0],
        y: c[1],
        z: c[2],
        w: c[3],
    }
}

/// Compara las llamadas de `Pose_SlerpQuarter` o `Pose_Blend`: cada cuaternión que deja en `pd[i]` (de los `count &
/// 0xFF`) es un cuarto del camino de `pa[i]` a `pb[i]` (pose.c:514, «como inl_SlerpQuarter con los argumentos al
/// revés»): [`assets::bsd::pose::slerp`] con un cuarto, con la tabla de `ratan2` del disco (como `inl_SlerpQuarter` en
/// `t4_m04.rs`). Salvo en el caso lineal con el coseno negativo: ahí `Pose_SlerpQuarter` da `((b + a + 2) >> 2) − a`
/// (pose.c:526-530) y `inl_SlerpQuarter`, que es lo que hace el port, `a + ((−b − a + 2) >> 2)` (pose.c:176-180): el
/// cuaternión opuesto (el mismo giro), con el redondeo hacia el otro lado (±1 en alguna componente). Devuelve las
/// llamadas, los cuaterniones comparados y cuántos de ellos son de ese caso.
fn pose_cuarto(funcion: &str) -> (usize, usize, usize) {
    use assets::bsd::pose::{SLERP_EPS, SLERP_LINEAR, slerp};
    let (mut n, mut q, mut opuestos) = (0, 0, 0);
    if let Some(p) = std::env::var_os("OPENPATTERSON_DISC") {
        let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
        game::nivel::instalar_libgte(&mut d).expect("tabla de ratan2");
    } else {
        sin_disco();
        return (0, 0, 0);
    }
    let v = |q: assets::bsd::Quat| [q.x, q.y, q.z, q.w].map(i32::from);
    for g in grabaciones() {
        for l in llamadas(&g, funcion) {
            let cuenta = (num(&l, "count") & 0xFF) as usize;
            let mismo = l.arg("pd").map(|a| &a.valor) == l.arg("pa").map(|a| &a.valor);
            for i in 0..cuenta {
                let a = quat(&l.antes[&format!("pa[{i}]")]);
                let b = quat(&l.antes[&format!("pb[{i}]")]);
                // Lo de después solo sale si cambió: si `pd` es `pa`, sigue siendo `pa[i]`.
                let d = match l.despues.get(&format!("pd[{i}]")) {
                    Some(v) => quat(v),
                    None if mismo => a,
                    None => panic!("{g} llamada {}: sin pd[{i}]", l.n),
                };
                let donde = format!(
                    "{g} {funcion} llamada {} (paso {}): articulación {i}, pa {a:?} pb {b:?}",
                    l.n, l.paso
                );
                let port = slerp(a, b, 1);
                let coseno = (v(a).iter().zip(v(b)).map(|(x, y)| x * y).sum::<i32>() + 0x800) >> 12;
                let lineal_negativo = !(0x1000 - SLERP_EPS..=0x1000 + SLERP_EPS).contains(&coseno)
                    && coseno < 0
                    && 0x1000 + coseno < SLERP_LINEAR;
                if lineal_negativo {
                    let (p, d) = (v(port), v(d));
                    assert!(
                        (0..4).all(|k| (p[k] + d[k]).abs() <= 1),
                        "{donde}: port {port:?}, nativo {d:?} (el opuesto)"
                    );
                    opuestos += 1;
                } else {
                    assert_eq!(port, d, "{donde}");
                }
                q += 1;
            }
            n += 1;
        }
    }
    (n, q, opuestos)
}

/// `Pose_SlerpQuarter` (pose.c:492): un cuarto del camino entre dos poses (la del tronco que pone `Player_PoseBody`,
/// player.c:3344). El port no dibuja la postura del cuerpo del otro jugador (`app::personajes::Cuerpos` lo pone en la
/// primera pose del modelo); se compara la interpolación que tiene, [`assets::bsd::pose::slerp`], como dice
/// [`pose_cuarto`].
#[test]
fn pose_slerp_quarter() {
    let (n, q, o) = pose_cuarto("Pose_SlerpQuarter");
    eprintln!(
        "pose_slerp_quarter: {n} llamadas ({q} cuaterniones, {o} opuestos en el caso lineal negativo)"
    );
    if con_datos() {
        assert!(n >= 1300, "{n}");
    }
}

/// `Pose_Blend` (pose.c:45): `Pose_SlerpQuarter` con la cuenta en un byte. Como [`pose_slerp_quarter`].
#[test]
fn pose_blend() {
    let (n, q, o) = pose_cuarto("Pose_Blend");
    eprintln!(
        "pose_blend: {n} llamadas ({q} cuaterniones, {o} opuestos en el caso lineal negativo)"
    );
    if con_datos() {
        assert!(n >= 1300, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Los jugadores que se tocan (`Player_OnTouch`).

/// `Player_OnTouch` (player.c:1948) entre los dos jugadores: lo resuelve solo `g_pPlayerObj` (el jugador 0) y, si
/// ninguno está muerto (`OBJ_DEAD`) y están a menos de 300 en planta, los separa por igual (`move.x`, `move.z`) y
/// devuelve 1. El port decide una vez por pareja (`Mundo::choques`): [`sim::objetos::separar`] con el jugador 0
/// primero, las posiciones y el `move` de antes de los dos, si los dos chocan ([`sim::jugador::Jugador::choca`]).
///
/// - Con el jugador 0 como `obj`, la llamada es la de la pareja: se compara la decisión del port con la del nativo.
/// - Con el jugador 1 como `obj` y el 0 muerto, esta es la única llamada de la pareja: el muerto no llama a nada
///   (`Player_StartDeath` le quita el `onTouch`, player.c:286), y la del 1 vuelve sin tocarlos (`obj !=
///   g_pPlayerObj2`). Se compara la decisión del port para la pareja (el 0, muerto, primero) con lo que deja el nativo:
///   no los separa. Son 24 llamadas, 19 a menos de 300: toque_12_2_1663 (pasos 1660-1670) y pausa_12_5_2075 (2075-2082).
/// - Con el jugador 1 como `obj` y los dos vivos, la pareja la decide la llamada del 0, aparte: aquí, nada.
///
/// El muerto (`OBJ_DEAD`) es `muerte` 2 en el port también en el primer paso en que sale muerto: el golpe llega en la
/// pasada de choques del paso anterior, después de su `Player_OnTouch` (las 4 muertes con choque de `vectores_t9`), y en
/// el port en `paso_proyectiles`, después de `choques`; en el paso siguiente `Jugador::paso` lo pasa a 2 antes de
/// `choques`.
///
/// Las llamadas con otros objetos (los recogibles, tipo 101, y los objetos del escenario, 49 y 5107) van por el choque
/// general (`Obj_Collide`, player.c:2018): el nativo vuelve 0 y no cambia el `move` de ninguno, como el port, que no
/// los separa del jugador.
#[test]
fn player_on_touch() {
    const OBJ_DEAD: i64 = 0x2000_0000;
    let (mut n, mut separados, mut otros, mut muertos) = (0, 0, 0, 0);
    let (mut muerto_primero, mut muerto_primero_cerca) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_OnTouch");
        if ls.is_empty() {
            continue;
        }
        let p0 = primer_jugador(&g);
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            let mov = |a: &str, despues_: bool| {
                let f = if despues_ { despues } else { antes };
                ["x", "y", "z"].map(|c| f(l, &format!("{a}.move.{c}")) as i32)
            };
            if antes(l, "other.type") != 1 {
                assert_eq!(vuelta(l), 0, "{donde}: con otro objeto");
                for o in ["obj", "other"] {
                    assert_eq!(
                        mov(o, true),
                        mov(o, false),
                        "{donde}: {o}.move con otro objeto"
                    );
                }
                otros += 1;
                continue;
            }
            let pos = |a: &str| {
                let k = |c: &str| sim::fijo::Fx(antes(l, &format!("{a}.{c}")) as i32);
                sim::fijo::Vec3Fx::new(k("pos.x"), k("pos.y"), k("pos.z"))
            };
            let muerto = |o: &str| antes(l, &format!("{o}.flags")) & OBJ_DEAD != 0;
            // La pareja en el orden del port (el jugador 0 primero), si esta llamada es la que la decide.
            let pareja = match jugador_de(l, "obj", &p0) {
                0 => Some(("obj", "other")),
                _ if muerto("other") => Some(("other", "obj")),
                _ => None,
            };
            let (mut a, mut b) = (jugador(), jugador());
            let hit = if let Some((o0, o1)) = pareja {
                for (j, o) in [(&mut a, o0), (&mut b, o1)] {
                    let m = mov(o, false);
                    j.mov = sim::fijo::Vec3Fx::new(
                        sim::fijo::Fx(m[0]),
                        sim::fijo::Fx(m[1]),
                        sim::fijo::Fx(m[2]),
                    );
                    // Muerto (`OBJ_DEAD`), el jugador del port ya lo ha procesado (`muerte` 2).
                    j.muerte = if muerto(o) { 2 } else { 0 };
                    muertos += usize::from(j.muerte > 0);
                }
                if o0 == "other" {
                    muerto_primero += 1;
                    let d = |c: &str| {
                        (antes(l, &format!("obj.pos.{c}")) - antes(l, &format!("other.pos.{c}")))
                            >> 16
                    };
                    muerto_primero_cerca += usize::from(d("x").abs() < 300 && d("z").abs() < 300);
                }
                a.choca() && b.choca() && sim::objetos::separar(&mut a, &mut b, pos(o0), pos(o1))
            } else {
                false
            };
            assert_eq!(i64::from(hit), vuelta(l), "{donde}");
            match pareja {
                Some((o0, o1)) => {
                    for (j, o) in [(&a, o0), (&b, o1)] {
                        assert_eq!(
                            [j.mov.x.0, j.mov.y.0, j.mov.z.0],
                            mov(o, true),
                            "{donde}: {o}.move"
                        );
                    }
                }
                None => {
                    for o in ["obj", "other"] {
                        assert_eq!(mov(o, true), mov(o, false), "{donde}: {o}.move");
                    }
                }
            }
            if hit {
                separados += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "player_on_touch: {n} llamadas entre jugadores ({separados} separándolos, {muertos} con un muerto; \
         {muerto_primero} del jugador 1 con el 0 muerto, {muerto_primero_cerca} de ellas a menos de 300), {otros} con \
         otros objetos"
    );
    if con_datos() {
        assert!(
            n >= 70
                && separados >= 6
                && muertos >= 8
                && muerto_primero_cerca >= 19
                && otros >= 1000,
            "{n} {separados} {muertos} {muerto_primero_cerca} {otros}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------
// El arma (`Player_UseWeapon`, `Player_ThrowGrenade`, `Player_HolsterWeapon`).

/// Variables del objeto del jugador que miran estas funciones (`PVAR_FIRE` y `PVAR_EMPTY`, `level.h`).
const PVAR_FIRE: usize = 1;
const PVAR_EMPTY: usize = 0x10;
/// `ST_DIED` en `Obj.state` (`level.h:489`).
const ST_DIED: i64 = 0x4000;
/// `POWER_FIRE_RATE` en `PlayerCtl.powerFlags` (`level.h:820`).
const POWER_FIRE_RATE: i64 = 1 << 3;

/// Las armas del jugador `j` con el estado de la llamada (`obj.ctl.*` y las variables del objeto): ranura, munición,
/// cargadores, esperas, retroceso, carga y lanzamiento de la granada, el potenciador de cadencia y la mira.
fn armas_de(l: &Llamada, j: &mut Jugador, ctl: &str) {
    let c = |campo: &str| antes(l, &format!("{ctl}.{campo}"));
    let a = &mut j.armas;
    a.ranura = c("slot") as u8;
    for k in 0..a.municion.len() {
        a.municion[k] = c(&format!("ammo[{k}]")) as i16;
        a.cargador[k] = c(&format!("clip[{k}]")) as i16;
    }
    a.auto = c("autoFire") as i16;
    a.espera = c("fireWait") as i16;
    a.retroceso_add = c("recoilAdd") as i32;
    a.carga = c("throwCharge") as u8;
    a.lanzamiento = c("throwTimer") as u8;
    a.lanzamiento_espera = c("throwDelay") as u8;
    a.cadencia = (c("powerFlags") & POWER_FIRE_RATE != 0).then(|| c("fireShift") as u8);
    a.mira = c("flags") & pl::SCOPE_MASK != 0;
    a.apuntando = c("flags") & pl::AIMING != 0;
    a.cambiando = c("switching") != 0;
}

/// Las variables del objeto `obj` de la llamada en la animación del arma del port.
fn variables_de(l: &Llamada, j: &mut Jugador) {
    for (k, v) in j.armas.anim.vars.iter_mut().enumerate() {
        *v = antes(l, &format!("obj.vars[{k}]")) as i32;
    }
}

/// Compara lo que dejan en el `PlayerCtl` (`ctl`) y en el objeto las funciones del arma con las armas del port.
fn comparar_armas(l: &Llamada, j: &Jugador, ctl: &str, donde: &str) {
    let a = &j.armas;
    let r = usize::from(a.ranura);
    let port = [
        ("clip[slot]", i64::from(a.cargador[r])),
        ("autoFire", i64::from(a.auto)),
        ("fireWait", i64::from(a.espera)),
        ("recoilAdd", i64::from(a.retroceso_add)),
        ("throwTimer", i64::from(a.lanzamiento)),
        ("throwDelay", i64::from(a.lanzamiento_espera)),
        ("vars[PVAR_FIRE]", i64::from(a.anim.vars[PVAR_FIRE])),
        ("vars[PVAR_EMPTY]", i64::from(a.anim.vars[PVAR_EMPTY])),
    ];
    for (campo, valor) in port {
        let nativo = match campo {
            "clip[slot]" => despues(l, &format!("{ctl}.clip[{r}]")),
            "vars[PVAR_FIRE]" => despues(l, &format!("obj.vars[{PVAR_FIRE}]")),
            "vars[PVAR_EMPTY]" => despues(l, &format!("obj.vars[{PVAR_EMPTY}]")),
            _ => despues(l, &format!("{ctl}.{campo}")),
        };
        assert_eq!(valor, nativo, "{donde}: {campo}");
    }
    // La animación que arranca (`Obj_SetAnim` en el canal 0), si cambia.
    if let Some(Valor::Numero(k)) = l.despues.get("obj.chan[0].animIdx") {
        assert_eq!(
            a.anim.canales[0].programa.map(i64::from),
            Some(*k),
            "{donde}: chan[0].animIdx"
        );
    }
}

/// `Player_UseWeapon` (player.c:1350): lo que pide la animación del arma (`PVAR_FIRE`): con granada,
/// `Player_ThrowGrenade`; con el saludo, la espera del disparo; con las demás (con cargador), `Player_Fire` (una bala
/// menos, la espera, el retroceso de los subfusiles y `PL_FIRED`); y `PVAR_FIRE` a 0. El port:
/// [`sim::armas::Armas::usar`] sobre las armas del jugador del mundo que crea el juego tras su primer paso (con el juego
/// de armas de la partida), con el estado del `PlayerCtl` y las variables del objeto de la llamada. Las llamadas con el
/// jugador muerto (`ST_DIED`) no se comparan: el port no corre el arma de un jugador muerto (solo borra el disparo).
#[test]
fn player_use_weapon() {
    let (mut n, mut muertos, mut disparos, mut granadas) = (0, 0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_UseWeapon");
        if ls.is_empty() {
            continue;
        }
        let Some((esc, m)) = partida_armada(&g) else {
            sin_disco();
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            if antes(l, "obj.state") & ST_DIED != 0 {
                assert_eq!(despues(l, &format!("obj.vars[{PVAR_FIRE}]")), 0, "{donde}");
                muertos += 1;
                continue;
            }
            let mut j = m.jugadores[jugador_de(l, "obj", &p0)].clone();
            armas_de(l, &mut j, "obj.ctl");
            variables_de(l, &mut j);
            let tipo = j.armas.arma(&esc.armas).map(|d| i64::from(d.tipo));
            assert_eq!(tipo, Some(antes(l, "obj.ctl.weapon")), "{donde}: el arma");
            let s = j.armas.sistema(&esc.armas, false, false);
            let disparo = j.armas.usar(&esc.armas, &s);
            comparar_armas(l, &j, "obj.ctl", &donde);
            // `PL_FIRED`: lo pone `Player_Fire` al disparar (las granadas no).
            let antes_ = antes(l, "obj.ctl.flags") & pl::FIRED != 0;
            let despues_ = despues(l, "obj.ctl.flags") & pl::FIRED != 0;
            let granada = j
                .armas
                .arma(&esc.armas)
                .is_some_and(sim::armas::DefArma::es_granada);
            if !granada {
                assert_eq!(disparo.is_some() || antes_, despues_, "{donde}: PL_FIRED");
            } else {
                granadas += 1;
            }
            if disparo.is_some() {
                disparos += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "player_use_weapon: {n} llamadas ({disparos} disparos, {granadas} con granada), {muertos} con el jugador muerto"
    );
    if con_datos() {
        assert!(n >= 2000 && disparos >= 25, "{n} {disparos}");
        // granada_12_2_186 (centro_12_2): la granada en la mano.
        assert!(granadas > 0, "{n} {granadas}");
    }
}

/// `Player_ThrowGrenade` (player.c:2235): al soltar (`released`) con granada en el cargador y sin lanzamiento en
/// marcha, la animación de lanzar corta o larga según la carga (`throwCharge` < 0xC), su espera (`throwDelay`: 8, o
/// 0x12 y 0xF con la granada alemana), `PVAR_EMPTY` y la espera del disparo; cada llamada con el lanzamiento en marcha
/// cuenta un paso (`throwTimer`) y, al acabar la espera, la granada sale (una menos en el cargador) y el lanzamiento se
/// para. El port: [`sim::armas::Armas::lanzar`] con el arma de la ranura, la carga de la llamada y el estado del
/// `PlayerCtl`, sobre las armas del jugador del mundo que crea el juego tras su primer paso.
#[test]
fn player_throw_grenade() {
    let (mut n, mut lanzadas, mut sueltas) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_ThrowGrenade");
        if ls.is_empty() {
            continue;
        }
        let Some((esc, m)) = partida_armada(&g) else {
            sin_disco();
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            let mut j = m.jugadores[jugador_de(l, "obj", &p0)].clone();
            armas_de(l, &mut j, "obj.ctl");
            variables_de(l, &mut j);
            j.armas.carga = num(l, "throwCharge") as u8;
            let d = j.armas.arma(&esc.armas).expect("el arma de la ranura");
            assert_eq!(
                i64::from(d.tipo),
                antes(l, "obj.ctl.weapon"),
                "{donde}: el arma"
            );
            let soltado = num(l, "released") as u8;
            let granada = j.armas.lanzar(d, soltado);
            comparar_armas(l, &j, "obj.ctl", &donde);
            if granada.is_some() {
                lanzadas += 1;
            }
            if soltado != 0 {
                sueltas += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_throw_grenade: {n} llamadas ({sueltas} al soltar, {lanzadas} granadas)");
    if con_datos() {
        assert!(
            n >= 900 && sueltas >= 5 && lanzadas >= 5,
            "{n} {sueltas} {lanzadas}"
        );
    }
}

/// `Player_HolsterWeapon` (player.c:3460): si hay otra ranura con arma (`Player_NextSlot`), empieza a guardar la
/// actual: `PL_HOLSTERING`, la animación de guardar (`PANIM_HOLSTER`) y `switching` a 1; si no, nada. El port:
/// [`sim::armas::Armas::guardar`] con la ranura y la munición de la llamada, sobre las armas del jugador del mundo que
/// crea el juego tras su primer paso: `cambiando` es `switching` y `guardada`, el `PL_HOLSTERING` que pone. Y el
/// sonido de guardar el arma, frente a la voz que escribe el nativo (ver dentro); tiene que haber 45 o más.
#[test]
fn player_holster_weapon() {
    let (mut n, mut guardan, mut suenan) = (0, 0, 0);
    let mut campos = std::collections::BTreeMap::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_HolsterWeapon");
        if ls.is_empty() {
            continue;
        }
        let Some((esc, m)) = partida_armada(&g) else {
            sin_disco();
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            let mut j = m.jugadores[jugador_de(l, "obj", &p0)].clone();
            armas_de(l, &mut j, "ctl");
            j.armas.guardada = false;
            j.armas.guardar(&esc.armas);
            let antes_ = antes(l, "ctl.flags") & pl::HOLSTERING != 0;
            assert_eq!(
                j.armas.guardada || antes_,
                despues(l, "ctl.flags") & pl::HOLSTERING != 0,
                "{donde}: PL_HOLSTERING"
            );
            assert_eq!(
                i64::from(j.armas.cambiando),
                despues(l, "ctl.switching"),
                "{donde}: switching"
            );
            if let Some(Valor::Numero(k)) = l.despues.get("obj.chan[0].animIdx") {
                assert_eq!(
                    j.armas.anim.canales[0].programa.map(i64::from),
                    Some(*k),
                    "{donde}: chan[0].animIdx"
                );
            }
            if j.armas.guardada {
                guardan += 1;
            }
            // El sonido de guardar (`Sound_Play(bank, holsterSnd, obj, 0x10000, 0, 0x8000, 0x3334, 0, 0, 0, fl)`,
            // player.c:3478): lo que suena en el port al guardar ([`sim::mundo::sonidos_guardar_recargar`], lo que hace
            // `Mundo::paso` con `guardada`) frente a la voz que escribe el nativo en `g_Voices` ([`voz_escrita`]).
            let d = j.armas.arma(&esc.armas).expect("el arma de la ranura");
            let s = sim::mundo::sonidos_guardar_recargar(
                d,
                j.armas.guardada,
                false,
                j.entidad,
                sim::fijo::Vec3Fx::CERO,
            );
            match voz_escrita(l) {
                Some(v) => {
                    let s = s
                        .first()
                        .unwrap_or_else(|| panic!("{donde}: el port no suena"));
                    // El emisor: el nativo, el objeto del jugador (su handle); el port, su entidad.
                    assert_eq!(s.emisor, Some(j.entidad), "{donde}: el emisor del port");
                    let port = [
                        ("snd", i64::from(s.muestra)),
                        ("bank", i64::from(s.banco)),
                        ("baseVolume", i64::from(s.volumen)),
                        ("volRand", i64::from(s.volumen_azar)),
                        ("pitch", i64::from(s.tono)),
                        ("pitchRand", i64::from(s.tono_azar)),
                        ("loop", i64::from(s.bucle)),
                        ("range", i64::from(s.alcance)),
                        ("flags", i64::from(s.banderas)),
                        ("obj", antes(l, "obj.handle")),
                    ];
                    for (c, p) in port {
                        if let Some(n) = v.campo(c) {
                            assert_eq!(p, n, "{donde}: {c} de la voz");
                            *campos.entry(c).or_insert(0) += 1;
                        }
                    }
                    suenan += 1;
                }
                None => assert!(s.is_empty(), "{donde}: el port suena y el nativo no"),
            }
            n += 1;
        }
    }
    eprintln!(
        "player_holster_weapon: {n} llamadas ({guardan} guardando, {suenan} con su sonido comparado); campos de la voz \
         escritos y comparados: {campos:?}"
    );
    if con_datos() {
        let c = |k: &str| campos.get(k).copied().unwrap_or(0);
        assert!(
            n >= 45
                && guardan >= 45
                && suenan >= 45
                && c("snd") >= 10
                && c("baseVolume") >= 70
                && c("obj") >= 100,
            "{n} {guardan} {suenan} {campos:?}"
        );
    }
}

/// La voz que hace sonar la llamada (la del bit que enciende en `g_KeyOnMask` o, sin él, la entrada de `g_Voices`
/// cuya muestra cambia), con lo que escribe de ella `Sound_Play` (sound.c:299-320) y la memoria trae: solo lo que
/// cambia, así que una voz que vuelve a sonar con la misma muestra no trae `snd`.
///
/// Lo que se compara es lo que el port lleva en su [`sim::sonido::Sonido`]: `snd`, `bank`, `baseVolume`, `volRand`,
/// `pitch`, `pitchRand`, `loop`, `range`, `flags` y `obj` (el emisor). Lo demás es de la voz y no del sonido:
/// - `volume` es `baseVolume << 7` con tope (sound.c:301-304);
/// - `age`, `fadeN`, `fadeOut` y `fadeI` se ponen a 0, o a lo que dice la voz libre (`Sound_FindFreeVoice`);
/// - `x`, `y` y `z` son la posición del emisor (`pos >> 16`, sound.c:323), que `Sound_Update` vuelve a tomar de él en
///   cada paso (sound.c:111-115).
struct Voz(Vec<(String, i64)>);

impl Voz {
    fn campo(&self, c: &str) -> Option<i64> {
        self.0.iter().find(|(k, _)| k == c).map(|&(_, v)| v)
    }
}

fn voz_escrita(l: &Llamada) -> Option<Voz> {
    let mascara = l
        .mem
        .iter()
        .find(|x| x.nombre.split(" (").next() == Some("g.g_KeyOnMask"))
        .and_then(|x| Some(x.despues.numero()? & !x.antes.numero()?))
        .filter(|&m| m != 0)
        .map(|m| m.trailing_zeros().to_string());
    let i = mascara.or_else(|| {
        l.mem.iter().find_map(|x| {
            let n = x.nombre.split(" (").next()?;
            n.strip_prefix("g.g_Voices[")?
                .strip_suffix("].snd")
                .map(str::to_string)
        })
    })?;
    let prefijo = format!("g.g_Voices[{i}].");
    Some(Voz(l
        .mem
        .iter()
        .filter_map(|x| {
            let c = x.nombre.split(" (").next()?.strip_prefix(&prefijo)?;
            Some((c.to_string(), x.despues.numero()?))
        })
        .collect()))
}

// ---------------------------------------------------------------------------------------------------------
// La partida (`objects.c:2044`, `load_scene.c:860-871`).

/// `SetPushDir` (objects.c:2044): pone la dirección del empuje del potenciador (`g_PushDir`) y devuelve la que había.
/// Aquí las de `InitLevel` (main_loop.c:572), que la apaga (0) al empezar; las de `Powerup_Grant` y `Powerup_Expire`
/// (el potenciador de empujón) las compara `t9_recogibles` (`powerup_grant`, `powerup_expire`). El port:
/// [`sim::partida::Partida::empuje`] del mundo que crea el juego es el de la llamada, y el que había (la vuelta)
/// también; el de cada jugador ([`sim::partida::DelJugador::empuje`]), lo mismo.
#[test]
fn set_push_dir() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "SetPushDir");
        if ls.is_empty() {
            continue;
        }
        let Some((_, _, m)) = partida(&g) else {
            sin_disco();
            return;
        };
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            if l.desde.as_deref() != Some("InitLevel") {
                continue;
            }
            assert_eq!(i64::from(m.partida.empuje), num(l, "dir"), "{donde}");
            assert_eq!(
                i64::from(m.partida.empuje),
                vuelta(l),
                "{donde}: la de antes"
            );
            for j in &m.jugadores {
                assert_eq!(
                    i64::from(j.partida.empuje),
                    num(l, "dir"),
                    "{donde}: del jugador"
                );
            }
            n += 1;
        }
    }
    eprintln!("set_push_dir: {n} llamadas");
    if con_datos() {
        assert!(n >= 6, "{n}");
    }
}

/// `PlayerApplyOptions` (level2p/player.c:818): aplica las opciones de control del jugador. La llaman `Player_Init` (por
/// `inl_SetupPlayer`, paso 0) y `Player_Update` cuando el tipo de mando no es el de las opciones aplicadas
/// (`padType`, player.c:1034). En el paso 0 aún no hay mando (`g_PadAnalog` 0): esquema 5 (el digital), que
/// `Player_Update` cambia en el paso 1, con el mando analógico, por el esquema de las opciones (el 1 de serie). Deja la
/// mira de la pantalla partida (`crossRangeX`/`Y`, sin ZOOM AIM), `PL_SLOW_AIM` (FAST AIM apagado), quita
/// `PL_PITCH_LOCK` y pone de pie (`eyeHeightGoal`). La espera `optionsWait` de 30 solo cuenta en el cambio de mando
/// siguiente, que en las grabaciones no hay. El port: el jugador nuevo de la partida ([`game::partida::crear`]) con
/// [`sim::jugador::RANGO_MIRA_2P`], de pie, y las opciones de control de la grabación ([`sim::OpcionesMando`]: el
/// esquema, la inversión, ZOOM AIM y FAST AIM, con el giro lento sin ella, `player_scale_aim`). `DROP_COMBO` (soltar un recogible) no se
/// mantiene en ninguna llamada de los datos: solo corre en el paso 0 y en el 1.
#[test]
fn player_apply_options() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "PlayerApplyOptions");
        if ls.is_empty() {
            continue;
        }
        let Some((_, _, m)) = partida(&g) else {
            sin_disco();
            return;
        };
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            let pad = num(l, "pad") as usize;
            let j = &m.jugadores[pad];
            assert!(l.paso <= 1, "{donde}: solo al empezar");
            let esquema = if l.paso == 0 {
                5
            } else {
                i64::from(j.mando.esquema)
            };
            assert_eq!(despues(l, "ctl.ctlScheme"), esquema, "{donde}: esquema");
            assert_eq!(
                despues(l, "ctl.padType"),
                i64::from(l.paso == 1),
                "{donde}: tipo de mando"
            );
            assert_eq!(
                despues(l, "ctl.ctlInvert"),
                i64::from(j.mando.invertir),
                "{donde}: inversión"
            );
            assert_eq!(
                [despues(l, "ctl.crossRangeX"), despues(l, "ctl.crossRangeY")],
                j.rango_mira.map(i64::from),
                "{donde}: recorrido de la mira"
            );
            let f = despues(l, "ctl.flags");
            assert_eq!(f & 0x40_0000 != 0, j.mando.zoom, "{donde}: PL_ZOOM_AIM");
            assert_eq!(f & 0x8_0000 != 0, !j.mando.rapida, "{donde}: PL_SLOW_AIM");
            assert_eq!(f & 0x10, 0, "{donde}: PL_PITCH_LOCK");
            assert_eq!(f & 0x2 != 0, j.agachado, "{donde}: agachado");
            assert_eq!(
                despues(l, "ctl.eyeHeightGoal"),
                i64::from(j.ojo_meta),
                "{donde}: ojos"
            );
            assert_eq!(despues(l, "ctl.optionsWait"), 30, "{donde}: espera");
            n += 1;
        }
    }
    eprintln!("player_apply_options: {n} llamadas");
    if con_datos() {
        assert!(n >= 8, "{n}");
    }
}

/// `Match_WeaponSet` (load_scene.c:868): el juego de armas elegido en la shell (`g_MatchWeaponSet`). El port: el de
/// las opciones de la partida de la grabación (`OpcionesPartida::armas`), con el que el juego carga las armas.
#[test]
fn match_weapon_set() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Match_WeaponSet");
        if ls.is_empty() {
            continue;
        }
        let o = grabacion(&g).arranque.partida;
        for l in &ls {
            assert_eq!(i64::from(o.armas), vuelta(l), "{g} llamada {}", l.n);
            n += 1;
        }
    }
    eprintln!("match_weapon_set: {n} llamadas");
    if con_datos() {
        assert!(n >= 6, "{n}");
    }
}

/// `Match_CharacterName` (load_scene.c:860): el nombre del personaje del jugador 0 (`(u8) player == 0`) o del 1
/// (`g_CharNames[g_MatchChar1]` o `[g_MatchChar2]`). La vuelta es la dirección del texto en `LEVEL2P.BIN`. El port: el
/// nombre que enseña el marcador ([`game::nivel::nombre_personaje`], el que pone la aplicación al cargar la partida)
/// con los personajes de la grabación (`OpcionesPartida::personajes`), frente al texto de esa dirección en la imagen
/// del overlay.
#[test]
fn match_character_name() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Match_CharacterName");
        if ls.is_empty() {
            continue;
        }
        let Some((nivel, _, _)) = partida(&g) else {
            sin_disco();
            return;
        };
        let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
        let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
        let exe = d.read_file("LEVEL2P.BIN").expect("LEVEL2P.BIN");
        let ov = assets::exe::Overlay::parse(&exe).unwrap();
        let img = ov.image();
        let o = grabacion(&g).arranque.partida;
        for l in &ls {
            let k = usize::from(num(l, "player") as u8 != 0);
            let dir = vuelta(l) as u32;
            let off = img.offset(dir).expect("el texto en la imagen");
            let fin = img.bytes[off..].iter().position(|&b| b == 0).unwrap();
            let texto = String::from_utf8_lossy(&img.bytes[off..off + fin]);
            let port = game::nivel::nombre_personaje(&nivel.tablas2p, o.personajes, k);
            assert_eq!(port, texto, "{g} llamada {} (jugador {k})", l.n);
            n += 1;
        }
    }
    eprintln!("match_character_name: {n} llamadas");
    if con_datos() {
        assert!(n >= 6, "{n}");
    }
}
