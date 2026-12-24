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
            partida: Default::default(),
        };
        let mut m = partida::crear(&nivel, &a);
        assert_eq!(m.jugadores.len(), 2);
        let (pos, _) = nivel.inicio(0).expect("punto de inicio");
        assert_eq!(m.entidad_jugador(0).unwrap().pos, Vec3Fx::de_unidades(pos));
        // Los guiones arrancan: se registran para sus mensajes y ponen los objetivos.
        let registros: usize = m.guiones.registros.iter().map(Vec::len).sum();
        assert!(registros > 100, "{id}: {registros} registros");
        assert!(!m.guiones.objetivos.is_empty(), "{id}: sin objetivos");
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
        let traza = partida::reproducir(&mut disc, &grabacion).expect("reproducir");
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
        partida: Default::default(),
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
    // Los bancos del nivel suenan: casi todas sus muestras duran algo.
    assert!(!esc.duraciones.is_empty());
    assert!(esc.duraciones[0].iter().filter(|&&d| d > 0).count() > 30);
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
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    m.add_enemigo(&esc, 0);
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
    let mut sonidos = Vec::new();
    let mut nubes = Vec::new();
    for _ in 0..200 {
        sonidos.extend(m.sonidos.iter().copied());
        nubes.extend(
            m.enemigos[0]
                .c
                .polvo
                .iter()
                .filter(|n| n.vida > 0)
                .map(|n| n.pos),
        );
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
    // Los disparos suenan desde el jugador y las balas en la carne del soldado; el soldado lo oye.
    use sim::sonido::snd0;
    assert!(sonidos.iter().any(|s| s.emisor == Some(j)), "{sonidos:?}");
    assert!(
        sonidos
            .iter()
            .any(|s| s.banco == 0 && s.muestra == snd0::CARNE_A)
    );
    assert!(m.oidos.iter().any(|o| o.emisor == Some(j)));
    // Los impactos levantan polvo de su cuerpo (la violencia del disco es 0: nada de sangre), a la
    // altura del pecho o por ahí.
    assert!(!nubes.is_empty());
    let alto = (objetivo.y.0 >> 16) - nubes[0][1];
    assert!((0..300).contains(&alto), "{alto} {nubes:?}");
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
    // Su programa puede haber borrado ya el cuerpo (orden 0x17) al acabar de caer.
    if let Some(en) = m.enemigo(h) {
        let a = &en.c.acoples[0];
        assert_eq!(a.flags & sim::acople::att::USADO, sim::acople::att::USADO);
    }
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
    m.entidades.get_mut(j).unwrap().pos = suelto.pos;
    m.jugadores[0].pos_segura = suelto.pos;
    m.paso(&esc, &[Comando::default()]);
    assert!(!m.recogibles.contains(&suelto));
    assert!(
        m.sonidos
            .iter()
            .any(|s| s.muestra == snd0::MUNICION && s.emisor == Some(j))
    );
    let ahora = m.jugadores[0].armas.municion[r] + m.jugadores[0].armas.cargador[r];
    assert_eq!(ahora, antes + i16::from(suelto.cantidad));
    assert_eq!(m.jugadores[0].aviso.map(|a| a.clase), Some(suelto.clase));
}

/// Pone al jugador 0 de pie en el volumen de la entidad `e` (en un suelo dentro de él cuya celda lo
/// cuenta, o en su centro si no hay) como si llegara de fuera de toda celda: así entra en todos los
/// volúmenes del sitio.
fn entrar(m: &mut sim::Mundo, esc: &sim::escenario::Escenario, e: usize) -> bool {
    let d = &esc.guion.entidades[e];
    let p = d.pos.map(i32::from);
    let r = i32::from(d.tam[0]).abs();
    let lo_cuenta = |c: u16| {
        esc.guion
            .celdas
            .get(usize::from(c))
            .is_some_and(|l| l.iter().take(32).any(|&x| x as usize == e))
    };
    // Una rejilla de puntos dentro del volumen, de los más cercanos al centro a los más lejanos; en cada
    // uno, los suelos de arriba abajo.
    let paso = (r / 4).max(1);
    let mut puntos: Vec<(i32, i32)> = (-4..=4)
        .flat_map(|i| (-4..=4).map(move |k| (i * paso, k * paso)))
        .collect();
    puntos.sort_by_key(|&(x, z)| x * x + z * z);
    let mut sitio = None;
    'buscar: for (dx, dz) in puntos {
        for k in -6..6 {
            let q = [p[0] + dx, p[1] + k * 100, p[2] + dz];
            let Some(s) = sim::suelo::suelo(esc, Vec3Fx::de_unidades(q.map(|v| v as i16))) else {
                continue;
            };
            let pie = [q[0], s.altura, q[2]];
            if lo_cuenta(s.celda) && sim::guion::contiene(d, pie) {
                sitio = Some(pie);
                break 'buscar;
            }
        }
    }
    let Some(pie) = sitio.or_else(|| sim::guion::contiene(d, p).then_some(p)) else {
        return false;
    };
    let [x, y, z] = pie.map(|v| v as i16);
    let p = [x, y, z];
    let h = m.jugadores[0].entidad;
    let e = m.entidades.get_mut(h).unwrap();
    e.pos = Vec3Fx::de_unidades([p[0], y, p[2]]);
    m.jugadores[0].pos_segura = e.pos;
    m.jugadores[0].vida = m.jugadores[0].vida_max;
    m.guiones.dentro.clear();
    true
}

/// Los guiones de la misión 1: al empezar no hay soldados; los crean los volúmenes que pisa el
/// jugador. Cada nivel se gana en el volumen de su salida (el que manda el mensaje 141, con
/// `SetLevelState(3)`), y la partida sigue en el nivel siguiente con los pasos contados.
#[test]
fn guiones_de_la_mision_1() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    for id in ["1_1", "1_2", "1_3"] {
        let nivel = game::nivel::cargar(&mut disc, id).expect("cargar el nivel");
        let esc = escenario::escenario(&nivel);
        let a = Arranque {
            nivel: id.into(),
            semilla: 1,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: Default::default(),
        };
        let mut m = partida::crear(&nivel, &a);
        assert!(m.enemigos.is_empty(), "{id}: soldados al empezar");
        let salida = esc
            .guion
            .entidades
            .iter()
            .position(|e| e.al_entrar_jugador.contains(&141))
            .expect("la salida");
        // Por los volúmenes del jugador, menos la salida.
        let mut pisados = 0;
        for e in 0..esc.guion.entidades.len() {
            let d = &esc.guion.entidades[e];
            // Los que están junto a la salida también la pisan.
            let x = &esc.guion.entidades[salida];
            let r = i32::from(x.tam[0]) + 400;
            let (dx, dz) = (
                i32::from(d.pos[0]) - i32::from(x.pos[0]),
                i32::from(d.pos[2]) - i32::from(x.pos[2]),
            );
            let en_la_salida = dx * dx + dz * dz < r * r;
            if d.al_entrar_jugador.is_empty() || en_la_salida || !entrar(&mut m, &esc, e) {
                continue;
            }
            pisados += 1;
            for _ in 0..3 {
                m.paso(&esc, &[Comando::default()]);
            }
        }
        assert!(!m.guiones.ganado, "{id}: ganado antes de la salida");
        // Encima de un soldado, el jugador se aparta de él (`Player_OnTouch`).
        if let Some(en) = m
            .enemigos
            .iter()
            .find(|e| !e.muerto() && e.anim.alfa == 0x80)
        {
            let mut p = en.c.pos;
            p.x.0 += 20 << 16;
            let h = m.jugadores[0].entidad;
            m.entidades.get_mut(h).unwrap().pos = p;
            for _ in 0..2 {
                m.paso(&esc, &[Comando::default()]);
            }
            let q = m.entidades.get(h).unwrap().pos;
            let d = ((q.x.0 - p.x.0) >> 16).abs() + ((q.z.0 - p.z.0) >> 16).abs();
            assert!(d >= 30, "{id}: no se aparta del soldado ({d})");
        }
        // El ambiente de 1_2 es una voz en bucle de un guion (instrucción 19 con modo 3).
        if id == "1_2" {
            assert!(m.siguiente_bucle > 1, "{id}: sin bucle de guion");
        }
        assert!(pisados > 20, "{id}: {pisados} volúmenes");
        assert!(m.enemigos.len() > 10, "{id}: {} soldados", m.enemigos.len());
        // Un perro junto al jugador, sin soldados que disparen, le muerde (`PART_HIT5`).
        if let Some(k) = m
            .enemigos
            .iter()
            .position(|e| !e.muerto() && e.tipo() == sim::enemigo::tipo::PERRO)
        {
            let perro = m.enemigos.remove(k);
            m.enemigos.clear();
            m.proyectiles.clear();
            let mut p = perro.c.pos;
            m.enemigos.push(perro);
            p.z.0 += 150 << 16;
            let h = m.jugadores[0].entidad;
            m.entidades.get_mut(h).unwrap().pos = p;
            m.jugadores[0].vida = m.jugadores[0].vida_max;
            let mut mordido = false;
            for _ in 0..300 {
                m.paso(&esc, &[Comando::default()]);
                mordido |= m.jugadores[0].vida < m.jugadores[0].vida_max;
            }
            assert!(mordido, "{id}: el perro no muerde");
        }
        assert!(entrar(&mut m, &esc, salida));
        m.paso(&esc, &[Comando::default()]);
        assert!(m.guiones.ganado, "{id}: no se gana en la salida");
        if let Some(sig) = game::campana::siguiente(id) {
            let n = game::nivel::cargar(&mut disc, &sig).expect("el siguiente");
            let otra = partida::pasar(&n, &a, &m, id, &esc);
            assert_eq!(otra.paso, m.paso);
            // Dentro de la misión, cada arma sigue con la munición que tenía; en otra, de cero.
            let dot = if game::campana::ultimo_de_su_mision(id) {
                Vec::new()
            } else {
                m.jugadores[0].armas.dotacion(&esc.armas)
            };
            assert_eq!(otra.jugadores[0].dotacion, dot, "{id}");
            assert!(!otra.guiones.ganado && otra.enemigos.is_empty());
        }
        eprintln!("{id}: {pisados} volúmenes, {} soldados", m.enemigos.len());
    }
}

/// Cada nivel de la campaña se carga, crea su partida con los guiones en marcha y avanza sin romperse;
/// el jugador empieza sobre el suelo.
#[test]
fn partidas_de_la_campana() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let mut fallos = Vec::new();
    for id in game::campana::niveles() {
        let nivel = match game::nivel::cargar(&mut disc, &id) {
            Ok(n) => n,
            Err(e) => {
                fallos.push(format!("{id}: {e}"));
                continue;
            }
        };
        let esc = escenario::escenario(&nivel);
        let a = Arranque {
            nivel: id.clone(),
            semilla: 1,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: sim::OpcionesPartida {
                trucos: sim::grabacion::truco::MUNICION,
                ..Default::default()
            },
        };
        let mut m = partida::crear(&nivel, &a);
        if nivel.inicio(0).is_none() {
            fallos.push(format!("{id}: sin punto de inicio"));
        }
        let c = Comando {
            andar: 127,
            girar: 40,
            ..Default::default()
        };
        for _ in 0..300 {
            m.paso(&esc, &[c]);
        }
        let p = m.entidad_jugador(0).unwrap().pos;
        if p.y.0 >= sim::jugador::FUERA_DEL_MUNDO {
            fallos.push(format!("{id}: fuera del mundo"));
        }
        eprintln!(
            "{id}: {} compartimentos, {} volúmenes, {} objetivos, {} soldados",
            nivel.tsps.len(),
            esc.guion.entidades.len(),
            m.guiones.objetivos.len(),
            m.enemigos.len()
        );
    }
    assert!(fallos.is_empty(), "{fallos:#?}");
}

/// Cada nivel de la campaña se gana pisando sus volúmenes (con la acción dentro) y rompiendo los
/// objetos que se pueden romper: los guiones llevan hasta la salida.
#[test]
fn guiones_de_la_campana() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let mut sin_ganar = Vec::new();
    for id in game::campana::niveles() {
        let nivel = game::nivel::cargar(&mut disc, &id).expect("cargar el nivel");
        let esc = escenario::escenario(&nivel);
        let a = Arranque {
            nivel: id.clone(),
            semilla: 1,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: sim::OpcionesPartida {
                trucos: sim::grabacion::truco::MUNICION,
                ..Default::default()
            },
        };
        let mut m = partida::crear(&nivel, &a);
        let mut pisados = 0;
        let mut rotos = 0;
        let mut ganado_en = None;
        'rondas: for ronda in 0..3 {
            for e in 0..esc.guion.entidades.len() {
                let d = &esc.guion.entidades[e];
                let fin = d.clase == 0 && d.tipo == sim::guion::FIN_DE_NIVEL;
                if (d.al_entrar_jugador.is_empty() && d.al_actuar.is_empty() && !fin)
                    || !entrar(&mut m, &esc, e)
                {
                    continue;
                }
                pisados += 1;
                // Un paso dentro y luego la acción (los volúmenes con `onAction`: poner cargas,
                // abrir…), que mira los volúmenes del paso anterior (`Obj_NotifyTriggers`).
                m.paso(&esc, &[Comando::default()]);
                m.paso(
                    &esc,
                    &[Comando {
                        acciones: accion::USAR,
                        ..Default::default()
                    }],
                );
                for _ in 0..3 {
                    m.paso(&esc, &[Comando::default()]);
                }
                if m.guiones.ganado {
                    ganado_en = Some((ronda, e));
                    break 'rondas;
                }
            }
            // Los objetos que se rompen, rotos; y tiempo para las cuentas atrás de los guiones.
            while let Some(k) = m
                .objetos
                .iter()
                .position(|o| !o.muerto && esc.objetos[usize::from(o.def)].danable)
            {
                m.tocar_objeto(&esc, k, 1 << 30, true, false, None, false);
                rotos += 1;
                m.paso(&esc, &[Comando::default()]);
            }
            for _ in 0..6000 {
                m.paso(&esc, &[Comando::default()]);
                if m.guiones.ganado {
                    ganado_en = Some((ronda, usize::MAX));
                    break 'rondas;
                }
            }
        }
        eprintln!(
            "{id}: {pisados} volúmenes, {rotos} objetos rotos, {} soldados, ganado en {ganado_en:?}, objetivos {:?}",
            m.enemigos.len(),
            m.guiones
                .objetivos
                .iter()
                .map(|o| (o.id, o.hecho))
                .collect::<Vec<_>>()
        );
        if ganado_en.is_none() {
            sin_ganar.push(id);
        }
    }
    assert!(sin_ganar.is_empty(), "sin ganar: {sin_ganar:?}");
}

