//! Tanda F1: los trucos de campaña en el nivel (`CHEAT_*`, `level.h:400-407`) del port frente al nativo del decomp
//! (`tools/nativo`, `nativo_level --trucos`), llamada a llamada.
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\f1\vectores_f1`,
//! una subcarpeta por grabación con su `.opgrab`, hecha con `replay generar ... --trucos 0xF4`, y los
//! `vectores/<función>.txt`; su marca es `f1.txt`). Sin la variable o sin el disco (`OPENPATTERSON_DISC`), las pruebas
//! se saltan con un aviso.
//!
//! Cada prueba compara además lo que haría el port sin el truco (como antes de F1, cuando el nivel solo conocía
//! `CHEAT_DROPS`) y exige que dé distinto en alguna llamada: los datos ejercitan el truco y la prueba fallaba antes.

use std::path::{Path, PathBuf};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::grabacion::truco;

// ---------------------------------------------------------------------------------------------------------
// Datos del nativo.

fn raiz() -> Option<PathBuf> {
    std::env::var_os("ORACULO_VECTORES").map(PathBuf::from)
}

/// Las grabaciones de `ORACULO_VECTORES` (sus subcarpetas), en orden.
fn grabaciones() -> Vec<String> {
    let Some(r) = raiz() else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut v: Vec<String> = std::fs::read_dir(r)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Si `ORACULO_VECTORES` es la carpeta de F1 (con su `f1.txt`) y está el disco: solo entonces se exige un mínimo.
fn con_datos() -> bool {
    std::env::var_os("OPENPATTERSON_DISC").is_some()
        && raiz().is_some_and(|r| r.join("f1.txt").exists())
}

fn llamadas(g: &str, funcion: &str) -> Vec<Llamada> {
    let c = raiz().unwrap().join(g).join("vectores");
    if !c.join(format!("{funcion}.txt")).exists() {
        return Vec::new();
    }
    Vectores::de_carpeta(&c, funcion).unwrap().llamadas
}

fn num(v: Option<&Valor>) -> Option<i64> {
    match v? {
        Valor::Numero(n) => Some(*n),
        _ => None,
    }
}

/// Un campo antes de la llamada (`*arg.campo`).
fn antes(l: &Llamada, campo: &str) -> i64 {
    num(l.antes.get(campo)).unwrap_or_else(|| panic!("llamada {}: falta {campo}", l.n))
}

/// Un campo después: el que cambió o, si no, el de antes.
fn despues(l: &Llamada, campo: &str) -> i64 {
    num(l.despues.get(campo)).unwrap_or_else(|| antes(l, campo))
}

/// Un campo de lo que devuelve la llamada (`*vuelve.campo`, que el archivo da sin `despues`).
fn vuelto(l: &Llamada, campo: &str) -> i64 {
    num(l.despues.get(campo).or_else(|| l.antes.get(campo)))
        .unwrap_or_else(|| panic!("llamada {}: falta {campo}", l.n))
}

fn arg(l: &Llamada, a: &str) -> i64 {
    match &l.arg(a).unwrap().valor {
        Valor::Numero(n) => *n,
        v => panic!("{a}: {v:?}"),
    }
}

/// La semilla del `rand` de la libc antes de la llamada (la palabra `ram:800CA2A4`), si la llamada la cambió.
fn semilla(l: &Llamada) -> Option<u32> {
    l.mem
        .iter()
        .find(|m| m.nombre.contains("800CA2A4"))
        .map(|m| m.antes.numero().unwrap_or(0) as u32)
}

fn grabacion(g: &str) -> sim::Grabacion {
    let p = raiz().unwrap().join(g).join(format!("{g}.opgrab"));
    sim::Grabacion::from_bytes(&std::fs::read(&p).unwrap()).unwrap()
}

/// El escenario y el mundo del arranque de una grabación tras el primer paso (el jugador ya tiene sus armas). None sin
/// disco.
fn partida(g: &str) -> Option<(game::nivel::Nivel, sim::escenario::Escenario, sim::Mundo)> {
    let p = std::env::var_os("OPENPATTERSON_DISC")?;
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let gr = grabacion(g);
    let nivel = game::nivel::cargar(&mut d, &gr.arranque.nivel).expect("cargar el nivel");
    let mut m = game::partida::crear(&nivel, &gr.arranque);
    let esc = game::escenario::escenario(&nivel);
    m.paso(&esc, &[sim::Comando::default()]);
    Some((nivel, esc, m))
}

fn sin_disco() {
    eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
}

/// Las armas del jugador con el `PlayerCtl` de la llamada (`obj.ctl.*`).
fn armas_de(l: &Llamada, a: &mut sim::armas::Armas) {
    let c = |campo: &str| antes(l, &format!("obj.ctl.{campo}"));
    a.ranura = c("slot") as u8;
    for k in 0..a.municion.len() {
        a.municion[k] = c(&format!("ammo[{k}]")) as i16;
        a.cargador[k] = c(&format!("clip[{k}]")) as i16;
    }
    a.auto = c("autoFire") as i16;
    a.espera = c("fireWait") as i16;
    a.cambiando = c("switching") != 0;
}

// ---------------------------------------------------------------------------------------------------------
// Las pruebas.

/// `Player_Reload` (projectile.c:1344) con `CHEAT_AMMO`: el cargador se llena sin gastar reserva. El port:
/// [`sim::armas::Armas::recargar`] con `infinita`, sobre las armas del jugador con el `PlayerCtl` de la llamada.
#[test]
fn player_reload_con_municion_infinita() {
    let (mut n, mut distintas) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_Reload");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            return sin_disco();
        };
        assert!(grabacion(&g).arranque.truco(truco::MUNICION), "{g}");
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            let mut j = m.jugadores[0].clone();
            armas_de(l, &mut j.armas);
            let r = usize::from(j.armas.ranura);
            // El jugador del mundo ya lleva los trucos de la grabación: sin ellos, como antes de F1.
            let mut sin = j.armas.clone();
            sin.infinita = false;
            j.armas.infinita = true;
            let vuelve = j.armas.recargar(&esc.armas);
            assert_eq!(
                i64::from(vuelve),
                num(l.vuelve.as_ref()).unwrap(),
                "{donde}: vuelve"
            );
            let clip = despues(l, &format!("obj.ctl.clip[{r}]"));
            let ammo = despues(l, &format!("obj.ctl.ammo[{r}]"));
            assert_eq!(i64::from(j.armas.cargador[r]), clip, "{donde}: clip");
            assert_eq!(i64::from(j.armas.municion[r]), ammo, "{donde}: ammo");
            sin.recargar(&esc.armas);
            if (i64::from(sin.cargador[r]), i64::from(sin.municion[r])) != (clip, ammo) {
                distintas += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_reload: {n} llamadas, {distintas} distintas sin el truco");
    if con_datos() {
        assert!(n >= 20 && distintas > 0, "{n} {distintas}");
    }
}

/// `Player_Fire` (player.c:1658) con `CHEAT_RAPID_FIRE`: una bala menos y la espera según `g_HeapFree` (el nativo
/// tiene siempre 35 KB o más: la cuarta parte). El port: [`sim::armas::Armas::disparar`] con `fuego_rapido` y el arma
/// de la ranura, sobre las armas del jugador con el `PlayerCtl` de la llamada.
#[test]
fn player_fire_rapido() {
    let (mut n, mut distintas) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_Fire");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            return sin_disco();
        };
        assert!(grabacion(&g).arranque.truco(truco::FUEGO_RAPIDO), "{g}");
        for l in &ls {
            let fuego = arg(l, "fire");
            let r = antes(l, "obj.ctl.slot") as usize;
            if fuego == 0 || antes(l, &format!("obj.ctl.clip[{r}]")) <= 0 {
                continue;
            }
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            let mut j = m.jugadores[0].clone();
            armas_de(l, &mut j.armas);
            let d = j.armas.arma(&esc.armas).expect("el arma").clone();
            assert_eq!(
                i64::from(d.tipo),
                antes(l, "obj.ctl.weapon"),
                "{donde}: el arma"
            );
            let mut sin = j.armas.clone();
            sin.fuego_rapido = false;
            j.armas.fuego_rapido = true;
            j.armas.disparar(&d, fuego as u8);
            let auto = despues(l, "obj.ctl.autoFire");
            assert_eq!(i64::from(j.armas.auto), auto, "{donde}: autoFire");
            assert_eq!(
                i64::from(j.armas.espera),
                despues(l, "obj.ctl.fireWait"),
                "{donde}: fireWait"
            );
            assert_eq!(
                i64::from(j.armas.cargador[r]),
                despues(l, &format!("obj.ctl.clip[{r}]")),
                "{donde}: clip"
            );
            sin.disparar(&d, fuego as u8);
            if i64::from(sin.auto) != auto {
                distintas += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_fire: {n} disparos, {distintas} distintos sin el truco");
    if con_datos() {
        assert!(n >= 20 && distintas > 0, "{n} {distintas}");
    }
}

/// `Player_OnDamage` (player.c:1281) con `CHEAT_INVINCIBLE`: ningún golpe quita salud en el nativo, y el port, que
/// corre la grabación entera, tampoco la pierde (sin el truco, sí).
#[test]
fn player_on_damage_invencible() {
    let mut n = 0;
    let mut perdida_sin = false;
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_OnDamage");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m0)) = partida(&g) else {
            return sin_disco();
        };
        let gr = grabacion(&g);
        assert!(gr.arranque.truco(truco::INVENCIBLE), "{g}");
        for l in &ls {
            assert_eq!(
                despues(l, "self.health"),
                antes(l, "self.health"),
                "{g} llamada {}: el nativo perdió salud",
                l.n
            );
            n += 1;
        }
        for invencible in [true, false] {
            let mut m = m0.clone();
            if !invencible {
                m.jugadores[0].trucos &= !truco::INVENCIBLE;
            }
            let vida = m.jugadores[0].vida;
            let mut perdio = false;
            for c in gr.comandos.iter().skip(1) {
                m.paso(&esc, c);
                perdio |= m.jugadores[0].vida < vida;
            }
            if invencible {
                assert!(!perdio, "{g}: el port perdió salud con el truco");
            } else {
                perdida_sin |= perdio;
            }
        }
    }
    eprintln!("player_on_damage: {n} golpes; sin el truco el port pierde salud: {perdida_sin}");
    if con_datos() {
        assert!(n >= 10 && perdida_sin, "{n} {perdida_sin}");
    }
}

/// `Bullet_Create` (projectile.c:1223) con `CHEAT_RICOCHET`: las balas del jugador llevan `PROJ_FUSE |
/// PROJ_RICOCHETS | PROJ_KEEPS_SPEED`. El port: las balas del jugador que crea al correr la grabación rebotan (sin el
/// truco, no).
#[test]
fn bullet_create_rebote() {
    const REBOTE: i64 = 0x40 | 0x200 | 0x800;
    let (mut n, mut balas) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Bullet_Create");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m0)) = partida(&g) else {
            return sin_disco();
        };
        let gr = grabacion(&g);
        assert!(gr.arranque.truco(truco::REBOTE), "{g}");
        for l in ls
            .iter()
            .filter(|l| l.desde.as_deref() == Some("Player_Fire"))
        {
            let f = vuelto(l, "vuelve.ctl.flags");
            assert_eq!(f & REBOTE, REBOTE, "{g} llamada {}: {f:#x}", l.n);
            n += 1;
        }
        for rebote in [true, false] {
            let mut m = m0.clone();
            if !rebote {
                m.jugadores[0].trucos &= !truco::REBOTE;
            }
            for c in gr.comandos.iter().skip(1).take(900) {
                m.paso(&esc, c);
                for p in &m.proyectiles {
                    if p.tirador == sim::proyectil::Tirador::Jugador(0)
                        && p.clase == sim::proyectil::Clase::Bala
                    {
                        assert_eq!(p.rebota, rebote, "{g}");
                        balas += 1;
                    }
                }
            }
        }
    }
    eprintln!("bullet_create: {n} balas del jugador en el nativo, {balas} vistas en el port");
    if con_datos() {
        assert!(n >= 20 && balas > 0, "{n} {balas}");
    }
}

