//! Crea la partida de cada nivel de la misión 1 desde el disco, si se indica la imagen en
//! `OPENPATTERSON_DISC` (un `.cue`, `.bin` o `.iso`). Sin la variable, se salta.

use game::{escenario, partida};
use sim::fijo::Vec3Fx;
use sim::{Arranque, Comando, accion};

#[test]
fn partidas_de_la_mision_1() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    for id in ["1_1", "1_2", "1_3"] {
        let nivel = game::nivel::cargar(&mut disc, id).expect("cargar el nivel");
        let a = Arranque {
            nivel: id.into(),
            semilla: 1,
            jugadores: 2,
            animacion: None,
            vista: None,
        };
        let mut m = partida::crear(&nivel, &a);
        assert_eq!(m.jugadores.len(), 2);
        let (pos, _) = nivel.inicio(0).expect("punto de inicio");
        assert_eq!(m.entidad_jugador(0).unwrap().pos, Vec3Fx::de_unidades(pos));
        let animadas = m.entidades.iter().filter(|(_, e)| e.anim.is_some()).count();
        assert!(animadas > 0, "{id}: sin entidades animadas");
        assert!(m.colores.is_some(), "{id}: sin colores animados");

        // Bajo el punto de inicio hay suelo de la zona: el jugador cae a él en los primeros pasos si no
        // hay nada más cerca (en 1_1 está 65 por encima; en 1_3, 342, sobre un objeto de la escena).
        let esc = escenario::escenario(&nivel);
        assert_eq!(esc.zonas.len(), nivel.tsps.len());
        let suelo = sim::suelo::suelo(&esc, Vec3Fx::de_unidades(pos)).expect("suelo en el inicio");
        let d = i32::from(pos[1]) - suelo.altura;
        assert!(
            (-512..=sim::suelo::HUNDIDO).contains(&d),
            "{id}: inicio a {d} del suelo"
        );

        // Dos partidas con los mismos comandos acaban igual.
        let mut otra = partida::crear(&nivel, &a);
        let c = [
            Comando {
                andar: 127,
                guinada: 0x8_0000,
                ..Default::default()
            },
            Comando {
                acciones: accion::SIGUIENTE_ANIMACION,
                ..Default::default()
            },
        ];
        for _ in 0..200 {
            m.paso(&c);
            otra.paso(&c);
        }
        assert_eq!(m.huella(), otra.huella(), "{id}");
    }
}