/// Los textos del menú de pausa salen de LEVEL.
#[test]
fn textos_de_pausa() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let t = &nivel.tablas.pause_texts;
    assert_eq!(t[assets::armas::Pausa::Pausado as usize], "PAUSED");
    assert_eq!(t[assets::armas::Pausa::Continuar as usize], "CONTINUE");
    assert_eq!(t[assets::armas::Pausa::No as usize], "NO");
    let fin: Vec<&str> = nivel.tablas.end_tims.iter().map(String::as_str).collect();
    assert_eq!(
        fin,
        [
            r"\victory.tim",
            r"\success.tim",
            r"\failure.tim",
            r"\return.tim"
        ]
    );
}

/// Con un jugador, morir lleva a la vida nueva (`InitNewLife`): el nivel empieza de nuevo sin
/// recargarse y el paso sigue contando.
#[test]
fn vida_nueva_al_morir() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: sim::OpcionesPartida {
            trucos: sim::grabacion::truco::MUNICION,
            ..Default::default()
        },
    };
    let mut m = partida::crear(&nivel, &a);
    // Con guiones no hay entidades que repitan una animación: los objetos los crean los guiones.
    assert!(m.entidades.iter().all(|(_, e)| e.anim.is_none()));
    for _ in 0..10 {
        m.paso(&esc, &[Comando::default()]);
    }
    // Un punto de la escena cambiado por la orden 53 (`AnimCmd_SetScenePoint`), y ocupado.
    assert!(!esc.puntos.is_empty());
    if m.puntos.is_empty() {
        m.puntos = esc
            .puntos
            .iter()
            .map(|p| sim::enemigo::PuntoVivo {
                var: p.var,
                usuario: 0,
            })
            .collect();
    }
    m.puntos[0] = sim::enemigo::PuntoVivo {
        var: 0x1234,
        usuario: 7,
    };
    m.jugadores[0].herir(i32::MAX);
    // El cuerpo giraba al morir.
    let spin = [1 << 16, -30 << 16];
    m.jugadores[0].giro.spin = spin;
    m.jugadores[0].giro.desfase = [5 << 16, 70 << 16];
    let mut pasos = 0;
    while !partida::toca_vida_nueva(&m) {
        m.paso(&esc, &[Comando::default()]);
        pasos += 1;
        assert!(pasos < 1000, "no llega la vida nueva");
    }
    // La cámara de la muerte y, tras ella, el fundido.
    assert!(pasos > partida::PASOS_MUERTE, "{pasos}");
    assert_eq!(m.jugadores[0].fundido, partida::PASOS_MUERTE);
    let otra = partida::vida_nueva(&nivel, &esc, &a, &m);
    // Sigue en los volúmenes en que murió (`Obj.prevCell`, `prevTriggerMask`): el primer paso no entra otra vez.
    let dentro = |m: &sim::Mundo| {
        let h = m.jugadores[0].entidad;
        let d = m.guiones.dentro.iter().find(|d| d.h == h);
        d.map(|d| (d.celda, d.mascara))
    };
    assert!(dentro(&m).is_some());
    assert_eq!(dentro(&otra), dentro(&m));
    assert_eq!(otra.paso, m.paso);
    assert_eq!(otra.jugadores[0].muerte, 0);
    assert_eq!(otra.jugadores[0].vida, otra.jugadores[0].vida_max);
    assert_eq!(otra.estadisticas, Default::default());
    assert!(!partida::toca_vida_nueva(&otra));
    // Ni `Player_Die` ni la vida nueva tocan `spin`, y `Player_PlaceAtStart` lo deja como desfase (level/spawn.c:426-427):
    // mientras saca el arma (`PL_ANIM_NO_AIM`), el cuerpo mira así de torcido.
    let g = &otra.jugadores[0].giro;
    assert_eq!((g.spin, g.desfase), (spin, spin));
    let mut sigue = otra.clone();
    sigue.paso(&esc, &[Comando::default()]);
    assert!(sigue.jugadores[0].sin_mira);
    let vista = sigue.entidad_jugador(0).unwrap().rot[1].0;
    let torcido = sigue.jugadores[0].giro.rot[1] - vista;
    assert_eq!((torcido << 4) >> 4, spin[1]);
    // El objeto escena sobrevive a `InitNewLife`: la variable del punto sigue; quien lo ocupaba se
    // ha borrado.
    assert_eq!(
        otra.puntos[0],
        sim::enemigo::PuntoVivo {
            var: 0x1234,
            usuario: 0,
        }
    );
}

/// La vida nueva con un jugador (`InitNewLife`, level/main_loop.c:354) sigue con el mismo objeto del jugador, y ni
/// `Player_Restart` ni `Player_Reset` tocan el empujón del golpe mortal, el giro ni los ejes del mando. Tres muertes de
/// `grabaciones/oraculo` corridas en el nativo de LEVEL: con lo que el jugador llevaba allí al morir y los mandos de la
/// grabación, los primeros pasos de la vida nueva lo dejan donde el nativo, al bit.
#[test]
fn la_vida_nueva_sigue_con_el_empujon() {
    use sim::fijo::{Fx, Vec3Fx};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    struct Muerte {
        corrida: &'static str,
        /// El último paso de muerto.
        paso: u32,
        empuje: [i32; 3],
        spin: [i32; 2],
        /// Su última posición sin choques (`safePos`), de la que sale la barrida contra las paredes del primer paso.
        segura: [i32; 3],
        /// Su velocidad de lado y de frente (`vel.x`, `vel.z`): el empujón del primer paso resta un cuarto de la `vel.z`
        /// con la que murió (level/player.c:747), que `Obj_Move` no cambia hasta después.
        vel: [i32; 2],
        /// Cómo estaban los ejes de andar y de lado (`g_CtlDigital`).
        ejes: [i32; 2],
        /// Paso, posición, velocidad de caída y pasos de empujón que quedan, del nativo.
        sigue: &'static [(u32, [i32; 3], i32, u8)],
    }
    let muertes = [
        // Sin mandos: solo lo mueve el empujón.
        Muerte {
            corrida: "nivel_5_4",
            paso: 907,
            empuje: [12000, -14496, -392_832],
            spin: [0, 0],
            segura: [1_395_429_760, -19_202_048, -218_618_116],
            vel: [0, 0],
            ejes: [0, 0],
            sigue: &[
                (908, [1_396_387_552, -21_772_448, -204_144_256], 131_072, 7),
                (910, [1_396_411_552, -21_244_384, -204_929_920], 393_216, 5),
                (911, [1_396_423_552, -20_832_896, -205_322_752], 524_288, 4),
            ],
        },
        // Andando y girando desde parado.
        Muerte {
            corrida: "nivel_4_3",
            paso: 789,
            empuje: [391_296, 19296, -33696],
            spin: [0, 0],
            segura: [-73_018_695, 1_900_544, 146_216_952],
            vel: [0, 0],
            ejes: [0, 0],
            sigue: &[
                (790, [-30_750_592, -5_485_728, 12_352_608], 131_072, 7),
                (792, [-30_078_592, -4_890_080, 15_770_912], 393_216, 5),
                (793, [-29_834_752, -4_444_800, 17_449_344], 524_288, 4),
                (794, [-29_693_312, -3_901_216, 19_119_584], 655_360, 3),
            ],
        },
        // Murió andando de frente y el botón sigue pulsado: el eje no vuelve a acelerar.
        Muerte {
            corrida: "nivel_5_3",
            paso: 1180,
            empuje: [-386_016, 10272, 74880],
            spin: [65536, -65536],
            segura: [-697_333, 589_824, -902_286],
            vel: [-(35 << 16), 35 << 16],
            ejes: [35 << 16, -(35 << 16)],
            sigue: &[
                (1181, [2_628_640, 589_824, -105_344], 0, 7),
                (1182, [3_962_944, 589_824, -920_704], 0, 6),
                (1183, [5_297_248, 589_824, -905_984], 0, 5),
                (1184, [6_631_552, 589_824, -923_904], 0, 4),
            ],
        },
    ];
    for x in &muertes {
        let n = x.corrida;
        let f = format!("../../grabaciones/oraculo/{n}.opgrab");
        let g = sim::Grabacion::from_bytes(&std::fs::read(f).unwrap()).unwrap();
        let nivel = game::nivel::cargar_con(&mut disc, &g.arranque.nivel, &g.arranque.partida)
            .expect("cargar el nivel");
        let esc = escenario::escenario(&nivel);
        let mut m = partida::crear(&nivel, &g.arranque);
        m.paso(&esc, &[Comando::default()]);
        m.jugadores[0].herir(i32::MAX);
        while !partida::toca_vida_nueva(&m) {
            m.paso(&esc, &[Comando::default()]);
        }
        m.paso = x.paso;
        let j = &mut m.jugadores[0];
        let [a, b, c] = x.empuje;
        j.empuje = Vec3Fx::new(Fx(a), Fx(b), Fx(c));
        j.empuje_pasos = 8;
        j.giro.spin = x.spin;
        let [a, b, c] = x.segura;
        j.pos_segura = Vec3Fx::new(Fx(a), Fx(b), Fx(c));
        for (k, v) in x.ejes.into_iter().enumerate() {
            j.ejes[k].valor = v;
            j.ejes[k].velocidad = v.abs();
        }
        (j.vel.x, j.vel.z, j.avance) = (Fx(x.vel[0]), Fx(x.vel[1]), Fx(x.vel[1]));
        j.previo = g.comandos[x.paso as usize - 1][0];
        let mut m = partida::vida_nueva(&nivel, &esc, &g.arranque, &m);
        for &(paso, pos, vel_y, quedan) in x.sigue {
            while m.paso < paso {
                let c = g.comandos[m.paso as usize].clone();
                m.paso(&esc, &c);
            }
            let (j, e) = (&m.jugadores[0], m.entidad_jugador(0).unwrap());
            assert_eq!(
                ([e.pos.x.0, e.pos.y.0, e.pos.z.0], j.vel.y.0, j.empuje_pasos),
                (pos, vel_y, quedan),
                "{n} paso {paso}"
            );
            // La altura es la del modelo del arma (`Player_SelectWeapon`), no la de pie.
            assert_eq!(j.altura, 188, "{n} paso {paso}");
        }
    }
}

/// Los actores de los dos títulos (F8, `Menu_Parse` y `Menu_LoadActors`): dos en cada uno, el oficial de
/// `GLOBAL2.RSC` (`altRsc`) y el empleado del `.rsc` del título, todos GT3 sin sombra, con sus claves, sus mallas y sus
/// texturas; la vista del título (`k_TitleEnter_ViewPos` de SHELL.BIN) y el `g_TitleCount` inicial del SLUS.
#[test]
fn actores_del_titulo() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let m = game::shell::cargar(&mut disc, 1).expect("montar las pantallas");
    assert_eq!(m.vista_titulo, [0, 0, -1000]);
    assert_eq!(m.titulos.len(), 2);
    let claves: Vec<Vec<usize>> = m
        .titulos
        .iter()
        .map(|t| t.actores.iter().map(|a| a.pista.claves.len()).collect())
        .collect();
    assert_eq!(claves, [vec![4, 17], vec![12, 23]]);
    for t in &m.titulos {
        assert_eq!(t.nombre, "m_title");
        assert!(!t.texturas_actores.is_empty());
        for a in &t.actores {
            assert_eq!(
                a.datos.flags & game::shell::modelo::TIPO,
                game::shell::modelo::GT3
            );
            assert_eq!(a.datos.has_shadow, 0);
            assert!(a.malla.as_ref().is_some_and(|g| !g.faces.is_empty()));
            // Ninguna clave mezcla vértices ni tiene otro centro que el de la pantalla.
            for c in &a.pista.claves {
                assert!(!c.mezcla);
                assert_eq!(c.clave.pantalla, [255 << 16, 119 << 16]);
            }
        }
        assert_eq!(t.actores[0].datos.alt_rsc, 1);
        assert_eq!(t.actores[1].datos.alt_rsc, 0);
    }
    // Las demás pantallas no tienen actores.
    assert!(
        m.pantallas
            .iter()
            .filter(|p| p.nombre != "m_title")
            .all(|p| p.actores.is_empty())
    );
    // `g_TitleCount` empieza en 1 (`.data` del SLUS): el primer `Shell_Init` monta `mtitle2`.
    let slus = disc
        .files()
        .into_iter()
        .map(|(p, _)| p)
        .find(|p| p.to_ascii_uppercase().starts_with("SLUS_"))
        .expect("SLUS");
    let datos = disc.read_file(&slus).expect("leer el SLUS");
    let exe = assets::exe::PsxExe::parse(&datos).expect("SLUS");
    let o = exe
        .image()
        .offset(game::shell::flujo::DIR_CUENTA_TITULO)
        .expect("g_TitleCount");
    let b = &exe.image().bytes[o..o + 4];
    assert_eq!(
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        game::shell::flujo::CUENTA_TITULO
    );
    let s = game::shell::flujo::Shell::new(m);
    assert_eq!((s.cuenta_titulo, s.variante), (2, 2));
    let t = &s.menus.pantallas[s.menus.buscar("m_title").unwrap()];
    assert_eq!(t.actores[1].pista.claves.len(), 23);
}

/// Las pantallas de la shell se montan desde los guiones de `GLOBAL.RSC`, con los enlaces resueltos.
#[test]
fn pantallas_de_la_shell() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    for t in [1, 2] {
        let m = game::shell::cargar(&mut disc, t).expect("montar las pantallas");
        let titulo = &m.pantallas[m.buscar("m_title").expect("m_title")];
        assert_eq!(titulo.elementos.len(), 7, "mtitle{t}");
        assert!(titulo.fondo.is_some());
        for p in &m.pantallas {
            for e in &p.elementos {
                assert!(
                    e.enlace.is_some() || e.nombre_enlace == "_no_link",
                    "{}: {} lleva a {} y no está",
                    p.nombre,
                    e.nombre,
                    e.nombre_enlace
                );
            }
        }
        for n in [
            "m_war",
            "m_mission",
            "m_brief",
            "m_pmeval",
            "m_postmis",
            "m_option",
        ] {
            assert!(m.buscar(n).is_some(), "falta {n}");
        }
    }
}

