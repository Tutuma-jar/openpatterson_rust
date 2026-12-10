//! Crea la partida de cada nivel de la misión 1 desde el disco, si se indica la imagen en
//! `OPENPATTERSON_DISC` (un `.cue`, `.bin` o `.iso`). Sin la variable, se salta.

use game::{escenario, partida};
use sim::fijo::Vec3Fx;
use sim::trig::isqrt;
use sim::{Arranque, Comando, Grabacion, Traza, accion};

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
            municion_llena: false,
        };
        let mut m = partida::crear(&nivel, &a);
        assert_eq!(m.jugadores.len(), 2);
        let (pos, _) = nivel.inicio(0).expect("punto de inicio");
        assert_eq!(m.entidad_jugador(0).unwrap().pos, Vec3Fx::de_unidades(pos));
        let animadas = m.entidades.iter().filter(|(_, e)| e.anim.is_some()).count();
        assert!(
            animadas + m.enemigos.len() > 0,
            "{id}: sin entidades animadas"
        );
        assert!(m.colores.is_some(), "{id}: sin colores animados");

        // Bajo el punto de inicio hay suelo de la zona: el jugador cae a él en los primeros pasos si no
        // hay nada más cerca (en 1_1 está 65 por encima; en 1_3, 342, sobre un objeto de la escena).
        let esc = escenario::escenario(&nivel);
        assert_eq!(esc.zonas.len(), nivel.tsps.len());
        let escaleras = match id {
            "1_1" => 0,
            "1_2" => 2,
            _ => 1,
        };
        assert_eq!(esc.escaleras.len(), escaleras, "{id}: escaleras");
        assert!(esc.escaleras.iter().all(|l| l.radio > 0 && l.alto > 0));
        // Las cajas de los objetos: en 1_1, 13 objetos, 3 sólidos y 2 cajas sin modelo; en 1_2, 12
        // objetos y 8 cajas; en 1_3, una caja (el resto se rompe y no choca).
        let cajas = match id {
            "1_1" => 18,
            "1_2" => 20,
            _ => 1,
        };
        assert_eq!(esc.cajas.len(), cajas, "{id}: cajas");
        assert!(esc.cajas.iter().all(|c| c.radio > 15 && c.lo != c.hi));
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
            m.paso(&esc, &c);
            otra.paso(&esc, &c);
        }
        assert_eq!(m.huella(), otra.huella(), "{id}");

        // Un paseo: andar girando de vez en cuando y saltando, sin caer fuera del mundo ni quedarse
        // en el aire.
        let mut m = partida::crear(&nivel, &a);
        let inicio = m.entidad_jugador(0).unwrap().pos;
        let mut lejos = 0i64;
        for i in 0..900u32 {
            let c = Comando {
                andar: 127,
                girar: if (i / 40) % 3 == 0 { 127 } else { 0 },
                acciones: if i % 97 == 0 { accion::SALTAR } else { 0 },
                ..Default::default()
            };
            m.paso(&esc, &[c]);
            let p = m.entidad_jugador(0).unwrap().pos;
            assert!(
                p.y.0 < sim::jugador::FUERA_DEL_MUNDO,
                "{id}: fuera del mundo en el paso {i}"
            );
            let (dx, dz) = (
                i64::from((p.x - inicio.x).entero()),
                i64::from((p.z - inicio.z).entero()),
            );
            lejos = lejos.max(dx * dx + dz * dz);
        }
        assert!(lejos > 500 * 500, "{id}: no se ha movido");
        for _ in 0..60 {
            m.paso(&esc, &[Comando::default()]);
        }
        assert!(m.jugadores[0].en_suelo, "{id}: en el aire");
        let p = m.entidad_jugador(0).unwrap().pos;
        eprintln!(
            "{id}: paseo hasta {} unidades, acaba en {:?}",
            isqrt(lejos as u64),
            [p.x.entero(), p.y.entero(), p.z.entero()]
        );
    }
}

