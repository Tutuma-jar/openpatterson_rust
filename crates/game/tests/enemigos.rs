//! Los soldados de la misión 1 con su programa de animación, si se indica la imagen en
//! `OPENPATTERSON_DISC`. Sin la variable, se salta.

use game::{escenario, partida};
use sim::fijo::{Fx, Vec3Fx};
use sim::trig::{rcos, rsin};
use sim::{Arranque, Comando, Mundo};

fn arranque(id: &str) -> Arranque {
    Arranque {
        nivel: id.into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    }
}

fn nivel(id: &str) -> Option<game::nivel::Nivel> {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    Some(game::nivel::cargar(&mut disc, id).expect("cargar el nivel"))
}

/// La partida de `id` con todos sus soldados y perros: los guiones los crean según avanza el jugador.
fn con_soldados(nivel: &game::nivel::Nivel, esc: &sim::escenario::Escenario, id: &str) -> Mundo {
    let mut m = partida::crear(nivel, &arranque(id));
    for k in 0..esc.soldados.len() {
        m.add_enemigo(esc, k as u16);
    }
    m
}

/// Pone al jugador 0 a `d` unidades delante del soldado `k`, a su altura.
fn delante(m: &mut Mundo, k: usize, d: i32) {
    let c = &m.enemigos[k].c;
    let (p, g) = (c.pos, c.rot[1] >> 16);
    let j = m.jugadores[0].entidad;
    let e = m.entidades.get_mut(j).unwrap();
    e.pos = Vec3Fx::new(
        Fx(p.x.0 + (((rsin(g) * d) >> 12) << 16)),
        p.y,
        Fx(p.z.0 + (((rcos(g) * d) >> 12) << 16)),
    );
    m.jugadores[0].pos_segura = e.pos;
}

/// En 1_1 los soldados del nivel tienen su programa y su arma; el primero, con el jugador a 300
/// delante, lo ve, le dispara y le quita vida.
#[test]
fn un_soldado_de_1_1_dispara_al_jugador() {
    let Some(nivel) = nivel("1_1") else {
        return;
    };
    let esc = escenario::escenario(&nivel);
    assert_eq!(esc.soldados.len(), 28);
    assert_eq!(esc.armas_enemigo.len(), 4);
    assert!(esc.armas_enemigo[3].cohete);
    assert!(!esc.puntos.is_empty());
    assert_eq!((esc.mision, esc.nivel), (1, 1));
    let mut m = con_soldados(&nivel, &esc, "1_1");
    assert_eq!(m.enemigos.len(), 28);
    assert!(m.enemigos.iter().all(|e| e.anim.programa(0).is_some()));
    m.paso(&esc, &[Comando::default()]);
    m.enemigos.truncate(1);
    delante(&mut m, 0, 300);
    let mut tiros = 0;
    for _ in 0..600 {
        let antes = m.proyectiles.len();
        m.paso(&esc, &[Comando::default()]);
        tiros += m.proyectiles.len().saturating_sub(antes);
    }
    let vida = m.jugadores[0].vida >> 16;
    assert!(tiros >= 5, "{tiros} tiros");
    assert!(vida < 128, "vida {vida}");
}

/// 900 pasos de 1_1 con todos los soldados son deterministas.
#[test]
fn soldados_deterministas() {
    let Some(nivel) = nivel("1_1") else {
        return;
    };
    let esc = escenario::escenario(&nivel);
    let correr = || {
        let mut m = con_soldados(&nivel, &esc, "1_1");
        for _ in 0..900 {
            m.paso(&esc, &[Comando::default()]);
        }
        m.huella()
    };
    assert_eq!(correr(), correr());
}

/// Ningún soldado de la misión 1 lleva granada en su entidad, y la sacan los programas (35, 37) que
/// eligen las variables que ponen los guiones. Con una y las órdenes de esos programas (`EVAR_ATTACH`
/// = 4 con `ATTC_SHOW` y luego con `ATTC_THROW`), el primero de 1_1 la lanza delante de él, rebota en la
/// pared que tiene a unos 300 y estalla.
#[test]
fn un_soldado_lanza_su_granada() {
    use sim::acople::{MODELO_GRANADA, att, orden};
    use sim::enemigo::evar;
    let Some(nivel) = nivel("1_1") else {
        return;
    };
    let esc = escenario::escenario(&nivel);
    assert!(esc.soldados.iter().all(|d| !d.granada));
    let mut m = con_soldados(&nivel, &esc, "1_1");
    m.enemigos.truncate(1);
    m.enemigos[0].c.acoples[2].modelo = MODELO_GRANADA;
    m.paso(&esc, &[Comando::default()]);
    delante(&mut m, 0, 700);
    let pos = m.enemigos[0].c.pos;
    m.enemigos[0]
        .anim
        .poner_var(evar::ACOPLE, 4 | orden::MOSTRAR);
    m.paso(&esc, &[Comando::default()]);
    assert!(m.enemigos[0].c.acoples[2].puesto());
    let n = m.proyectiles.len();
    m.enemigos[0]
        .anim
        .poner_var(evar::ACOPLE, 4 | orden::LANZAR);
    m.paso(&esc, &[Comando::default()]);
    assert_ne!(m.enemigos[0].c.acoples[2].flags & att::USADO, 0);
    let g = m.proyectiles[n..]
        .iter()
        .find(|p| p.clase == sim::proyectil::Clase::Granada)
        .expect("la granada")
        .clone();
    assert!(matches!(g.tirador, sim::proyectil::Tirador::Enemigo(_)));
    // Sube al salir y va hacia delante del soldado.
    assert!(g.vel.y.0 < 0);
    let gy = m.enemigos[0].c.rot[1] >> 16;
    let frente = i64::from(g.vel.x.0 >> 8) * i64::from(rsin(gy))
        + i64::from(g.vel.z.0 >> 8) * i64::from(rcos(gy));
    assert!(frente > 0);
    let lejos = |p: sim::fijo::Vec3Fx| {
        ((p.x.0 - pos.x.0) >> 16)
            .abs()
            .max(((p.z.0 - pos.z.0) >> 16).abs())
    };
    let (mut d, mut estallo) = (0, None);
    for t in 0..150 {
        m.paso(&esc, &[Comando::default()]);
        if let Some(p) = m.proyectiles.get(n) {
            d = d.max(lejos(p.pos));
        }
        if estallo.is_none() && !m.explosiones.is_empty() {
            estallo = Some(t);
        }
    }
    let t = estallo.expect("no ha estallado");
    eprintln!(
        "llega a {d} del soldado y estalla en {t}; vida {}",
        m.jugadores[0].vida >> 16
    );
    assert!((200..1200).contains(&d), "{d}");
}