/// Las imágenes fijas de carga de la shell: dos mitades de 256 × 240 que no son negras.
#[test]
fn imagenes_fijas_de_la_shell() {
    use game::shell::{FIJA, Fija, imagen_fija};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    for f in [Fija::Legal, Fija::MisionNueva, Fija::FaseSiguiente] {
        let rgba = imagen_fija(&mut disc, f).expect("leer la imagen fija");
        let (w, h) = (FIJA.0 as usize, FIJA.1 as usize);
        assert_eq!(rgba.len(), w * h * 4);
        for mitad in 0..2 {
            let luz: u64 = (0..h)
                .flat_map(|y| (0..w / 2).map(move |x| (y * w + mitad * w / 2 + x) * 4))
                .map(|o| u64::from(rgba[o]) + u64::from(rgba[o + 1]) + u64::from(rgba[o + 2]))
                .sum();
            assert!(luz > 0, "{f:?}: la mitad {mitad} es negra");
        }
    }
}

/// El flujo de la campaña por la shell, con el mando: vídeos de arranque, título, partida nueva,
/// vídeo e informe de la misión, nivel, evaluación, fin de misión y el nivel siguiente.
#[test]
fn flujo_de_la_shell() {
    use game::shell::flujo::{Boton, Salida, Shell, botones};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let menus = game::shell::cargar(&mut disc, 1).expect("montar las pantallas");
    let mut s = Shell::new(menus);
    // Pasos sin tocar nada hasta que la shell pida algo que no sea cargar ni sonar.
    let esperar = |s: &mut Shell, b: Option<Boton>| -> Salida {
        for i in 0..2000 {
            let pulsa = b.filter(|_| i % 20 == 0);
            s.paso(botones(|x| Some(x) == pulsa));
            if let Some(o) = s.salidas.iter().find(|o| {
                !matches!(
                    o,
                    Salida::Recursos(_)
                        | Salida::Sonido { .. }
                        | Salida::Voz(_)
                        | Salida::FondoTitulo(_)
                        | Salida::Opciones
                )
            }) {
                return o.clone();
            }
        }
        panic!("la shell no pide nada en {}", s.nombre());
    };
    let video = |s: &mut Shell, b| match esperar(s, b) {
        Salida::Video { ruta, .. } => ruta,
        o => panic!("se esperaba un vídeo y llega {o:?} en {}", s.nombre()),
    };
    assert_eq!(video(&mut s, None), r"movie\intro\ea_logo.str");
    s.video_acabado(false);
    assert_eq!(video(&mut s, None), r"movie\intro\dwi.str");
    s.video_acabado(true);
    // Saltado: al título, con «partida nueva» elegida.
    assert_eq!(
        video(&mut s, Some(Boton::Cruz)),
        r"movie\ingame\brief\m1b.str"
    );
    s.video_acabado(false);
    assert_eq!(s.nombre(), "m_brief");
    let Salida::Jugar(l) = esperar(&mut s, Some(Boton::Start)) else {
        panic!("se esperaba jugar");
    };
    assert_eq!(l.id(), "1_1");
    let ganado = game::partida::ResultadoNivel {
        municion: vec![30; 13],
        bajas_arma: vec![5; 13],
        cumplidos: 2,
        objetivos: 2,
        completo: true,
        salud: 0x80_0000,
        estadisticas: sim::estadisticas::Estadisticas {
            disparos: 200,
            aciertos: 120,
            bajas: 30,
            ..Default::default()
        },
    };
    s.volver(Some(ganado.clone()));
    assert_eq!(s.nombre(), "m_pmeval");
    for _ in 0..30 {
        s.paso(botones(|_| false));
    }
    assert!(s.dibujos.len() > 20, "{} dibujos", s.dibujos.len());
    // La cifra suelta de la evaluación (`PmEvalMenu_OnEnter`, pm_eval_menu.c:68-90, no oculta
    // `m_pmeval_dummy_numbers`): es el primer elemento, el elegido (`MenuItem_New`, menu.c), y con el
    // estilo 8 (`MenuItem_DrawStyle8`, menu_draw.c:148-166) se dibuja su opción actual, el «0».
    {
        let p = &s.menus.pantallas[s.actual];
        let e = &p.elementos[0];
        assert_eq!(e.nombre, "m_pmeval_dummy_numbers");
        assert_eq!((e.estilo, p.cursor, e.opcion), (8, 0, 0));
        assert!(!e.oculto);
        let o = &e.opciones[0];
        assert_eq!((o.nombre.as_str(), o.x, o.y), (r"mpmeval\0.tim", 16, 99));
        assert!(
            s.dibujos
                .iter()
                .any(|d| matches!(d, game::shell::dibujo::Pieza::Imagen(d)
                if d.nombre == o.nombre && (d.x, d.y) == (o.x, o.y))),
            "no se dibuja {} en ({}, {})",
            o.nombre,
            o.x,
            o.y
        );
    }
    // Evaluación → fin de misión → continuar (el cursor empieza en «guardar», que hay progreso).
    let mut i = 0;
    while s.nombre() != "m_postmis" {
        s.paso(botones(|b| b == Boton::Cruz && i % 20 == 0));
        i += 1;
        assert!(i < 500);
    }
    for _ in 0..30 {
        s.paso(botones(|_| false));
    }
    s.paso(botones(|b| b == Boton::Derecha));
    s.paso(botones(|_| false));
    let Salida::Jugar(l) = esperar(&mut s, Some(Boton::Start)) else {
        panic!("se esperaba jugar");
    };
    assert_eq!(l.id(), "1_2");
    assert_eq!(s.progreso.dotacion(&l), Some(vec![30; 13]));
    // 30 bajas de las 21 pedidas y la salud entera: excelente.
    assert_eq!(s.progreso.nota(0, 0), 2);
}

/// Las pantallas de condecoraciones, estadísticas y sonido (auditoría M11): las medallas ganadas
/// (`Commend_ShowMedals`), el cursor de las condecoraciones al crear las pantallas, la cifra suelta
/// de la evaluación y las opciones que se aplican en el acto.
#[test]
fn condecoraciones_estadisticas_y_sonido() {
    use game::shell::flujo::{Boton, Salida, Shell, botones};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let menus = game::shell::cargar(&mut disc, 1).expect("montar las pantallas");
    let mut s = Shell::new(menus);
    let quieto = |s: &mut Shell, n: usize| {
        for _ in 0..n {
            s.paso(botones(|_| false));
        }
    };
    let pulsar = |s: &mut Shell, b: Boton| -> Vec<Salida> {
        s.paso(botones(|x| x == b));
        let v = s.salidas.clone();
        s.paso(botones(|_| false));
        v
    };
    let ocultas = |s: &Shell, grupo: &str| -> Vec<usize> {
        let p = &s.menus.pantallas[s.menus.buscar("m_commend").unwrap()];
        let e = &p.elementos[p.elemento(grupo).expect(grupo)];
        (0..11).filter(|&k| e.opciones[k].oculta).collect()
    };

    // Sin medallas, en la página de estadísticas (el cursor empieza en el segundo elemento).
    s.progreso.medallas = 0;
    s.empezar_en("m_commend");
    quieto(&mut s, 40);
    assert_eq!(s.menus.pantallas[s.actual].cursor, 1);
    assert_eq!(ocultas(&s, "m_commend_eval"), (0..11).collect::<Vec<_>>());
    // Con la primera, la séptima (bit 7) y la de honor: bronce y plata, ocultas.
    s.progreso.medallas = 1 | 0x80 | 0x200 | 0x400 | 0x800;
    pulsar(&mut s, Boton::Izquierda);
    assert_eq!(s.menus.pantallas[s.actual].cursor, 0);
    assert_eq!(ocultas(&s, "m_commend_medals"), [1, 2, 3, 4, 5, 7, 8, 9]);
    // Con plata y bronce, sin honor: solo el bronce se oculta.
    s.progreso.medallas = 0x200 | 0x400;
    pulsar(&mut s, Boton::Derecha);
    assert_eq!(s.menus.pantallas[s.actual].cursor, 1);
    assert_eq!(
        ocultas(&s, "m_commend_eval"),
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 10]
    );

    // Al volver de un nivel las pantallas se rehacen: el cursor, otra vez en el segundo elemento.
    let i = s.menus.buscar("m_commend").unwrap();
    s.menus.pantallas[i].cursor = 0;
    s.volver(None);
    assert_eq!(s.menus.pantallas[i].cursor, 1);

    // La evaluación deja ver las cifras (el «0» del estilo 8).
    s.empezar_en("m_eval");
    quieto(&mut s, 5);
    let p = &s.menus.pantallas[s.actual];
    assert!(p.elementos[0].nombre.ends_with("_dummy_numbers"));
    assert!(!p.elementos[0].oculto);

    // En sonido, aceptar en un volumen aplica las opciones; en estéreo, no.
    s.empezar_en("m_audio");
    quieto(&mut s, 40);
    assert_eq!(s.menus.pantallas[s.actual].cursor, 0);
    let aplica = |v: &[Salida]| v.iter().any(|o| matches!(o, Salida::Opciones));
    assert!(aplica(&pulsar(&mut s, Boton::Cruz)));
    pulsar(&mut s, Boton::Derecha);
    pulsar(&mut s, Boton::Derecha);
    assert_eq!(s.menus.pantallas[s.actual].cursor, 2);
    let antes = s.progreso.sonido_mono;
    assert!(!aplica(&pulsar(&mut s, Boton::Cruz)));
    assert_ne!(s.progreso.sonido_mono, antes);
}

/// La pantalla de trucos (`m_secret`, `secret_menu.c`): solo se ven los conseguidos, con su casilla según los
/// encendidos; aceptar cambia la casilla, enciende o apaga el truco y suena (el de las texturas, con su sí y su no);
/// triángulo vuelve a opciones, donde su entrada (`m_option_i_secret_code`) se puede elegir.
#[test]
fn la_pantalla_de_trucos() {
    use game::shell::flujo::{Boton, Salida, Shell, botones};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let menus = game::shell::cargar(&mut disc, 1).expect("montar las pantallas");
    let mut s = Shell::new(menus);
    let quieto = |s: &mut Shell, n: usize| {
        for _ in 0..n {
            s.paso(botones(|_| false));
        }
    };
    let pulsar = |s: &mut Shell, b: Boton| -> Vec<u16> {
        s.paso(botones(|x| x == b));
        let v = s
            .salidas
            .iter()
            .filter_map(|o| match o {
                Salida::Sonido { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        s.paso(botones(|_| false));
        v
    };
    use sim::grabacion::truco;
    s.progreso.trucos = truco::TAF | truco::REBOTE | truco::INVENCIBLE;
    s.progreso.trucos_activos = truco::INVENCIBLE;
    s.empezar_en("m_secret");
    quieto(&mut s, 40);
    let secreto = s.menus.buscar("m_secret").unwrap();
    assert_eq!(s.actual, secreto);
    let p = &s.menus.pantallas[secreto];
    assert_eq!(p.elementos.len(), 8);
    let vistos: Vec<usize> = (0..8).filter(|&k| !p.elementos[k].oculto).collect();
    assert_eq!(vistos, [1, 5, 7]);
    assert!((0..8).all(|k| p.elementos[k].deshabilitado == !vistos.contains(&k)));
    assert_eq!(p.cursor, 1);
    assert_eq!((p.elementos[1].opcion, p.elementos[7].opcion), (0, 1));
    // Las texturas: su propio sonido de sí y de no.
    assert_eq!(pulsar(&mut s, Boton::Cruz), [0x12]);
    assert_eq!(s.progreso.trucos_activos, truco::TAF | truco::INVENCIBLE);
    assert_eq!(pulsar(&mut s, Boton::Start), [0x13]);
    assert_eq!(s.progreso.trucos_activos, truco::INVENCIBLE);
    // Abajo salta a la siguiente fila abierta; el rebote suena con el de cambiar.
    assert_eq!(pulsar(&mut s, Boton::Abajo), [5]);
    assert_eq!(s.menus.pantallas[secreto].cursor, 5);
    assert_eq!(pulsar(&mut s, Boton::Cruz), [0xD]);
    assert_eq!(s.progreso.trucos_activos, truco::REBOTE | truco::INVENCIBLE);
    assert_eq!(pulsar(&mut s, Boton::Arriba), [5]);
    assert_eq!(s.menus.pantallas[secreto].cursor, 1);
    // Triángulo: a opciones (el enlace de la fila), con la entrada de los trucos elegible.
    assert_eq!(pulsar(&mut s, Boton::Triangulo), [7]);
    quieto(&mut s, 60);
    let opciones = s.menus.buscar("m_option").unwrap();
    assert_eq!(s.actual, opciones);
    let p = &s.menus.pantallas[opciones];
    assert_eq!(p.elementos[1].nombre, "m_option_i_secret_code");
    assert!(!p.elementos[1].deshabilitado && !p.elementos[1].oculto);
    // Sin ningún truco conseguido no se ve ninguna fila.
    s.progreso.trucos = 0;
    s.empezar_en("m_secret");
    quieto(&mut s, 40);
    assert!(
        s.menus.pantallas[secreto]
            .elementos
            .iter()
            .all(|e| e.oculto)
    );
}

/// Los 24 niveles traen el modelo cuyo banco usa el truco de la alarma (`Alarm_Create`, prop.c:733:
/// `ObjDef_Find(0xB8534EAA)`), así que el original nunca lee fuera de la tabla de modelos.
#[test]
fn el_modelo_del_truco_de_la_alarma_esta_en_todos_los_niveles() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    for id in game::campana::niveles() {
        let nivel = game::nivel::cargar(&mut disc, &id).expect("cargar el nivel");
        let esc = escenario::escenario(&nivel);
        assert!(
            (3..=5).contains(&esc.banco_alarma_truco),
            "{id}: {}",
            esc.banco_alarma_truco
        );
    }
}

/// Las puertas de 1_1 (`TYPE_SOLID_PROP`) giran con su programa (`AnimCmd_AddRot`) al pedírselo, y
/// su caja de choque gira con ellas.
#[test]
fn las_puertas_de_1_1_se_abren() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    m.paso(&esc, &[Comando::default()]);
    let def = esc
        .objetos
        .iter()
        .position(|d| d.tipo == 0x1776)
        .expect("una puerta") as u16;
    let h = m.add_objeto(&esc, def).expect("crear la puerta");
    let k = m.objetos.iter().position(|o| o.entidad == h).unwrap();
    let antes = m.entidades.get(h).unwrap().rot[1];
    for _ in 0..4 {
        m.objetos[k].anim.as_mut().unwrap().guion |= 1;
        m.paso(&esc, &[Comando::default()]);
    }
    for _ in 0..60 {
        m.paso(&esc, &[Comando::default()]);
    }
    let despues = m.entidades.get(h).unwrap().rot[1];
    let giro = (despues.unidades() - antes.unidades()).rem_euclid(4096);
    eprintln!("giro {giro}");
    assert!(
        (900..=3196).contains(&giro),
        "la puerta no se ha abierto: {giro}"
    );
}

/// Los cristales de la misión 1: al darles (mensaje 1), su guion (el 84) avanza la textura animada
/// de su variable 29 (`TexAnim_Step`), que se queda rota en el último fotograma.
#[test]
fn los_cristales_se_rompen() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_2").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_2".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    let defs: Vec<u16> = (0..esc.objetos.len() as u16)
        .filter(|&k| {
            let e = usize::from(esc.objetos[usize::from(k)].entidad);
            esc.guion.entidades[e].guion_objeto == 84
        })
        .collect();
    assert!(!defs.is_empty(), "sin cristales");
    let mut hs = Vec::new();
    for &d in &defs {
        let h = match m.guiones.objetos[usize::from(esc.objetos[usize::from(d)].entidad)] {
            Some(h) => h,
            None => m.add_objeto(&esc, d).expect("crear el cristal"),
        };
        m.mensaje_directo(&esc, Some(h), None, 1);
        hs.push(h);
    }
    let rotas = m.guiones.texturas.iter().filter(|t| t[0] == 1).count();
    assert!(rotas > 0, "{:?}", m.guiones.texturas);
    // Una segunda vez no la cambia: se queda en el último.
    let antes = m.guiones.texturas.clone();
    m.mensaje_directo(&esc, Some(hs[0]), None, 1);
    assert_eq!(m.guiones.texturas, antes);
}