/// Las grabaciones de regresión de `grabaciones/` se reproducen igual que su traza.
#[test]
fn grabaciones_de_regresion() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let carpeta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones");
    let mut grabaciones: Vec<_> = std::fs::read_dir(&carpeta)
        .expect("grabaciones/")
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "opgrab"))
        .collect();
    grabaciones.sort();
    assert!(!grabaciones.is_empty());
    for g in grabaciones {
        let grabacion = Grabacion::from_bytes(&std::fs::read(&g).unwrap()).expect("leer");
        let esperada = std::fs::read_to_string(g.with_extension("traza")).expect("su traza");
        let nivel = game::nivel::cargar(&mut disc, &grabacion.arranque.nivel).expect("nivel");
        let mut m = partida::crear(&nivel, &grabacion.arranque);
        let esc = escenario::escenario(&nivel);
        let traza = sim::grabacion::reproducir(&mut m, &esc, &grabacion);
        assert_eq!(
            traza.primera_diferencia(&Traza::from_texto(&esperada)),
            None,
            "{}",
            g.display()
        );
    }
}

/// Las ranuras de arma de la misión 1 y el Garand de 1_1 con su programa de animación del disco:
/// partida nueva con el cargador vacío; con munición, recarga sola y dispara cada 21 pasos manteniendo
/// el botón (20 de `fireDelay` y uno para arrancar la animación).
#[test]
fn armas_de_la_mision_1() {
    use sim::armas::tipo;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    for (id, tipos) in [
        ("1_1", vec![tipo::GARAND, tipo::GRANADA]),
        ("1_2", vec![tipo::GARAND, tipo::SUBFUSIL, tipo::GRANADA]),
        (
            "1_3",
            vec![tipo::GARAND, tipo::SUBFUSIL, tipo::ESCOPETA, tipo::GRANADA],
        ),
    ] {
        let nivel = game::nivel::cargar(&mut disc, id).expect("cargar el nivel");
        let esc = escenario::escenario(&nivel);
        let t: Vec<u8> = esc.armas.iter().map(|d| d.tipo).collect();
        assert_eq!(t, tipos, "{id}");
    }
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        municion_llena: false,
    };
    let mut m = partida::crear(&nivel, &a);
    m.paso(&esc, &[Comando::default()]);
    let j = &m.jugadores[0];
    assert_eq!(esc.armas[usize::from(j.armas.ranura)].tipo, tipo::GARAND);
    assert_eq!(j.armas.cargador[usize::from(j.armas.ranura)], 0);
    let r = usize::from(m.jugadores[0].armas.ranura);
    m.jugadores[0].armas.municion[r] = 30;
    let mut disparos = Vec::new();
    for t in 0..400 {
        let c = Comando {
            acciones: if t >= 40 { accion::DISPARAR } else { 0 },
            ..Comando::default()
        };
        let antes = m.jugadores[0].armas.cargador[r];
        m.paso(&esc, &[c]);
        if m.jugadores[0].armas.cargador[r] < antes {
            disparos.push(t);
        }
    }
    let j = &m.jugadores[0];
    assert_eq!(
        j.armas.cargador[r] + j.armas.municion[r],
        30 - disparos.len() as i16
    );
    // Un cargador de 8, la recarga sola (57 pasos de animación) y otro.
    assert_eq!(disparos.len(), 16, "{disparos:?}");
    assert!(
        disparos[..8].windows(2).all(|w| w[1] - w[0] == 21),
        "{disparos:?}"
    );
    assert_eq!(disparos[8] - disparos[7], 57, "{disparos:?}");
}