/// `Alarm_Create` (prop.c:704) con `CHEAT_ALARM`: el sonido, el banco y el tono de la sirena. El port:
/// [`sim::alarma::sonido_truco`] con la semilla de antes de la llamada y el escenario del nivel; sin el truco sonaría
/// la muestra pedida (`snd`).
#[test]
fn alarm_create_truco() {
    let (mut n, mut distintas) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Alarm_Create");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, _)) = partida(&g) else {
            return sin_disco();
        };
        assert!(grabacion(&g).arranque.truco(truco::ALARMA), "{g}");
        for l in &ls {
            let donde = format!("{g} llamada {} (paso {})", l.n, l.paso);
            let s = semilla(l).expect("la semilla");
            let mut r = sim::rand::Rand::new(s);
            let (banco, snd, tono) =
                sim::alarma::sonido_truco(&esc, &mut r, arg(l, "pitch") as i32);
            let campo = |c: &str| vuelto(l, &format!("vuelve.ctl.tone.{c}"));
            assert_eq!(i64::from(snd), campo("snd"), "{donde}: snd");
            assert_eq!(i64::from(banco), campo("bank"), "{donde}: bank");
            assert_eq!(i64::from(tono), campo("pitch"), "{donde}: pitch");
            if arg(l, "snd") != campo("snd") {
                distintas += 1;
            }
            n += 1;
        }
    }
    eprintln!("alarm_create: {n} llamadas, {distintas} distintas sin el truco");
    if con_datos() {
        assert!(n >= 1 && distintas > 0, "{n} {distintas}");
    }
}