/// Los puntos de la escena (coberturas) los ocupa un soldado cada vez: la orden 53 los marca
/// (`POINT_USER`) y `Ai_FindScenePoint` se salta los ocupados. En el piloto de 1_2 se ocupan, y nunca
/// dos soldados vivos se quedan en el mismo.
#[test]
fn un_soldado_por_cobertura() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let carpeta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones");
    let g = Grabacion::from_bytes(&std::fs::read(carpeta.join("piloto_1_2.opgrab")).unwrap())
        .expect("leer");
    let nivel = game::nivel::cargar(&mut disc, &g.arranque.nivel).expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let mut m = partida::crear(&nivel, &g.arranque);
    let mut ocupados = 0;
    for c in &g.comandos {
        m.paso(&esc, c);
        let en_punto: Vec<i32> = m
            .enemigos
            .iter()
            .filter(|e| !e.muerto() && e.anim.flags2 & sim::enemigo::obj2::EN_PUNTO != 0)
            .map(|e| e.c.ia.ocupado)
            .collect();
        for (i, k) in en_punto.iter().enumerate() {
            assert!(
                !en_punto[i + 1..].contains(k),
                "paso {}: {en_punto:?}",
                m.paso
            );
        }
        ocupados = ocupados.max(m.puntos.iter().filter(|p| p.usuario != 0).count());
    }
    assert!(ocupados > 0, "nadie ocupa un punto");
}

/// La cámara de la muerte (`Player_Die`, `MODEL_CAMERA`): al morir, el ojo sale de la animación de
/// muerte de la cámara, baja hacia el suelo y, al acabar la animación, empieza el fundido y luego la
/// vida nueva. El arma hace su animación de muerte (`PANIM_DEATH`) y se ve hasta que acaba.
#[test]
fn la_camara_de_la_muerte() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    assert!(esc.camara.is_some(), "sin MODEL_CAMERA");
    for causa in [0, sim::enemigo::tipo::EXPLOSION] {
        let a = Arranque {
            nivel: "1_1".into(),
            semilla: 3,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: Default::default(),
        };
        let mut m = partida::crear(&nivel, &a);
        for _ in 0..5 {
            m.paso(&esc, &[Comando::default()]);
        }
        let pie = m.entidad_jugador(0).unwrap().pos.y.entero();
        m.jugadores[0].causa = causa;
        m.jugadores[0].herir(i32::MAX);
        let mut ojos = Vec::new();
        let mut pasos = 0;
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.jugadores[0].armas.anim.programa(0), Some(0xF), "{causa}");
        assert!(!m.jugadores[0].arma_caida, "{causa}");
        // En el paso de `Player_Die` la cámara ya actualizó en primera persona; en el siguiente pone la vista con
        // la matriz que le quedó de antes: sin girar en la primera muerte, en el ojo en primera persona.
        let c = m.jugadores[0].camara.as_ref().expect("la cámara");
        assert!(!c.animada, "{causa}");
        let previa = c.matriz_previa.expect("la matriz previa");
        assert_eq!(previa.0, sim::gte::rot_yxz([0; 3]), "{causa}");
        m.paso(&esc, &[Comando::default()]);
        let c = m.jugadores[0].camara.as_ref().expect("la cámara");
        assert!(c.animada && c.matriz_previa.is_none(), "{causa}");
        assert_eq!(c.vista_ojo[0], previa.1[0], "{causa}");
        while !partida::toca_vida_nueva(&m) {
            m.paso(&esc, &[Comando::default()]);
            pasos += 1;
            assert!(pasos < 1000, "{causa}: sin vida nueva");
            if let Some(c) = &m.jugadores[0].camara
                && m.jugadores[0].fundido == 0
            {
                ojos.push(c.vista_ojo[1]);
            }
        }
        let c = m.jugadores[0].camara.as_ref().expect("la cámara");
        assert!(c.acabada(), "{causa}: la animación no acabó");
        assert!(
            m.jugadores[0].arma_caida,
            "{causa}: el arma sigue a la vista"
        );
        // La vida nueva llega antes que la reaparición por su cuenta de varios jugadores.
        assert!(m.jugadores[0].muerte > 1, "{causa}");
        // El ojo empieza a la altura del jugador y acaba cerca del suelo de la cámara (como poco, a
        // 0x55).
        let (primero, ultimo) = (ojos[0], *ojos.last().unwrap());
        assert!(primero < pie - 150, "{causa}: {primero} {pie}");
        let suelo = c.suelo_y >> 16;
        assert!(
            ultimo > primero && ultimo <= suelo - 0x55,
            "{causa}: suelo {suelo}, {ojos:?}"
        );
        // La vida nueva no vuelve a crear la cámara (`Camera_Create`, que gasta azar): sigue con su animación, y en la muerte
        // siguiente pone la vista con el giro que le quedó.
        let (anim, giro, posada) = (c.anim.clone(), c.rot, c.posada);
        assert!(posada.is_some(), "{causa}");
        let mut m = partida::vida_nueva(&nivel, &esc, &a, &m);
        m.paso(&esc, &[Comando::default()]);
        let j = &m.jugadores[0];
        assert_eq!(j.camara_lista.as_deref(), Some(&anim), "{causa}");
        assert_eq!(j.rot_camara, giro, "{causa}");
        // Y la pose que posó, de la que saca las metas de su primer paso (`Camera_FromAnim`, con la del último dibujo).
        assert_eq!(j.pose_camara, posada, "{causa}");
        m.jugadores[0].herir(i32::MAX);
        m.paso(&esc, &[Comando::default()]);
        let c = m.jugadores[0].camara.as_ref().expect("la cámara");
        assert_eq!(
            c.matriz_previa.map(|p| p.0),
            Some(sim::gte::rot_yxz(giro.map(|r| r >> 16))),
            "{causa}"
        );
    }
}

/// Un soldado bajo la mira, a 0x4B0 o más, frena el giro (`Player_UpdateAim`: `PL_ON_ENEMY`); más
/// cerca, no; mirando de lado, tampoco (de espaldas, sí: la recta también cuenta detrás del ojo).
/// Mientras saca el arma (`PL_ANIM_NO_AIM`) no se mira.
#[test]
fn la_mira_frena_sobre_un_soldado() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut vistas = Vec::new();
    for (distancia, de_lado) in [(1500, false), (600, false), (1500, true)] {
        let mut m = partida::crear(&nivel, &a);
        m.add_enemigo(&esc, 0);
        m.paso(&esc, &[Comando::default()]);
        assert!(m.jugadores[0].sin_mira);
        m.enemigos.truncate(1);
        for _ in 0..60 {
            m.paso(&esc, &[Comando::default()]);
        }
        assert!(!m.jugadores[0].sin_mira);
        let objetivo = m.enemigos[0].c.pos;
        let j = m.jugadores[0].entidad;
        let e = m.entidades.get_mut(j).unwrap();
        e.pos = Vec3Fx::new(
            objetivo.x,
            objetivo.y,
            sim::fijo::Fx(objetivo.z.0 - (distancia << 16)),
        );
        m.jugadores[0].pos_segura = e.pos;
        let mut marca = 0;
        for _ in 0..3 {
            let p = m.entidades.get(j).unwrap().pos;
            let o = m.enemigos[0].c.pos;
            let centro = i32::from(m.enemigos[0].centro()[1]);
            let ojo = (p.y.0 >> 16) + m.jugadores[0].ojo;
            let (dx, dz) = ((o.x.0 - p.x.0) >> 16, (o.z.0 - p.z.0) >> 16);
            let d = isqrt((dx * dx + dz * dz) as u64) as i32;
            let mut g = sim::trig::ratan2(dx, dz);
            if de_lado {
                g += 1024;
            }
            m.entidades.get_mut(j).unwrap().rot[1] = sim::fijo::Angulo::de_unidades(g);
            m.jugadores[0].cabeceo =
                sim::fijo::Angulo::de_unidades(sim::trig::ratan2(ojo - centro, d));
            m.paso(&esc, &[Comando::default()]);
            marca = m.jugadores[0].sobre_enemigo;
        }
        vistas.push(marca);
    }
    assert_eq!(vistas, [sim::jugador::bajo_mira::ENEMIGO, 0, 0]);
}

/// En 1_1 la granada del jugador sale de la mano (`throwPoint` del modelo de la granada), no del ojo.
#[test]
fn la_granada_sale_de_la_mano() {
    use sim::armas::tipo;
    use sim::proyectil::Clase;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let r = esc
        .armas
        .iter()
        .position(|d| d.tipo == tipo::GRANADA)
        .expect("la granada");
    assert!(
        esc.armas[r].boca.iter().flatten().any(|p| *p != [0; 3]),
        "sin mano"
    );
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    m.paso(&esc, &[Comando::default()]);
    m.jugadores[0].armas.municion[r] = 2;
    let c = Comando {
        acciones: accion::ENFUNDAR,
        ..Comando::default()
    };
    m.paso(&esc, &[c]);
    for _ in 0..40 {
        m.paso(&esc, &[Comando::default()]);
    }
    assert_eq!(usize::from(m.jugadores[0].armas.ranura), r);
    let mut salida = None;
    for t in 0..120 {
        let c = Comando {
            acciones: if t < 15 { accion::DISPARAR } else { 0 },
            ..Comando::default()
        };
        let j = &m.jugadores[0];
        let e = m.entidades.get(j.entidad).expect("su entidad");
        let ojo = [e.pos.x.0 >> 16, (e.pos.y.0 >> 16) + j.ojo, e.pos.z.0 >> 16];
        m.paso(&esc, &[c]);
        // En el paso en que nace no se mueve (es el último de la lista): `pos` es la mano.
        if let Some(p) = m.proyectiles.iter().find(|p| p.clase == Clase::Granada) {
            salida = Some((ojo, p.pos));
            break;
        }
    }
    let (ojo, p) = salida.expect("no ha salido la granada");
    let d: Vec<i32> = (0..3)
        .map(|k| [p.x.0, p.y.0, p.z.0][k] / 65536 - ojo[k])
        .collect();
    // La mano del modelo está a unas 336 por delante del ojo y 65 por debajo (el modelo se ve
    // proyectado a 0x85, no a 0x190).
    let largo = d.iter().map(|c| c * c).sum::<i32>();
    assert!((300 * 300..380 * 380).contains(&largo), "{d:?}");
    assert!((40..90).contains(&d[1]), "{d:?}");
}

/// En 1_1 la bala de la pistola sale de la boca del arma cuando la mira queda lejos, no del ojo
/// (`Player_UpdateAim`: `aimFrom`), así que su trazadora no es un punto en el centro de la pantalla.
#[test]
fn la_bala_sale_de_la_boca() {
    use sim::proyectil::{Clase, Tirador};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: sim::OpcionesPartida {
            trucos: sim::grabacion::truco::MUNICION,
            ..Default::default()
        },
    };
    let mut m = partida::crear(&nivel, &a);
    for _ in 0..30 {
        m.paso(&esc, &[Comando::default()]);
    }
    let mut lejos = 0;
    for _ in 0..16 {
        m.paso(
            &esc,
            &[Comando {
                guinada: 0x100,
                ..Comando::default()
            }],
        );
        for _ in 0..20 {
            m.paso(&esc, &[Comando::default()]);
        }
        m.proyectiles.clear();
        let j = &m.jugadores[0];
        let e = m.entidades.get(j.entidad).expect("su entidad");
        let ojo = [e.pos.x.0 >> 16, (e.pos.y.0 >> 16) + j.ojo, e.pos.z.0 >> 16];
        let c = Comando {
            acciones: accion::DISPARAR,
            ..Comando::default()
        };
        m.paso(&esc, &[c]);
        let Some(p) = m
            .proyectiles
            .iter()
            .find(|p| p.tirador == Tirador::Jugador(0) && p.clase != Clase::Granada)
        else {
            continue;
        };
        let d: Vec<i32> = (0..3)
            .map(|k| [p.previo.x.0, p.previo.y.0, p.previo.z.0][k] / 65536 - ojo[k])
            .collect();
        lejos = lejos.max(d.iter().map(|c| c * c).sum::<i32>());
    }
    assert!(lejos > 20 * 20, "la bala sale del ojo ({lejos})");
}

