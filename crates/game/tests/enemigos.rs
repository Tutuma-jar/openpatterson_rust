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
        municion_llena: false,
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
    let mut m = partida::crear(&nivel, &arranque("1_1"));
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
        let mut m = partida::crear(&nivel, &arranque("1_1"));
        for _ in 0..900 {
            m.paso(&esc, &[Comando::default()]);
        }
        m.huella()
    };
    assert_eq!(correr(), correr());
}