/// Combate en 1_1: los soldados tienen sus piezas de golpe del disco; con uno solo delante a 400 y
/// apuntándole al pecho en cada paso (se mueve), unos tiros del Garand lo matan y suelta lo suyo.
#[test]
fn disparar_a_un_soldado_de_1_1() {
    use sim::fijo::{Angulo, Fx};
    use sim::proyectil::Quien;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    assert!(!esc.golpes.is_empty());
    for g in &esc.golpes {
        // La cabeza (pieza 0) queda por encima de los pies en el primer fotograma.
        let a = g
            .centros
            .iter()
            .find(|a| !a.is_empty())
            .expect("fotogramas");
        let (cabeza, pie) = (a[0][0][1], a[0].last().unwrap()[1]);
        assert!(cabeza < pie - 150, "{:08X}: {cabeza} {pie}", g.id);
    }
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        municion_llena: false,
    };
    let mut m = partida::crear(&nivel, &a);
    m.paso(&esc, &[Comando::default()]);
    // Solo el primero; los demás no estorban.
    m.enemigos.truncate(1);
    let h = m.enemigos[0].entidad;
    let objetivo = m.enemigos[0].c.pos;
    let j = m.jugadores[0].entidad;
    let e = m.entidades.get_mut(j).unwrap();
    e.pos = Vec3Fx::new(objetivo.x, objetivo.y, Fx(objetivo.z.0 - (400 << 16)));
    m.jugadores[0].pos_segura = e.pos;
    let r = usize::from(m.jugadores[0].armas.ranura);
    m.jugadores[0].armas.municion[r] = 30;
    for _ in 0..60 {
        m.paso(&esc, &[Comando::default()]);
    }
    // Al pecho (la pieza 7) desde el ojo, en cada paso.
    let c = Comando {
        acciones: accion::DISPARAR,
        ..Comando::default()
    };
    for _ in 0..200 {
        if m.enemigos[0].muerto() {
            break;
        }
        let pecho = m
            .objetivos(&esc)
            .into_iter()
            .find(|o| o.quien == Quien::Enemigo(h))
            .unwrap()
            .piezas[7]
            .pos;
        let p = m.entidades.get(j).unwrap().pos;
        let ojo = (p.y.0 >> 16) + m.jugadores[0].ojo;
        let (dx, dz) = (pecho[0] - (p.x.0 >> 16), pecho[2] - (p.z.0 >> 16));
        let d = isqrt((dx * dx + dz * dz) as u64) as i32;
        m.entidades.get_mut(j).unwrap().rot[1] = Angulo::de_unidades(sim::trig::ratan2(dx, dz));
        m.jugadores[0].cabeceo = Angulo::de_unidades(sim::trig::ratan2(ojo - pecho[1], d));
        m.paso(&esc, &[c]);
    }
    assert!(m.enemigos[0].muerto(), "{:?}", m.enemigos[0].c.vida);
    // Al acabar de caer, el arma suelta su munición donde se queda, junto al cuerpo.
    let pos = m.enemigos[0].c.pos;
    let n = m.recogibles.len();
    for _ in 0..300 {
        if m.recogibles.len() > n {
            break;
        }
        m.paso(&esc, &[Comando::default()]);
    }
    assert_eq!(m.recogibles.len(), n + 1, "el arma no ha soltado nada");
    let a = &m.enemigos[0].c.acoples[0];
    assert_eq!(a.flags & sim::acople::att::USADO, sim::acople::att::USADO);
    let suelto = m.recogibles.last().expect("lo que suelta").clone();
    let lejos = (suelto.pos.x.0 - pos.x.0)
        .abs()
        .max((suelto.pos.z.0 - pos.z.0).abs())
        >> 16;
    assert!(lejos < 400, "{lejos}");
    assert_eq!(
        esc.recogibles[usize::from(suelto.clase)].efecto,
        sim::recogible::Efecto::Municion(sim::armas::tipo::GARAND)
    );
    // Encima de lo que ha soltado, lo coge: su munición y el aviso.
    let antes = m.jugadores[0].armas.municion[r] + m.jugadores[0].armas.cargador[r];
    let n = m.recogibles.len();
    m.entidades.get_mut(j).unwrap().pos = suelto.pos;
    m.jugadores[0].pos_segura = suelto.pos;
    m.paso(&esc, &[Comando::default()]);
    assert_eq!(m.recogibles.len(), n - 1);
    let ahora = m.jugadores[0].armas.municion[r] + m.jugadores[0].armas.cargador[r];
    assert_eq!(ahora, antes + i16::from(suelto.cantidad));
    assert_eq!(m.jugadores[0].aviso.map(|a| a.clase), Some(suelto.clase));
}