/// El objeto giratorio de 1_1 (tipo 0x1771, `AnimSpinProp_Update`) corre su programa en el modo que le
/// da el `var5` de su entidad (en 1_1, el 1, que no gira); en el modo 2 gira con sus variables 3 a 5.
#[test]
fn el_objeto_giratorio_de_1_1() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let gira = |o: &&sim::objetos::Objeto| esc.objetos[usize::from(o.def)].gira;
    let vars = |m: &sim::Mundo| {
        m.objetos
            .iter()
            .find(gira)
            .and_then(|o| o.anim.as_ref())
            .map(|a| a.vars[..6].to_vec())
    };
    let giro = |m: &sim::Mundo| {
        m.objetos
            .iter()
            .find(gira)
            .and_then(|o| m.entidades.get(o.entidad))
            .map(|e| e.rot.map(|r| r.0))
    };
    let mut m = partida::crear(&nivel, &a);
    m.paso(&esc, &[Comando::default()]);
    let v = vars(&m).expect("no se ha creado");
    assert_eq!(v[1], 1, "{v:?}");
    let antes = giro(&m);
    for _ in 0..20 {
        m.paso(&esc, &[Comando::default()]);
    }
    assert!(
        vars(&m).expect("se ha borrado")[2] > v[2],
        "su programa no corre"
    );
    assert_eq!(giro(&m), antes);
    // En el modo 2, gira.
    let mut m = partida::crear(&nivel, &a);
    if let Some(o) = m
        .objetos
        .iter_mut()
        .find(|o| esc.objetos[usize::from(o.def)].gira)
    {
        o.anim.as_mut().expect("su programa").vars[1] = 2;
    }
    let antes = giro(&m);
    for _ in 0..150 {
        m.paso(&esc, &[Comando::default()]);
    }
    assert_ne!(giro(&m), antes);
}

/// En 1_1 el jugador se pone a una ametralladora fija desde detrás con la acción: la cámara baja a
/// su altura, gira con el mando sin pasar de sus límites, dispara balas suyas cada tres pasos y con la
/// acción se baja donde estaba.
#[test]
fn la_ametralladora_fija_de_1_1() {
    use sim::arma_fija::gvar;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    let def = esc
        .objetos
        .iter()
        .position(|d| d.arma_fija.is_some())
        .expect("1_1 tiene ametralladoras fijas") as u16;
    let h = match m.objetos.iter().find(|o| o.def == def) {
        Some(o) => o.entidad,
        None => m.add_objeto(&esc, def).expect("crear el arma"),
    };
    let d = &esc.objetos[usize::from(def)];
    let home = i32::from(d.rot[1]);
    // El jugador, 150 detrás del arma, cae al suelo mientras el arma enciende su pieza (15 pasos).
    let (s, c) = (sim::trig::rsin(home) as i64, sim::trig::rcos(home) as i64);
    let g = m.entidades.get(h).unwrap().pos;
    let detras = Vec3Fx::new(
        sim::fijo::Fx(g.x.0 - ((s * 150 / 4096) << 16) as i32),
        g.y,
        sim::fijo::Fx(g.z.0 - ((c * 150 / 4096) << 16) as i32),
    );
    let yo = m.jugadores[0].entidad;
    m.entidades.get_mut(yo).unwrap().pos = detras;
    m.entidades.get_mut(yo).unwrap().rot[1] = sim::fijo::Angulo::de_unidades(home);
    for _ in 0..30 {
        m.paso(&esc, &[Comando::default()]);
    }
    let antes = m.entidades.get(yo).unwrap().pos;
    let usar = Comando {
        acciones: accion::USAR,
        ..Default::default()
    };
    m.paso(&esc, &[usar]);
    let mt = m.jugadores[0].montado.expect("se sube");
    assert_eq!(mt.arma, Some(h));
    assert_eq!(mt.guardada, antes);
    m.paso(&esc, &[Comando::default()]);
    let vars = |m: &sim::Mundo| {
        m.objetos
            .iter()
            .find(|o| o.entidad == h)
            .and_then(|o| o.anim.as_ref())
            .map(|a| a.vars.clone())
            .unwrap()
    };
    assert_eq!(vars(&m)[gvar::LLEVADA], 1, "la lleva");
    let j = &m.jugadores[0];
    let base = (g.y.0 >> 16) - ((j.suelo_y.0 >> 16) + 0x5F);
    assert_eq!(j.ojo, base, "la cámara a su altura");
    assert_eq!(j.mira_montado(), Some(0));
    // Detrás del arma y mirando hacia donde mira.
    let p = m.entidades.get(yo).unwrap().pos;
    let dist = isqrt(
        ((i64::from(p.x.0 - g.x.0) >> 16).pow(2) + (i64::from(p.z.0 - g.z.0) >> 16).pow(2)) as u64,
    );
    assert!((140..=160).contains(&dist), "{dist}");
    // Girando a la derecha no pasa de 0x294 de su rumbo.
    let girar = Comando {
        girar: 127,
        ..Default::default()
    };
    for _ in 0..90 {
        m.paso(&esc, &[girar]);
    }
    let rumbo = m.entidades.get(h).unwrap().rot[1].unidades();
    let dif = (rumbo - home).rem_euclid(4096);
    assert_eq!(dif, 0x294, "rumbo {rumbo}, entidad {home}");
    assert_eq!(
        m.entidades.get(yo).unwrap().rot[1].unidades(),
        rumbo.rem_euclid(4096),
        "el jugador mira con ella"
    );
    // Mirando arriba, el arma cabecea hacia arriba.
    let arriba = Comando {
        mirar: 127,
        ..Default::default()
    };
    for _ in 0..30 {
        m.paso(&esc, &[arriba]);
    }
    assert!(m.entidades.get(h).unwrap().rot[0].0 > 0, "cabecea");
    assert!(m.jugadores[0].mira_montado().unwrap() > 0);
    // Disparando: una bala suya cada tres pasos, que no cuenta como arma del jugador.
    let disparos = m.estadisticas.disparos;
    let fuego = Comando {
        acciones: accion::DISPARAR,
        ..Default::default()
    };
    let mut balas = 0;
    for _ in 0..30 {
        m.paso(&esc, &[fuego]);
        if vars(&m)[gvar::ESPERA] == 2 {
            balas += 1;
            assert!(
                m.proyectiles
                    .iter()
                    .any(|p| p.arma == sim::proyectil::ARMA_FIJA),
                "sin bala"
            );
        }
    }
    assert_eq!(balas, 10);
    assert_eq!(m.estadisticas.disparos, disparos + 10);
    assert_eq!(m.jugadores[0].armas.cargador, {
        let mut n = partida::crear(&nivel, &a);
        n.paso(&esc, &[Comando::default()]);
        n.jugadores[0].armas.cargador.clone()
    });
    // Con la acción se baja donde estaba y vuelve a andar.
    m.paso(&esc, &[Comando::default()]);
    m.paso(&esc, &[usar]);
    assert_eq!(m.entidades.get(yo).unwrap().pos, antes);
    m.paso(&esc, &[Comando::default()]);
    assert!(m.jugadores[0].montado.is_none());
    assert_eq!(m.jugadores[0].ojo, sim::jugador::OJO);
    assert_eq!(vars(&m)[gvar::LLEVADA], 0, "la suelta");
    let andar = Comando {
        andar: -127,
        ..Default::default()
    };
    for _ in 0..10 {
        m.paso(&esc, &[andar]);
    }
    assert_ne!(m.entidades.get(yo).unwrap().pos, antes, "vuelve a andar");
}

/// El V2 de 9_4 en vuelo, a través de `Mundo::paso` (`V2_Update`, v2.c:353-370, y su `Obj_Move`,
/// objects.c:1595-1622): con la variable de vuelo puesta y lejos del suelo, cada paso gira la guiñada
/// 0xC8, pone el cabeceo y el alabeo de partida más `rcos`/`rsin` de la fase `<< 10`, avanza la fase
/// y se mueve 300 en sus ejes.
#[test]
fn el_v2_de_9_4_vuela_en_el_mundo() {
    use sim::v2::var;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "9_4").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "9_4".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    let def = esc
        .objetos
        .iter()
        .position(|d| d.v2.is_some())
        .expect("9_4 tiene el V2") as u16;
    let h = match m.objetos.iter().find(|o| o.def == def) {
        Some(o) => o.entidad,
        None => m.add_objeto(&esc, def).expect("crear el V2"),
    };
    // En alto (lejos del suelo, sin `ST_BUMPED`) y en vuelo, como lo deja `V2_StartDive`.
    let e = m.entidades.get_mut(h).unwrap();
    e.pos.y.0 -= 15000 << 16;
    let (gx, gz) = (e.rot[0].0, e.rot[2].0);
    let o = m.objetos.iter_mut().find(|o| o.entidad == h).unwrap();
    let an = o.anim.as_mut().expect("el V2 tiene programa");
    an.poner_var(var::VUELA, 1);
    an.poner_var(var::BAMBOLEO, 0);
    an.poner_var(var::GIRO_X, gx);
    an.poner_var(var::GIRO_Z, gz);
    for fase in 0..3 {
        let antes = m.entidades.get(h).unwrap();
        let (antes_rot, antes_pos) = (antes.rot, antes.pos);
        m.paso(&esc, &[Comando::default()]);
        let e = m.entidades.get(h).unwrap();
        let ang = fase << 8;
        assert_eq!(
            e.rot.map(|r| r.0),
            [
                gx.wrapping_add(sim::trig::rcos(ang) << 10),
                antes_rot[1].0.wrapping_add(sim::v2::GIRO_Y),
                gz.wrapping_add(sim::trig::rsin(ang) << 10),
            ],
            "paso {fase}"
        );
        let vars = &m.objetos.iter().find(|o| o.entidad == h).unwrap();
        assert_eq!(
            vars.anim.as_ref().unwrap().vars[var::BAMBOLEO as usize],
            fase + 1
        );
        let d = [
            i64::from((e.pos.x.0 - antes_pos.x.0) >> 16),
            i64::from((e.pos.y.0 - antes_pos.y.0) >> 16),
            i64::from((e.pos.z.0 - antes_pos.z.0) >> 16),
        ];
        let l = isqrt(d.iter().map(|v| (v * v) as u64).sum());
        assert!((298..=302).contains(&l), "paso {fase}: {d:?}");
    }
}

/// Los soldados de 1_1 buscan la ametralladora fija más cercana (`QRY_OBJECT` del tipo 0x1772 en su
/// programa 122, al que llama el 126 con la orden 0x38) y le piden que pase a su programa 2
/// (`AnimCmd_RequestTo` con 0x200, anim_cmd.c:1642-1649): el disparador del programa 1 del arma salta
/// con esa petición (`Obj_CheckAnimTriggers` en `FixedGun_Update`, prop.c:245). Antes el arma no estaba
/// entre lo que ven los soldados, la búsqueda daba 0 y el arma se quedaba en el 1.
#[test]
fn los_soldados_piden_a_la_ametralladora_fija() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    let def = esc
        .objetos
        .iter()
        .position(|d| d.arma_fija.is_some())
        .expect("1_1 tiene ametralladoras fijas") as u16;
    let h = m.add_objeto(&esc, def).expect("crear el arma");
    let programa = |m: &sim::Mundo| {
        m.objetos
            .iter()
            .find(|o| o.entidad == h)
            .and_then(|o| o.anim.as_ref())
            .and_then(|a| a.programa(0))
    };
    assert_eq!(programa(&m), Some(1));
    // Un soldado de 1_1 a 60 del arma, con su programa 126.
    const SOLDADO: u32 = 0xE38A_5F80;
    let sd = esc
        .soldados
        .iter()
        .position(|d| d.modelo == SOLDADO)
        .expect("el soldado está en 1_1") as u16;
    let s = m.add_enemigo(&esc, sd).expect("crear el soldado");
    let g = m.entidades.get(h).unwrap().pos;
    let actor = esc.actor(SOLDADO).unwrap();
    let en = m.enemigos.iter_mut().find(|e| e.entidad == s).unwrap();
    en.c.pos = Vec3Fx::new(sim::fijo::Fx(g.x.0 + (60 << 16)), g.y, g.z);
    assert!(en.anim.poner(&actor.anim, 126, true, 0));
    m.paso(&esc, &[Comando::default()]);
    assert_eq!(
        programa(&m),
        Some(2),
        "el arma atiende la petición del soldado"
    );
}

/// Tocar la ametralladora fija la deja de causa (`Player_OnDamage`, `TYPE_FIXED_GUN`), pero el muerto ya no la
/// toca: `Player_Die` le quita `onDamage` (`player.c:221`). En el port, `montar` solo mira a los jugadores de
/// `Mundo::objetivos`, que deja fuera a los muertos.
#[test]
fn el_muerto_no_toca_la_ametralladora_fija() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    let def = esc
        .objetos
        .iter()
        .position(|d| d.arma_fija.is_some())
        .expect("1_1 tiene ametralladoras fijas") as u16;
    let h = match m.objetos.iter().find(|o| o.def == def) {
        Some(o) => o.entidad,
        None => m.add_objeto(&esc, def).expect("crear el arma"),
    };
    let home = i32::from(esc.objetos[usize::from(def)].rot[1]);
    let (s, c) = (sim::trig::rsin(home) as i64, sim::trig::rcos(home) as i64);
    let g = m.entidades.get(h).unwrap().pos;
    let detras = Vec3Fx::new(
        sim::fijo::Fx(g.x.0 - ((s * 150 / 4096) << 16) as i32),
        g.y,
        sim::fijo::Fx(g.z.0 - ((c * 150 / 4096) << 16) as i32),
    );
    let yo = m.jugadores[0].entidad;
    m.entidades.get_mut(yo).unwrap().pos = detras;
    for _ in 0..30 {
        m.paso(&esc, &[Comando::default()]);
    }
    assert_eq!(m.jugadores[0].causa, sim::arma_fija::TIPO, "vivo, la toca");
    // Muere (el golpe, al final de este paso); en los pasos siguientes sigue junto al arma.
    m.jugadores[0].causa = 49;
    assert!(m.jugadores[0].herir(i32::MAX));
    for k in 0..10 {
        m.paso(&esc, &[Comando::default()]);
        assert!(m.jugadores[0].muerte > 1);
        assert_eq!(m.jugadores[0].causa, 49, "muerto, la toca en el paso {k}");
    }
}

/// El culatazo de 1_1: las armas de la misión 1 golpean con su pieza 0, colgada de una articulación
/// y en la zona 0x1. Sin balas, con un soldado delante a 150 y apuntándole al pecho, el disparo
/// arranca el programa del culatazo (orden 12: la pieza pasa a `PART_HIT5`), que cuenta golpes y
/// le quita salud (`Obj_DefaultOnDamage`).
#[test]
fn el_culatazo_quita_salud() {
    use sim::fijo::{Angulo, Fx};
    use sim::proyectil::Quien;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    for d in &esc.armas {
        let p = &d.partes[0];
        assert_eq!(p.zonas & 1, 1, "arma {}", d.tipo);
        assert!(!matches!(p.junta, 0xFFFE | 0xFFFF), "arma {}", d.tipo);
        assert!(!d.centros.is_empty(), "arma {}", d.tipo);
    }
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    m.add_enemigo(&esc, 0);
    m.paso(&esc, &[Comando::default()]);
    m.enemigos.truncate(1);
    let h = m.enemigos[0].entidad;
    let r = usize::from(m.jugadores[0].armas.ranura);
    m.jugadores[0].armas.municion[r] = 0;
    m.jugadores[0].armas.cargador[r] = 0;
    assert_eq!(
        m.jugadores[0].armas.piezas[0].dano,
        sim::armas::DANO_CULATAZO
    );
    let j = m.jugadores[0].entidad;
    let vida = m.enemigos[0].c.vida;
    let mut pulsar = false;
    for _ in 0..400 {
        if m.enemigos[0].c.vida < vida || m.enemigos[0].muerto() {
            break;
        }
        // Delante de él, a 150, y al pecho.
        let o = m.enemigos[0].c.pos;
        let e = m.entidades.get_mut(j).unwrap();
        e.pos = Vec3Fx::new(o.x, o.y, Fx(o.z.0 - (150 << 16)));
        m.jugadores[0].pos_segura = e.pos;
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
        pulsar = !pulsar;
        let c = Comando {
            acciones: if pulsar { accion::DISPARAR } else { 0 },
            ..Comando::default()
        };
        m.paso(&esc, &[c]);
    }
    assert!(m.estadisticas.golpes > 0, "sin golpes");
    assert!(
        m.enemigos[0].c.vida < vida || m.enemigos[0].muerto(),
        "vida {} de {vida}",
        m.enemigos[0].c.vida
    );
    // Sin balas no hay disparos ni aciertos.
    assert_eq!(m.estadisticas.aciertos, 0);
}

/// La máscara de la mira telescópica (`Player_Init`: `ObjDef_Find(0x3C8662)`): los niveles con el
/// rifle de francotirador traen su modelo, de triángulos de color por vértice.
#[test]
fn la_mascara_de_la_mira() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let mut con_rifle = 0;
    for id in game::campana::niveles() {
        let nivel = game::nivel::cargar(&mut disc, &id).expect("cargar el nivel");
        let esc = escenario::escenario(&nivel);
        if !esc
            .armas
            .iter()
            .any(|d| d.tipo == sim::armas::tipo::FRANCOTIRADOR)
        {
            continue;
        }
        con_rifle += 1;
        let def = nivel.bsd.obj_def(0x3C_8662).expect(&id);
        let tris = def.tris_colored.as_ref().expect(&id);
        assert!(!tris.is_empty(), "{id}");
        assert!(
            tris.iter()
                .flatten()
                .all(|&i| usize::from(i) < def.verts.len() && usize::from(i) < def.colors.len()),
            "{id}"
        );
    }
    assert!(con_rifle > 0);
}

/// Los arreglos de la shell de la auditoría M12: el marco de los vídeos (`Movie_DrawBorder`), el fondo
/// sonoro del título y la espera de su voz, la pregunta de partida nueva, el guardado que falla y el
/// triángulo del fin de misión.
#[test]
fn arreglos_de_la_shell_m12() {
    use game::shell::flujo::{Boton, Salida, Shell, botones};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let menus = game::shell::cargar(&mut disc, 1).expect("montar las pantallas");
    let nueva = || Shell::new(menus.clone());
    let quieto = |s: &mut Shell, n: usize| {
        for _ in 0..n {
            s.paso(botones(|_| false));
        }
    };
    let pulsar = |s: &mut Shell, b: Boton| -> Vec<Salida> {
        s.paso(botones(|x| x == b));
        let v = s.salidas.clone();
        s.paso(botones(|_| false));
        v
    };

    // El marco: solo los vídeos de informe y los dos de medalla.
    for (pantalla, con) in [
        ("m_movie_b1", true),
        ("m_movie_b8", true),
        ("m_movie_moh_medal", true),
        ("m_movie_mov_medal", true),
        ("m_movie_credit", false),
        ("m_movie_g1", false),
    ] {
        let mut s = nueva();
        s.empezar_en(pantalla);
        s.paso(botones(|_| false));
        let marco = s.salidas.iter().find_map(|o| match o {
            Salida::Video { marco, .. } => Some(*marco),
            _ => None,
        });
        assert_eq!(marco, Some(con), "{pantalla}");
    }
    // Sus cuatro trozos tapan el vídeo y el hueco lo deja ver.
    let marco = game::shell::Marco::leer(&mut disc).expect("leer el marco");
    let (w, h) = game::shell::VIDEO;
    let mut img = vec![7u8; w * h * 4];
    marco.poner(&mut img);
    let px = |x: usize, y: usize| &img[(y * w + x) * 4..(y * w + x) * 4 + 4];
    assert_eq!(px(160, 120), [7; 4]);
    for &(x, y, tw, th) in &game::shell::TROZOS_MARCO {
        assert_eq!(px(x + tw / 2, y + th / 2)[3], 255);
    }
    assert!((0..w).any(|x| px(x, 5)[..3] != [7; 3]));

    // El título suelta su fondo al entrar y lo calla al acabar el fundido de salida.
    let mut s = nueva();
    s.empezar_en("m_title");
    s.paso(botones(|_| false));
    assert!(s.salidas.contains(&Salida::FondoTitulo(true)));
    quieto(&mut s, 40);
    let mut callado = false;
    s.paso(botones(|x| x == Boton::Cruz));
    for _ in 0..60 {
        s.paso(botones(|_| false));
        callado |= s.salidas.contains(&Salida::FondoTitulo(false));
    }
    assert!(callado);

    // La voz de la opción 3: el fundido empieza en cuanto calla, o en la 42.ª vuelta si sigue.
    let pasos_hasta_el_video = |suena: bool| -> usize {
        let mut s = nueva();
        s.empezar_en("m_title");
        quieto(&mut s, 40);
        let i = s.actual;
        s.menus.pantallas[i].cursor = 3;
        s.paso(botones(|x| x == Boton::Cruz));
        assert!(
            s.salidas
                .iter()
                .any(|o| matches!(o, Salida::Voz(0x32..=0x34))),
            "{:?}",
            s.salidas
        );
        for n in 1..200 {
            s.voz_suena = suena;
            s.paso(botones(|_| false));
            if s.salidas.iter().any(|o| matches!(o, Salida::Video { .. })) {
                return n;
            }
        }
        panic!("sin vídeo tras la voz");
    };
    assert_eq!(
        pasos_hasta_el_video(true) - pasos_hasta_el_video(false),
        0x29
    );

    // La pregunta de partida nueva se abre siempre con el «no» marcado.
    let mut s = nueva();
    s.sin_guardar = true;
    s.empezar_en("m_war");
    quieto(&mut s, 40);
    let i = s.actual;
    s.menus.pantallas[i].cursor = 4;
    let marcado = |s: &Shell| {
        let f = s.menus.pantallas[i].fondo.as_ref().unwrap();
        (!f.opciones[4].oculta, !f.opciones[5].oculta)
    };
    pulsar(&mut s, Boton::Cruz);
    assert_eq!(marcado(&s), (true, false));
    pulsar(&mut s, Boton::Derecha);
    assert_eq!(marcado(&s), (false, true));
    pulsar(&mut s, Boton::Triangulo);
    assert_eq!(marcado(&s), (false, false));
    pulsar(&mut s, Boton::Cruz);
    assert_eq!(marcado(&s), (true, false));

    // Guardar: solo con la partida escrita queda guardado; si falla, suena atrás.
    let mut s = nueva();
    s.sin_guardar = true;
    s.empezar_en("m_save");
    quieto(&mut s, 40);
    assert!(pulsar(&mut s, Boton::Cruz).contains(&Salida::Guardar));
    s.salidas.clear();
    s.guardado(false);
    assert!(s.sin_guardar);
    assert!(s.salidas.contains(&Salida::Sonido {
        id: 7,
        tono: 0x10000
    }));
    s.guardado(true);
    assert!(!s.sin_guardar);
    // Cargar sin partida que valga también suena atrás (`Load_Step`).
    s.salidas.clear();
    s.cargado(None);
    assert_eq!(
        s.salidas,
        [Salida::Sonido {
            id: 7,
            tono: 0x10000
        }]
    );

    // Fin de misión: el triángulo pulsado en una opción normal se gasta y no cierra luego la
    // pregunta.
    let mut s = nueva();
    s.empezar_en("m_postmis");
    quieto(&mut s, 40);
    let i = s.actual;
    s.menus.pantallas[i].cursor = 0;
    s.paso(botones(|x| x == Boton::Triangulo));
    s.menus.pantallas[i].cursor = 4;
    s.paso(botones(|x| x == Boton::Triangulo));
    assert!(!s.salidas.contains(&Salida::Sonido {
        id: 7,
        tono: 0x10000
    }));
}

/// La cámara de la muerte de un jugador agachado empieza con el ojo y la mirada a la altura de su ojo agachado:
/// `Player_Update` los mueve con la altura del ojo (player.c:698-701) y `Player_Die` no los toca.
#[test]
fn la_camara_de_la_muerte_agachado() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "1_1".into(),
        semilla: 3,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    m.paso(&esc, &[Comando::default()]);
    m.paso(
        &esc,
        &[Comando {
            acciones: accion::AGACHARSE,
            ..Default::default()
        }],
    );
    for _ in 0..30 {
        m.paso(&esc, &[Comando::default()]);
    }
    assert!(m.jugadores[0].agachado);
    let ojo = m.jugadores[0].ojo;
    assert_ne!(ojo, -0xF0);
    m.jugadores[0].herir(i32::MAX);
    m.paso(&esc, &[Comando::default()]);
    let c = m.jugadores[0].camara.as_ref().expect("la cámara");
    // El ojo y la mirada, a la altura del ojo agachado (la mirada, 2 más abajo); el punto de al lado, a la de partida.
    assert_eq!(
        [c.ojo, c.mira, c.lado],
        [
            [0, ojo << 16, 0],
            [0, (ojo + 2) << 16, 0xC8 << 16],
            [0xC8 << 16, -0xF0 << 16, 0]
        ]
    );
}

/// La pantalla de contraseñas (`m_enigma`, `enigma_menu.c`) y los créditos de DreamWorks (`m_dwiemp`,
/// `dwi_emp_menu.c`): la tabla `g_Codes` del disco, el teclado, borrar, el aviso de error, una contraseña de truco, la
/// de todas (armada por la 0x3A), la del código de medalla y las de los extras, que llevan a los créditos.
#[test]
fn la_pantalla_de_contrasenas() {
    use game::shell::enigma::{self, Contrasenas, Manejador};
    use game::shell::flujo::{Boton, Salida, Shell, botones};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let tabla = Contrasenas::leer(&mut disc).expect("g_Codes");
    // Los manejadores de `g_Codes`, por tramos (enigma_menu.c:342-425).
    let tramos = [
        (0..8, Manejador::Truco),
        (8..0x10, Manejador::Mision),
        (0x10..0x14, Manejador::Bonus),
        (0x14..0x1C, Manejador::Abrir),
        (0x1C..0x38, Manejador::Desbloquear),
        (0x38..0x3A, Manejador::Escenario),
        (0x3A..0x3C, Manejador::Todo),
        (0x3C..0x3D, Manejador::Medalla),
    ];
    assert_eq!(tabla.codigos.len(), 0x3D);
    for (r, m) in tramos {
        for k in r {
            assert_eq!(tabla.codigos[k].0, m, "contraseña {k:#x}");
            let t = &tabla.codigos[k].1;
            assert!(!t.is_empty() && t.len() <= 10 && t.iter().all(u8::is_ascii_uppercase));
        }
    }

    let menus = game::shell::cargar(&mut disc, 1).expect("montar las pantallas");
    let mut s = Shell::new(menus);
    s.contrasenas = tabla.clone();
    let quieto = |s: &mut Shell, n: usize| {
        for _ in 0..n {
            s.paso(botones(|_| false));
        }
    };
    let sonidos = |s: &Shell| -> Vec<u16> {
        s.salidas
            .iter()
            .filter_map(|o| match o {
                Salida::Sonido { id, .. } => Some(*id),
                _ => None,
            })
            .collect()
    };
    let pulsar = |s: &mut Shell, b: Boton| -> Vec<u16> {
        s.paso(botones(|x| x == b));
        let v = sonidos(s);
        s.paso(botones(|_| false));
        v
    };
    let tecla = |s: &Shell| s.menus.pantallas[s.actual].elementos[0].opcion;
    // Lleva el cursor a la tecla `k` con la derecha y la pulsa.
    let ir_y_pulsar = |s: &mut Shell, k: usize| -> Vec<u16> {
        while tecla(s) != k {
            pulsar(s, Boton::Derecha);
        }
        pulsar(s, Boton::Cruz)
    };
    let teclas: Vec<i32> = {
        let p = &s.menus.pantallas[s.menus.buscar("m_enigma").unwrap()];
        assert_eq!(p.elementos[0].nombre, "m_enigma_i_keys");
        p.elementos[0].opciones.iter().map(|o| o.w).collect()
    };
    let teclear = |s: &mut Shell, texto: &[u8]| {
        for &c in texto {
            let k = teclas
                .iter()
                .position(|&w| w == i32::from(c))
                .expect("tecla");
            assert_eq!(ir_y_pulsar(s, k), [0xF]);
        }
    };
    let enigma = s.menus.buscar("m_enigma").unwrap();

    // Opciones: la entrada de contraseñas es la primera y se elige al entrar; aceptarla suena 0x15 y lleva a Enigma.
    s.empezar_en("m_option");
    quieto(&mut s, 40);
    let p = &s.menus.pantallas[s.actual];
    assert_eq!(p.elementos[0].nombre, "m_option_i_password");
    assert_eq!(p.cursor, 0);
    assert!(!p.elementos[0].deshabilitado);
    assert_eq!(pulsar(&mut s, Boton::Cruz), [0x15]);
    quieto(&mut s, 40);
    assert_eq!(s.actual, enigma);
    assert_eq!(tecla(&s), 0);

    // Arriba y abajo son 9 o 10 pasos por la lista de 28 teclas (filas de 9, 9 y 10), con las vueltas del original:
    // abajo desde la fila de abajo pasa a la de arriba y desde la 18 cae en la 0 (enigma_menu.c:178-223).
    for (b, k) in [
        (Boton::Abajo, 9),
        (Boton::Abajo, 18),
        (Boton::Abajo, 0),
        (Boton::Arriba, 18),
        (Boton::Arriba, 9),
        (Boton::Arriba, 0),
        (Boton::Izquierda, 27),
        (Boton::Arriba, 17),
        (Boton::Abajo, 26),
        (Boton::Abajo, 8),
        (Boton::Derecha, 9),
    ] {
        assert_eq!(pulsar(&mut s, b), [5]);
        assert_eq!(tecla(&s), k, "{b:?}");
    }

    // Once letras: la décima se sobrescribe; borrar quita primero la décima y luego las demás.
    teclear(&mut s, b"QWERTZUIOPA");
    assert_eq!(&s.enigma.texto, b"QWERTZUIOA\0");
    assert_eq!(s.enigma.largo, 9);
    let casillas = |s: &Shell| -> Vec<String> {
        let p = &s.menus.pantallas[enigma];
        let k = p.elemento(enigma::CASILLAS).unwrap();
        p.elementos[k]
            .opciones
            .iter()
            .map(|o| o.nombre.clone())
            .collect()
    };
    assert_eq!(casillas(&s)[0], r"menigma\q.tim");
    assert_eq!(casillas(&s)[9], r"menigma\a.tim");
    assert_eq!(ir_y_pulsar(&mut s, enigma::TECLA_BORRAR), [0x11]);
    assert_eq!(&s.enigma.texto, b"QWERTZUIO\0\0");
    assert_eq!((s.enigma.largo, casillas(&s)[9].as_str()), (9, "NULL"));
    assert_eq!(pulsar(&mut s, Boton::Cruz), [0x11]);
    assert_eq!(&s.enigma.texto, b"QWERTZUI\0\0\0");
    assert_eq!((s.enigma.largo, casillas(&s)[8].as_str()), (8, "NULL"));

    // Mal: el aviso de error y su sonido; parpadea cinco veces (cada 6 fotogramas) y se oculta. La 0x3A armada se
    // desarma.
    s.enigma.armada = true;
    let aviso =
        |s: &Shell, k: usize| !s.menus.pantallas[enigma].fondo.as_ref().unwrap().opciones[k].oculta;
    assert_eq!(ir_y_pulsar(&mut s, enigma::TECLA_ENVIAR), [0x16]);
    assert!(s.enigma.mal && !s.enigma.armada);
    let mut vistos = Vec::new();
    for _ in 0..40 {
        vistos.push(aviso(&s, 0x20));
        s.paso(botones(|_| false));
    }
    assert!(!s.enigma.mal && !aviso(&s, 0x20) && !aviso(&s, 0x21) && !aviso(&s, 0x22));
    assert_eq!(vistos.iter().filter(|&&v| v).count(), 17, "{vistos:?}");
    assert_eq!(s.actual, enigma);

    // Borra todo y teclea la contraseña del truco 7 (invencible): acierto, se aplica y vuelve a opciones.
    while s.enigma.largo > 0 || s.enigma.texto[0] != 0 {
        ir_y_pulsar(&mut s, enigma::TECLA_BORRAR);
    }
    teclear(&mut s, &tabla.codigos[7].1);
    assert_eq!(ir_y_pulsar(&mut s, enigma::TECLA_ENVIAR), [0x10]);
    assert!(s.enigma.ok && aviso(&s, 0x1D));
    assert_eq!(s.progreso.trucos, 0);
    quieto(&mut s, 60);
    assert_eq!(s.progreso.trucos, 0x80);
    assert_eq!(s.nombre(), "m_option");

    // La 0x3B sin armar no vale; tras la 0x3A, sí, y hace las 0x3A primeras (y las de los extras llevan a los
    // créditos del equipo).
    let enviar = |s: &mut Shell, k: usize| -> Vec<u16> {
        s.empezar_en("m_enigma");
        quieto(s, 40);
        teclear(s, &tabla.codigos[k].1);
        let v = ir_y_pulsar(s, enigma::TECLA_ENVIAR);
        quieto(s, 60);
        v
    };
    assert_eq!(enviar(&mut s, 0x3B), [0x16]);
    assert_eq!(enviar(&mut s, 0x3A), [0x10]);
    assert!(s.enigma.armada);
    assert_eq!(s.nombre(), "m_option");
    assert_eq!(enviar(&mut s, 0x3B), [0x10]);
    assert_eq!(s.progreso.trucos, 0xFF);
    assert_eq!(s.progreso.desbloqueado, 0x0FFF_FFFF);
    assert_eq!(s.progreso.escenarios, 0x7F);
    assert_eq!(s.nombre(), "m_dwiemp");
    assert_eq!(s.creditos.bonus, 3);

    // Créditos del equipo: 21 páginas (`mdwiteam`) y al título.
    let rsc = |s: &mut Shell| -> String {
        s.empezar_en("m_dwiemp");
        s.paso(botones(|_| false));
        s.salidas
            .iter()
            .find_map(|o| match o {
                Salida::Recursos(r) => Some(r[0].clone()),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(rsc(&mut s), r"DATA\SCR3\MDWITEAM\1\1.RSC");
    let f = s.menus.pantallas[s.actual].fondo.as_ref().unwrap();
    let nombres: Vec<&str> = f.opciones.iter().map(|o| o.nombre.as_str()).collect();
    assert_eq!(
        nombres,
        [
            r"mdwiteam\1\1\l.tim",
            r"mdwiteam\1\1\s.tim",
            r"mdwiteam\1\1\r.tim"
        ]
    );
    quieto(&mut s, 40);
    let mut paginas = 1;
    while s.nombre() == "m_dwiemp" {
        assert_eq!(pulsar(&mut s, Boton::Cruz), [6]);
        quieto(&mut s, 40);
        if s.nombre() == "m_dwiemp" {
            paginas += 1;
        }
        assert!(paginas < 30);
    }
    assert_eq!((paginas, s.nombre()), (21, "m_title"));
    assert_eq!((s.creditos.pagina, s.creditos.bonus), (1, 0));
    // Los de siempre: 17 páginas; triángulo sale al título.
    assert_eq!(rsc(&mut s), r"DATA\SCR3\MDWIEMP\1\1.RSC");
    quieto(&mut s, 40);
    pulsar(&mut s, Boton::Cruz);
    quieto(&mut s, 40);
    assert_eq!(s.creditos.pagina, 2);
    assert_eq!(pulsar(&mut s, Boton::Triangulo), [7]);
    quieto(&mut s, 40);
    assert_eq!((s.nombre(), s.creditos.pagina), ("m_title", 1));
    // Las dos páginas sueltas (variantes 1 y 2) salen al título tras una.
    assert_eq!(enviar(&mut s, 0x11), [0x10]);
    assert_eq!((s.nombre(), s.creditos.bonus), ("m_dwiemp", 2));
    assert_eq!(rsc(&mut s), r"DATA\SCR3\MDWIEMP\15\2.RSC");
    quieto(&mut s, 40);
    pulsar(&mut s, Boton::Cruz);
    quieto(&mut s, 40);
    assert_eq!(s.nombre(), "m_title");

    // El código de medalla: solo sin ningún nivel evaluado.
    s.progreso.misiones[0].niveles[0].nota = 1;
    assert_eq!(enviar(&mut s, 0x3C), [0x16]);
    assert_eq!(s.progreso.codigo_medalla, 0);
    s.progreso.misiones[0].niveles[0].nota = -1;
    assert_eq!(enviar(&mut s, 0x3C), [0x10]);
    assert_eq!(s.progreso.codigo_medalla, 1);

    // Al volver de un nivel la 0x3B queda desarmada otra vez (`EnigmaMenu_Create`).
    s.enigma.armada = true;
    s.volver(None);
    assert!(!s.enigma.armada);
}

/// El código de medalla en el nivel (`Player_NewLife`, main_loop.c:312-318): con [`sim::OpcionesPartida::salud`], el
/// jugador empieza con esa salud; en la partida a dos (LEVEL2P), no.
#[test]
fn la_salud_del_codigo_de_medalla_en_el_nivel() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    for (id, esperada) in [("1_2", 0x25_0000), ("12_1", sim::armas::VIDA_PARTIDA)] {
        let nivel = game::nivel::cargar(&mut disc, id).expect("cargar el nivel");
        let a = Arranque {
            nivel: id.into(),
            semilla: 1,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: sim::OpcionesPartida {
                salud: Some(0x25_0000),
                ..Default::default()
            },
        };
        let m = partida::crear(&nivel, &a);
        assert_eq!(m.jugadores[0].vida, esperada, "{id}");
    }
}

/// La pantalla del nombre (`pname_menu.c`): guardar sin nombre desde la sala de guerra o desde el fin de misión la
/// abre; el teclado tiene las vueltas de la de contraseñas, la X suena según la tecla, el nombre va a
/// `GameOpts.name` al aceptarlo y el triángulo sale sin nombre a donde se vino.
#[test]
fn la_pantalla_del_nombre() {
    use game::shell::flujo::{Boton, Salida, Shell, botones};
    use game::shell::nombre;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let menus = game::shell::cargar(&mut disc, 1).expect("montar las pantallas");
    let nueva = || Shell::new(menus.clone());
    let quieto = |s: &mut Shell, n: usize| {
        for _ in 0..n {
            s.paso(botones(|_| false));
        }
    };
    let pulsar = |s: &mut Shell, b: Boton| -> Vec<u16> {
        s.paso(botones(|x| x == b));
        let v = s
            .salidas
            .iter()
            .filter_map(|o| match o {
                Salida::Sonido { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        s.paso(botones(|_| false));
        v
    };
    let tecla = |s: &Shell| s.menus.pantallas[s.actual].elementos[0].opcion;
    let ir_y_pulsar = |s: &mut Shell, k: usize| -> Vec<u16> {
        while tecla(s) != k {
            pulsar(s, Boton::Derecha);
        }
        pulsar(s, Boton::Cruz)
    };
    let pname = menus.buscar("m_pname").expect("m_pname");
    let teclas: Vec<i32> = {
        let p = &menus.pantallas[pname];
        assert_eq!(p.elementos[0].nombre, "m_pname_i_keys");
        assert_eq!(p.elementos[0].nombre_enlace, "m_save");
        assert_eq!(p.elementos[1].nombre, nombre::CASILLAS);
        p.elementos[0].opciones.iter().map(|o| o.w).collect()
    };
    // 28 teclas: las letras con su código en `w` y, en la 0x12 y la 0x1B, borrar y aceptar.
    assert_eq!(teclas.len(), 28);
    let letras: String = teclas
        .iter()
        .enumerate()
        .filter(|(k, _)| ![nombre::TECLA_BORRAR, nombre::TECLA_ACEPTAR].contains(k))
        .map(|(_, &w)| char::from(w as u8))
        .collect();
    assert_eq!(letras, "QWERTZUIOASDFGHJKLPYXCVBNM");
    let teclear = |s: &mut Shell, texto: &[u8]| {
        for &c in texto {
            let k = teclas.iter().position(|&w| w == i32::from(c)).unwrap();
            assert_eq!(ir_y_pulsar(s, k), [nombre::SFX_LETRA]);
        }
    };
    let casillas = |s: &Shell| -> Vec<String> {
        let p = &s.menus.pantallas[pname];
        p.elementos[1]
            .opciones
            .iter()
            .map(|o| o.nombre.clone())
            .collect()
    };
    let a_guardar = |s: &mut Shell, desde: &str| {
        s.empezar_en(desde);
        quieto(s, 40);
        let i = s.actual;
        s.menus.pantallas[i].cursor = if desde == "m_war" { 3 } else { 0 };
        pulsar(s, Boton::Cruz);
        quieto(s, 40);
    };

    // Sala de guerra, guardar sin nombre: a la pantalla del nombre, que pide `data\scr2\mpname.rsc`.
    let mut s = nueva();
    assert!(!s.con_nombre);
    s.empezar_en("m_war");
    quieto(&mut s, 40);
    let i = s.actual;
    s.menus.pantallas[i].cursor = 3;
    pulsar(&mut s, Boton::Cruz);
    let mut rsc = None;
    for _ in 0..40 {
        s.paso(botones(|_| false));
        rsc = rsc.or(s.salidas.iter().find_map(|o| match o {
            Salida::Recursos(r) => Some(r.clone()),
            _ => None,
        }));
    }
    assert_eq!(s.actual, pname);
    assert_eq!(rsc, Some(vec![nombre::RECURSOS.to_string()]));
    assert_eq!(tecla(&s), 0);
    assert!(casillas(&s).iter().all(|c| c == "NULL"));

    // Las flechas, como en la de contraseñas (pname_menu.c:125-174); START no hace nada.
    for (b, k) in [
        (Boton::Abajo, 9),
        (Boton::Abajo, 18),
        (Boton::Abajo, 0),
        (Boton::Arriba, 18),
        (Boton::Izquierda, 17),
        (Boton::Arriba, 8),
        (Boton::Izquierda, 7),
        (Boton::Derecha, 8),
        (Boton::Derecha, 9),
        (Boton::Arriba, 0),
        (Boton::Izquierda, 27),
        (Boton::Arriba, 17),
        (Boton::Abajo, 26),
        (Boton::Abajo, 8),
    ] {
        assert_eq!(pulsar(&mut s, b), [5]);
        assert_eq!(tecla(&s), k, "{b:?}");
    }
    assert_eq!(pulsar(&mut s, Boton::Start), Vec::<u16>::new());

    // Aceptar sin letras: suena 0x18 y no pasa nada.
    assert_eq!(
        ir_y_pulsar(&mut s, nombre::TECLA_ACEPTAR),
        [nombre::SFX_ACEPTAR_NOMBRE]
    );
    quieto(&mut s, 40);
    assert_eq!(s.actual, pname);
    assert!(!s.con_nombre);

    // Once letras: la décima se sustituye; borrar quita la décima y luego la novena.
    teclear(&mut s, b"PATTERSONJI");
    assert_eq!(&s.jugador.texto, b"PATTERSONI\0");
    assert_eq!(casillas(&s)[0], r"mpname\p.tim");
    assert_eq!(casillas(&s)[9], r"mpname\i.tim");
    assert_eq!(
        ir_y_pulsar(&mut s, nombre::TECLA_BORRAR),
        [nombre::SFX_BORRAR]
    );
    assert_eq!((s.jugador.largo, casillas(&s)[9].as_str()), (9, "NULL"));
    assert_eq!(pulsar(&mut s, Boton::Cruz), [nombre::SFX_BORRAR]);
    assert_eq!(&s.jugador.texto, b"PATTERSO\0\0\0");
    assert_eq!((s.jugador.largo, casillas(&s)[8].as_str()), (8, "NULL"));
    teclear(&mut s, b"N");
    assert_eq!(
        ir_y_pulsar(&mut s, nombre::TECLA_ACEPTAR),
        [nombre::SFX_ACEPTAR_NOMBRE]
    );
    assert!(s.con_nombre);
    assert_eq!(&s.progreso.nombre, b"PATTERSON\0\0");
    quieto(&mut s, 40);
    // Al enlace del teclado: guardar, que guarda la partida con el nombre.
    assert_eq!(s.nombre(), "m_save");
    s.paso(botones(|x| x == Boton::Cruz));
    assert!(s.salidas.contains(&Salida::Guardar));
    let datos = s.progreso.guardar();
    let leido = game::shell::progreso::Progreso::leer(&datos).unwrap();
    assert_eq!(leido.nombre_texto(), "PATTERSON");
    // Con nombre, guardar ya va directo.
    a_guardar(&mut s, "m_war");
    assert_eq!(s.nombre(), "m_save");

    // El triángulo desde la sala de guerra: suena `SFX_ACCEPT` y vuelve a ella sin nombre.
    let mut s = nueva();
    a_guardar(&mut s, "m_war");
    assert_eq!(s.actual, pname);
    teclear(&mut s, b"AB");
    assert_eq!(pulsar(&mut s, Boton::Triangulo), [6]);
    quieto(&mut s, 40);
    assert_eq!(s.nombre(), "m_war");
    assert!(!s.con_nombre);
    assert_eq!(&s.progreso.nombre, b"noname\0\0\0\0\0");
    // Al volver, la pantalla empieza vacía.
    a_guardar(&mut s, "m_war");
    assert_eq!(s.actual, pname);
    assert_eq!((s.jugador.texto, s.jugador.largo), ([0; 11], 0));
    assert!(casillas(&s).iter().all(|c| c == "NULL"));

    // Desde el fin de misión: el triángulo vuelve a él; aceptado, guardar y de ahí otra vez al fin de misión.
    let mut s = nueva();
    a_guardar(&mut s, "m_postmis");
    assert_eq!(s.actual, pname);
    assert_eq!(pulsar(&mut s, Boton::Triangulo), [6]);
    quieto(&mut s, 40);
    assert_eq!(s.nombre(), "m_postmis");
    a_guardar(&mut s, "m_postmis");
    assert_eq!(s.actual, pname);
    teclear(&mut s, b"QWERTZUIO");
    ir_y_pulsar(&mut s, nombre::TECLA_ACEPTAR);
    assert_eq!(&s.progreso.nombre, b"QWERTZUIO\0\0");
    quieto(&mut s, 40);
    assert_eq!(s.nombre(), "m_save");
    assert_eq!(pulsar(&mut s, Boton::Triangulo), [7]);
    quieto(&mut s, 40);
    assert_eq!(s.nombre(), "m_postmis");
    a_guardar(&mut s, "m_postmis");
    assert_eq!(s.nombre(), "m_save");
    // Una partida nueva no tiene nombre («noname», con lo que seguía al 0) y una cargada, sí.
    s.empezar_en("m_war");
    quieto(&mut s, 40);
    let i = s.actual;
    s.menus.pantallas[i].cursor = 4;
    pulsar(&mut s, Boton::Cruz);
    quieto(&mut s, 40);
    assert!(!s.con_nombre);
    assert_eq!(&s.progreso.nombre, b"noname\0IO\0\0");
    s.cargado(Some(leido));
    assert!(s.con_nombre);
    assert_eq!(s.progreso.nombre_texto(), "PATTERSON");
}

/// La ayuda al apuntar (`p1AutoAim`, cd.c:740): con ella (de serie) los soldados de 1_1 nacen con las piezas de
/// golpe al doble del radio del modelo (`RENDER_WIDE_PARTS`, enemy.c:505-507); sin ella, con el del modelo.
#[test]
fn la_ayuda_al_apuntar_ensancha_las_piezas() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "1_1").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let radios = |ayuda: bool| {
        let a = Arranque {
            nivel: "1_1".into(),
            semilla: 1,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: sim::OpcionesPartida {
                mandos: vec![sim::OpcionesMando {
                    ayuda,
                    ..Default::default()
                }],
                ..Default::default()
            },
        };
        let mut m = partida::crear(&nivel, &a);
        m.add_enemigo(&esc, 0).expect("crear el soldado");
        let e = m.enemigos.last().unwrap();
        let modelo = esc.golpe(e.modelo).expect("piezas del modelo");
        let radios: Vec<(i32, i32)> =
            e.c.piezas
                .iter()
                .zip(&modelo.partes)
                .map(|(p, m)| (p[1], m.radio))
                .collect();
        (e.ancho, radios)
    };
    let (ancho, con) = radios(true);
    assert_eq!(ancho, 2);
    assert!(
        !con.is_empty() && con.iter().all(|&(p, m)| p == 2 * m),
        "{con:?}"
    );
    let (ancho, sin) = radios(false);
    assert_eq!(ancho, 1);
    assert!(sin.iter().all(|&(p, m)| p == m), "{sin:?}");
}

/// Los pasajes bajos (los volúmenes que mandan el mensaje 13 al entrar y el 14 al salir, en 2_1, 2_3,
/// 4_1…): el guion del jugador le pone la bandera 4 (`Obj_SetScriptFlags`), el programa de su arma le
/// pone `OBJ2_CROUCHED` y ya no puede levantarse hasta salir (bandera 8).
#[test]
fn no_se_levanta_en_los_pasajes_bajos() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let mut probados = 0;
    let mut fallos = Vec::new();
    for id in game::campana::niveles() {
        let nivel = game::nivel::cargar(&mut disc, &id).expect("cargar el nivel");
        let esc = escenario::escenario(&nivel);
        let a = Arranque {
            nivel: id.clone(),
            semilla: 1,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: Default::default(),
        };
        let pasajes: Vec<usize> = (0..esc.guion.entidades.len())
            .filter(|&e| esc.guion.entidades[e].al_entrar_jugador.contains(&13))
            .collect();
        for e in pasajes {
            let mut m = partida::crear(&nivel, &a);
            m.paso(&esc, &[Comando::default()]);
            let agachate = Comando {
                acciones: accion::AGACHARSE,
                ..Default::default()
            };
            m.paso(&esc, &[agachate]);
            for _ in 0..10 {
                m.paso(&esc, &[Comando::default()]);
            }
            if !entrar(&mut m, &esc, e) {
                continue;
            }
            for _ in 0..3 {
                m.paso(&esc, &[Comando::default()]);
            }
            let p = m.entidad_jugador(0).unwrap().pos;
            let pie = [p.x.0 >> 16, p.y.0 >> 16, p.z.0 >> 16];
            let c = esc.guion.entidades[e].pos.map(i32::from);
            // En el centro, `entrar` no ha encontrado un suelo cuya celda cuente el volumen: no se
            // dispara (el 90 de 2_3).
            if [pie[0], pie[2]] == [c[0], c[2]] {
                continue;
            }
            if m.jugadores[0].armas.anim.flags2 & sim::enemigo::obj2::AGACHADO == 0 {
                fallos.push(format!(
                    "{id} volumen {e}: sin OBJ2_CROUCHED (en {pie:?}, dentro {})",
                    sim::guion::contiene(&esc.guion.entidades[e], pie)
                ));
                continue;
            }
            m.paso(&esc, &[agachate]);
            m.paso(&esc, &[Comando::default()]);
            if !m.jugadores[0].agachado {
                fallos.push(format!("{id} volumen {e}: se ha levantado"));
            }
            probados += 1;
        }
    }
    eprintln!("{probados} pasajes probados");
    assert!(fallos.is_empty(), "{fallos:#?}");
    assert!(probados > 0);
}

/// La puerta de 2_3 que vuelan las cajas: la caja 118 (guion 33) estalla al romperse y manda el
/// mensaje 32 a quien comparte su etiqueta, la caja 147 (guion 32), que estalla, se borra y luego
/// lo manda a la puerta 65 (otra etiqueta), que estalla y se borra. Como en el original
/// (`Obj_Delete` solo marca el objeto), el emisor ya borrado sigue siendo de su entidad.
#[test]
fn las_cajas_de_2_3_vuelan_la_puerta() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "2_3").expect("cargar el nivel");
    let esc = escenario::escenario(&nivel);
    let a = Arranque {
        nivel: "2_3".into(),
        semilla: 1,
        jugadores: 1,
        animacion: None,
        vista: None,
        partida: Default::default(),
    };
    let mut m = partida::crear(&nivel, &a);
    m.paso(&esc, &[Comando::default()]);
    let def = |ent: u16| {
        esc.objetos
            .iter()
            .position(|d| d.entidad == ent)
            .expect("su objeto") as u16
    };
    let mut h = std::collections::BTreeMap::new();
    for ent in [118, 147, 65] {
        let d = def(ent);
        // Como `Entity_Spawn` desde el guion: el objeto y su mensaje 0.
        let x = match m.objetos.iter().find(|o| o.def == d) {
            Some(o) => o.entidad,
            None => {
                let x = m.add_objeto(&esc, d).expect("crearlo");
                m.guiones.objetos[usize::from(ent)] = Some(x);
                m.guiones.creadas[usize::from(ent)] = true;
                m.mensaje_directo(&esc, Some(x), None, sim::guion::msg::INIT);
                x
            }
        };
        h.insert(ent, x);
    }
    m.paso(&esc, &[Comando::default()]);
    let k = m.objetos.iter().position(|o| o.entidad == h[&118]).unwrap();
    m.tocar_objeto(&esc, k, 1 << 30, true, false, None, false);
    for _ in 0..90 {
        m.paso(&esc, &[Comando::default()]);
    }
    for ent in [118, 147, 65] {
        assert!(
            m.entidades.get(h[&ent]).is_none(),
            "la entidad {ent} sigue en pie"
        );
    }
}

/// Lo que hace falta para ver al otro jugador en los mapas de partida (`Player_Init`, `Player_InitBodyWeapon` de
/// LEVEL2P): los dos modelos del cuerpo, con las 46 animaciones de `g_BodyAnims`, la de los cabeceos del tronco (24) y
/// la de lanzar (0x17); y el arma de la mano (`g_BodyWeapons`) de cada arma del nivel, en una articulación del cuerpo.
/// Y lo que dice la pausa del mando que falta, uno por jugador.
#[test]
fn los_cuerpos_de_la_partida() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let mapas: Vec<String> = game::nivel::ids(&disc)
        .into_iter()
        .filter(|id| id.starts_with("12_"))
        .collect();
    assert!(!mapas.is_empty());
    for id in &mapas {
        let nivel = game::nivel::cargar(&mut disc, id).expect("cargar el nivel");
        let t = &nivel.tablas2p;
        assert!(t.insert_controller.iter().all(|s| !s.is_empty()), "{id}");
        assert_ne!(t.insert_controller[0], t.insert_controller[1]);
        assert_eq!(t.body_anims.len(), 46);
        let esc = game::escenario::escenario(&nivel);
        for (k, m) in game::escenario::MODELOS_CUERPO.into_iter().enumerate() {
            let def = nivel.bsd.obj_def(m).expect("modelo del cuerpo");
            let anims = def.anim.as_ref().expect("animaciones");
            let hay = |n: usize| anims.get(n).copied().flatten().is_some();
            assert!(hay(24) && hay(0x17), "{id} cuerpo {k}");
            for b in &t.body_anims {
                assert!(hay(usize::from(b.anim)), "{id} cuerpo {k}: {b:?}");
            }
        }
        for a in &esc.armas {
            let w = t.body_weapons[usize::from(a.tipo)];
            let def = nivel.bsd.obj_def(w.model);
            assert!(
                def.is_some_and(|d| d.tris.is_some() || d.tris_first.is_some()),
                "{id}: arma {} con el modelo {:08X}",
                a.tipo,
                w.model
            );
            assert!((0..22).contains(&w.joint), "{id}: {w:?}");
        }
    }
}

/// Los modelos de los cuerpos de la partida que lleva la simulación: todas sus poses de 22 articulaciones; cada
/// articulación, donde la pone la piel con que se dibuja; y escala 1, con la que la simulación coloca sus piezas. El
/// tronco sigue la mirada como en `Player_PoseBody` (player.c:3310-3351).
#[test]
fn los_modelos_de_los_cuerpos() {
    use assets::bsd::Quat;
    use assets::bsd::pose::{skin, slerp};
    use sim::cuerpo::CuerpoVisible;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let nivel = game::nivel::cargar(&mut disc, "12_1").expect("cargar el nivel");
    let esc = game::escenario::escenario(&nivel);
    let bsd = &nivel.bsd;
    for (k, id) in game::escenario::MODELOS_CUERPO.into_iter().enumerate() {
        let def = bsd.obj_def(id).expect("modelo del cuerpo");
        assert_eq!(def.scale, [0x1_0000; 3]);
        let m = &esc.partida.modelos[k];
        assert_eq!((m.huesos.len(), m.partes.len()), (22, def.parts.len()));
        let set = bsd.skin_vert_sets.get(def.skin_verts.unwrap()).unwrap();
        let mut n = 0;
        for p in m.poses.iter().flatten() {
            let q: Vec<Quat> = p.q.iter().map(|&q| Quat::de_xyzw(q)).collect();
            assert_eq!(q.len(), 22);
            let s = skin(&bsd.bones, def.bones.unwrap(), &q, p.raiz, set);
            let juntas: Vec<_> = m.articulaciones(p).into_iter().map(Some).collect();
            assert_eq!(s.joints, juntas);
            n += 1;
        }
        assert!(n > 300, "{n} poses");
        // La 24 tiene 21 fotogramas: (21 · ((rot.x + 0x2000000) >> 8)) >> 18, más uno.
        for (cabeceo, f) in [(-0x200_0000, 1), (0, 11), (0x200_0000, 20)] {
            for base in [&m.poses[0][0], &m.poses[12][5]] {
                for brazo in [None, Some(0x1E)] {
                    let p = CuerpoVisible::posar_tronco(base, m, cabeceo, brazo);
                    let mirada = &m.poses[24][f];
                    let brazos = brazo.map_or(mirada, |b| &m.poses[0x17][b as usize]);
                    assert_eq!((&p.q[..9], p.raiz), (&base.q[..9], base.raiz));
                    for j in 9..14 {
                        let [a, b] = [base.q[j], mirada.q[j]].map(Quat::de_xyzw);
                        // De la mirada, un cuarto hacia lo que hace; en el caso lineal, ±1.
                        let q = slerp(b, a, 1).xyzw();
                        let d = |s: i16| (0..4).all(|i| (p.q[j][i] - s * q[i]).abs() <= 1);
                        assert!(d(1) || d(-1), "{j}: {:?} {q:?}", p.q[j]);
                    }
                    assert_ne!(p.q[9..14], base.q[9..14]);
                    assert_eq!(p.q[14..], brazos.q[14..]);
                    assert_ne!(p.q[14..], base.q[14..]);
                }
            }
        }
    }
}
