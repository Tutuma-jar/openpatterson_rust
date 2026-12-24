//! Un servidor y varios clientes en memoria, con retrasos distintos, jugadores que entran tarde y uno
//! que se va: todos los mundos acaban igual que la grabación del servidor reproducida. También en un mapa de partida, con
//! los cuerpos de los jugadores.

use std::collections::VecDeque;

use net::cliente::Aviso;
use net::protocolo::{AlCliente, AlServidor, codificar, decodificar};
use net::{Cliente, Config, Id, Salida, Servidor, Suceso};
use sim::fijo::{Angulo, Vec3Fx};
use sim::rand::Rand;
use sim::{Arranque, Comando, Escenario, Inicio, Mundo, accion};

fn escenario() -> Escenario {
    Escenario {
        inicios: (0..4)
            .map(|j| Inicio {
                pos: Vec3Fx::de_unidades([300 * j as i16, 0, 0]),
                guinada: Angulo::de_unidades(512 * j),
                cabeceo: Angulo(0),
            })
            .collect(),
        ..Default::default()
    }
}

/// El mundo al empezar la partida de `a`, como `game::partida::crear` sin nivel.
fn crear(a: &Arranque, esc: &Escenario) -> Mundo {
    let mut m = Mundo::new(a.semilla);
    for j in 0..usize::from(a.jugadores.max(1)) {
        m.add_jugador(esc.inicio(j));
    }
    m
}

fn config(max: usize) -> Config {
    Config {
        arranque: Arranque {
            nivel: "1_1".into(),
            semilla: 7,
            jugadores: 1,
            ..Default::default()
        },
        jugadores_max: max,
    }
}

/// Un equipo: su cliente, su mundo y su conexión con retraso (en pasos, a cada lado).
struct Equipo {
    id: Id,
    cliente: Cliente,
    mundo: Option<Mundo>,
    retraso: u32,
    al_servidor: VecDeque<(u32, Vec<u8>)>,
    al_cliente: VecDeque<(u32, Vec<u8>)>,
    rand: Rand,
    conectado: bool,
    volando: bool,
    /// Se pone en vuelo: su escenario no tiene suelo.
    vuela: bool,
    /// Manda comandos (al final se calla para que todos alcancen al servidor).
    jugando: bool,
}

impl Equipo {
    fn new(id: Id, retraso: u32, srv: &mut Servidor, t: u32) -> Self {
        srv.conectar(id);
        let mut e = Self {
            id,
            cliente: Cliente::new(),
            mundo: None,
            retraso,
            al_servidor: VecDeque::new(),
            al_cliente: VecDeque::new(),
            rand: Rand::new(id + 100),
            conectado: true,
            volando: false,
            vuela: true,
            jugando: true,
        };
        e.enviar(t);
        e
    }

    fn enviar(&mut self, t: u32) {
        for b in self.cliente.salida() {
            self.al_servidor.push_back((t + self.retraso, b));
        }
    }

    /// Un comando al azar; con `vuela`, el primero pone al jugador en vuelo.
    fn comando(&mut self) -> Comando {
        let volar = if self.vuela && self.cliente.jugador().is_some() && !self.volando {
            self.volando = true;
            accion::VOLAR
        } else {
            0
        };
        let r = &mut self.rand;
        Comando {
            acciones: volar
                | (r.rand() as u16) & (r.rand() as u16) & !(accion::VOLAR | accion::REINICIAR),
            andar: [127, -127, 0][r.hasta(3) as usize],
            lateral: [127, -127, 0][r.hasta(3) as usize],
            guinada: r.con_signo(0x40_0000),
            cabeceo: r.con_signo(0x20_0000),
            ..Default::default()
        }
    }

    /// Un paso de lógica del equipo en el instante `t`.
    fn tick(&mut self, t: u32, esc: &Escenario) {
        while self
            .al_cliente
            .front()
            .is_some_and(|(llega, _)| *llega <= t)
        {
            let (_, b) = self.al_cliente.pop_front().unwrap();
            self.cliente.recibir(&b).expect("mensaje del servidor");
        }
        if let Some((_, g)) = self.cliente.bienvenida() {
            let mut m = crear(&g.arranque, esc);
            for c in &g.comandos {
                m.paso(esc, c);
            }
            self.mundo = Some(m);
        }
        if self.jugando {
            let c = self.comando();
            self.cliente.comando(c);
        }
        if let Some(m) = &mut self.mundo {
            for p in self.cliente.pasos() {
                m.paso(esc, &p);
                self.cliente.huella(m.paso, m.huella());
            }
        }
        self.enviar(t);
    }
}

/// Lleva los mensajes del servidor a sus equipos y los de los equipos al servidor, en el instante `t`.
fn repartir(srv: &mut Servidor, equipos: &mut [Equipo], t: u32) {
    for e in equipos.iter_mut().filter(|e| e.conectado) {
        while e.al_servidor.front().is_some_and(|(llega, _)| *llega <= t) {
            let (_, b) = e.al_servidor.pop_front().unwrap();
            srv.recibir(e.id, &b);
        }
    }
    for s in srv.salida() {
        match s {
            Salida::Mensaje(id, b) => {
                if let Some(e) = equipos.iter_mut().find(|e| e.id == id) {
                    e.al_cliente.push_back((t + e.retraso, b));
                }
            }
            Salida::Cerrar(id) => {
                if let Some(e) = equipos.iter_mut().find(|e| e.id == id) {
                    e.conectado = false;
                }
            }
        }
    }
}

#[test]
fn todos_acaban_igual() {
    let esc = escenario();
    let mut srv = Servidor::new(config(4));
    let mut equipos = vec![
        Equipo::new(1, 1, &mut srv, 0),
        Equipo::new(2, 3, &mut srv, 0),
    ];
    for t in 0..700 {
        match t {
            // Entra un tercero con la partida empezada.
            100 => equipos.push(Equipo::new(3, 2, &mut srv, t)),
            // El segundo se va y otro ocupa su plaza.
            300 => {
                srv.desconectar(2);
                equipos[1].conectado = false;
            }
            350 => equipos.push(Equipo::new(4, 5, &mut srv, t)),
            // Se callan todos para que alcancen al servidor.
            600 => equipos.iter_mut().for_each(|e| e.jugando = false),
            _ => {}
        }
        repartir(&mut srv, &mut equipos, t);
        // Al final el servidor se para para que los equipos lo alcancen.
        if t < 650 {
            srv.paso();
        }
        repartir(&mut srv, &mut equipos, t);
        for e in equipos.iter_mut().filter(|e| e.conectado) {
            e.tick(t, &esc);
        }
    }
    // Ningún comando se ha perdido ni las huellas se han separado.
    let sucesos = srv.sucesos();
    assert!(
        !sucesos
            .iter()
            .any(|s| matches!(s, Suceso::Desincronia { .. } | Suceso::Rechazo { .. })),
        "{sucesos:?}"
    );
    let plazas: Vec<_> = sucesos
        .iter()
        .filter_map(|s| match s {
            Suceso::Entra { id, jugador, .. } => Some((*id, *jugador)),
            _ => None,
        })
        .collect();
    assert_eq!(plazas, [(1, 0), (2, 1), (3, 2), (4, 1)]);
    let g = srv.grabacion();
    assert!(g.comandos.len() > 640);
    assert_eq!(g.comandos.last().map(Vec::len), Some(3));
    let mut referencia = crear(&g.arranque, &esc);
    for c in &g.comandos {
        referencia.paso(&esc, c);
    }
    for e in equipos.iter_mut().filter(|e| e.conectado) {
        let m = e.mundo.as_ref().expect("mundo");
        assert_eq!(m.paso, referencia.paso, "equipo {}", e.id);
        assert_eq!(m.huella(), referencia.huella(), "equipo {}", e.id);
        assert!(e.cliente.avisos().is_empty());
        // Todo lo enviado ha entrado: no queda nada que predecir.
        assert_eq!(e.cliente.prediccion(), (0, 0));
    }
    // Los jugadores se han movido (el de la plaza 1 no: su nuevo dueño apagó el vuelo del cuerpo que
    // heredó y sin suelo cae y vuelve al inicio), y el 4 volvió al inicio de la plaza 1 al heredarla.
    for j in [0, 2] {
        assert_ne!(
            referencia.entidad_jugador(j).unwrap().pos,
            esc.inicio(j).pos
        );
    }
    // Su saludo llega con el retraso del equipo 4: el paso de la plaza 1 con REINICIAR anda cerca.
    let reinicios: Vec<usize> = (0..g.comandos.len())
        .filter(|&i| {
            g.comandos[i]
                .get(1)
                .is_some_and(|c| c.tiene(accion::REINICIAR))
        })
        .collect();
    assert_eq!(reinicios.len(), 1);
    assert!((350..360).contains(&reinicios[0]), "{reinicios:?}");
}

/// Lo que pasa en una partida de [`dos_en_partida`].
#[derive(Debug, Default)]
struct Visto {
    muertes: usize,
    /// Pasos con la cámara en el cuerpo de un muerto.
    desde_el_cuerpo: usize,
    /// Pasos en que el cuerpo de un vivo cambia de fotograma.
    vivo: usize,
    /// Las animaciones que ha hecho el cuerpo del primero.
    anims: std::collections::BTreeSet<u8>,
}

/// Dos equipos en la partida de `esc`, el segundo con ella empezada: los cuerpos, las muertes y las vueltas salen iguales
/// en los dos y en la grabación reproducida.
fn dos_en_partida(esc: &Escenario) -> Visto {
    let mut srv = Servidor::new(config(2));
    let mut equipos = vec![Equipo::new(1, 1, &mut srv, 0)];
    for t in 0..1300 {
        match t {
            150 => equipos.push(Equipo::new(2, 4, &mut srv, t)),
            1200 => equipos.iter_mut().for_each(|e| e.jugando = false),
            _ => {}
        }
        equipos.iter_mut().for_each(|e| e.vuela = false);
        repartir(&mut srv, &mut equipos, t);
        if t < 1250 {
            srv.paso();
        }
        repartir(&mut srv, &mut equipos, t);
        for e in &mut equipos {
            e.tick(t, esc);
        }
    }
    let sucesos = srv.sucesos();
    assert!(
        !sucesos
            .iter()
            .any(|s| matches!(s, Suceso::Desincronia { .. } | Suceso::Rechazo { .. })),
        "{sucesos:?}"
    );
    let g = srv.grabacion();
    let mut m = crear(&g.arranque, esc);
    let mut visto = Visto::default();
    let mut antes = [(0, 0); 2];
    for c in &g.comandos {
        m.paso(esc, c);
        for (j, antes) in m.jugadores.iter().zip(&mut antes) {
            let v = j.partida.visible.as_ref().expect("su cuerpo");
            visto.muertes += usize::from(antes.0 == 0 && j.muerte > 0);
            visto.desde_el_cuerpo += usize::from(v.vista.is_some());
            visto.vivo += usize::from(j.muerte == 0 && antes.1 != v.cuadro);
            *antes = (j.muerte, v.cuadro);
        }
        let v = m.jugadores[0].partida.visible.as_ref().unwrap();
        visto.anims.insert(v.anim);
    }
    for e in &mut equipos {
        let suyo = e.mundo.as_ref().expect("mundo");
        assert_eq!(suyo.paso, m.paso, "equipo {}", e.id);
        assert_eq!(suyo.huella(), m.huella(), "equipo {}", e.id);
        for (a, b) in suyo.jugadores.iter().zip(&m.jugadores) {
            assert!(a.partida.visible == b.partida.visible, "equipo {}", e.id);
        }
        assert!(e.cliente.avisos().is_empty());
    }
    assert_eq!(m.jugadores.len(), 2);
    visto
}

/// Un mapa de partida inventado, con cuerpos, que empieza a la altura `y`.
fn con_cuerpos(y: i16) -> Escenario {
    use sim::cuerpo::{Hueso, Postura};
    let mut esc = escenario();
    esc.partida.activa = true;
    esc.inicios
        .iter_mut()
        .enumerate()
        .for_each(|(j, i)| i.pos = Vec3Fx::de_unidades([600 * j as i16, y, 0]));
    esc.partida.salidas = (0..4)
        .map(|j| sim::partida::Salida {
            pos: [600 * j, y, 0],
            rot: [0; 3],
        })
        .collect();
    esc.partida.limites_bajas = [-1; 8];
    esc.partida.limites_tiempo = [-1; 8];
    for k in 0..2 {
        esc.partida.cuerpos[k] = vec![
            sim::partida::AnimCuerpo {
                ultimo: 7,
                rapidez: 0x1_0000,
                ..Default::default()
            };
            0x2E
        ];
        let clip: Vec<Postura> = (0..8)
            .map(|f| Postura {
                q: vec![[0, 0, 0, 0x1000]; 22],
                raiz: [0, f * 10, 0],
            })
            .collect();
        esc.partida.modelos[k].poses = vec![clip; 0x30];
        esc.partida.modelos[k].huesos = (0..22)
            .map(|j| Hueso {
                junta: j,
                padre: j.checked_sub(1),
                pos: [0, -10, 0],
            })
            .collect();
    }
    esc
}

/// Siempre fuera del mundo, mueren al empezar y cada vez que vuelven; con un suelo llano, viven y andan casi siempre.
#[test]
fn los_cuerpos_acaban_igual() {
    let v = dos_en_partida(&con_cuerpos(6000));
    assert!(v.muertes >= 4 && v.desde_el_cuerpo > v.muertes, "{v:?}");
    assert!(v.anims.len() >= 2, "{v:?}");

    const L: i16 = 8000;
    let mut esc = con_cuerpos(0);
    esc.zonas = vec![sim::escenario::Zona {
        x0: -L,
        z0: -L,
        x1: L,
        z1: L,
        nodos: vec![sim::escenario::Nodo::Hoja {
            desde: 0,
            cuenta: 2,
            celda: 0,
        }],
        indices: vec![0, 1],
        vertices: vec![[-L, 0, -L], [L, 0, L], [L, 0, -L], [-L, 0, L]],
        normales: vec![[0, i16::MIN, 0]],
        tris: [[0, 1, 2], [0, 3, 1]]
            .map(|v| sim::escenario::Tri { v, normal: 0, d: 0 })
            .to_vec(),
    }];
    let v = dos_en_partida(&esc);
    assert!(v.vivo > 1000 && v.anims.len() >= 5, "{v:?}");
}

/// En un mapa de partida del disco, el 12_2.
#[test]
fn los_cuerpos_acaban_igual_en_el_12_2() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disco = disc::open_path(std::path::Path::new(&path)).unwrap();
    let nivel = game::nivel::cargar_con(&mut disco, "12_2", &Default::default()).unwrap();
    let v = dos_en_partida(&game::escenario::escenario(&nivel));
    assert!(v.vivo > 1000 && v.anims.len() >= 5, "{v:?}");
}

#[test]
fn prediccion_hasta_que_entra() {
    let mut srv = Servidor::new(config(4));
    srv.conectar(1);
    let mut cl = Cliente::new();
    for b in cl.salida() {
        srv.recibir(1, &b);
    }
    let llevar = |srv: &mut Servidor, cl: &mut Cliente| {
        for s in srv.salida() {
            if let Salida::Mensaje(_, b) = s {
                cl.recibir(&b).unwrap();
            }
        }
    };
    llevar(&mut srv, &mut cl);
    assert_eq!(cl.jugador(), Some(0));
    assert!(cl.bienvenida().is_some());
    let giro = |g| Comando {
        guinada: g,
        ..Default::default()
    };
    cl.comando(giro(10));
    cl.comando(giro(20));
    assert_eq!(cl.prediccion(), (30, 0));
    for b in cl.salida() {
        srv.recibir(1, &b);
    }
    srv.paso();
    llevar(&mut srv, &mut cl);
    // Recibido pero sin dar: sigue en la predicción.
    assert_eq!(cl.prediccion(), (30, 0));
    assert_eq!(cl.pasos(), [vec![giro(10)]]);
    assert_eq!(cl.prediccion(), (20, 0));
    // Sin comando nuevo se repite lo mantenido, sin el giro.
    srv.paso();
    srv.paso();
    llevar(&mut srv, &mut cl);
    assert_eq!(cl.pasos(), [vec![giro(20)]]);
    assert_eq!(cl.pasos(), [vec![Comando::default()]]);
    assert_eq!(cl.prediccion(), (0, 0));
    assert!(cl.pasos().is_empty());
}

#[test]
fn la_cola_no_crece() {
    let mut srv = Servidor::new(config(4));
    srv.conectar(1);
    srv.recibir(1, &Cliente::new().salida()[0]);
    for n in 1..=10 {
        let m = AlServidor::Comando {
            numero: n,
            comando: Comando {
                guinada: 1,
                ..Default::default()
            },
        };
        srv.recibir(1, &codificar(&m));
    }
    let mut giros = Vec::new();
    for _ in 0..5 {
        srv.paso();
    }
    for c in &srv.grabacion().comandos {
        giros.push(c[0].guinada);
    }
    // Los 10 giros caben en 4 pasos: el último reúne los que llegaron de más.
    assert_eq!(giros, [1, 1, 1, 7, 0]);
}

#[test]
fn con_la_cola_llena_no_se_pierden_pulsaciones() {
    let mut srv = Servidor::new(config(4));
    srv.conectar(1);
    srv.recibir(1, &Cliente::new().salida()[0]);
    // Cuatro vacíos llenan la cola; luego dispara, suelta, dispara, suelta y dispara.
    let disparos = [0, 0, 0, 0, 1, 0, 1, 0, 1];
    for (n, &d) in disparos.iter().enumerate() {
        let m = AlServidor::Comando {
            numero: n as u32 + 1,
            comando: Comando {
                acciones: if d == 1 { accion::DISPARAR } else { 0 },
                ..Default::default()
            },
        };
        srv.recibir(1, &codificar(&m));
    }
    for _ in 0..disparos.len() {
        srv.paso();
    }
    let mut antes = false;
    let mut pulsaciones = 0;
    for c in &srv.grabacion().comandos {
        let ahora = c[0].tiene(accion::DISPARAR);
        pulsaciones += usize::from(ahora && !antes);
        antes = ahora;
    }
    assert_eq!(pulsaciones, 3, "{:?}", srv.grabacion().comandos);
}

#[test]
fn rechazos() {
    let mut srv = Servidor::new(config(2));
    // Otra versión de la simulación.
    srv.conectar(1);
    srv.recibir(
        1,
        &codificar(&AlServidor::Hola {
            protocolo: net::protocolo::PROTOCOLO,
            simulacion: sim::grabacion::VERSION + 1,
        }),
    );
    let s = srv.salida();
    assert!(matches!(
        decodificar::<AlCliente>(match &s[0] {
            Salida::Mensaje(1, b) => b,
            _ => panic!("{s:?}"),
        }),
        Ok(AlCliente::Rechazo { .. })
    ));
    assert_eq!(s[1], Salida::Cerrar(1));
    // Partida llena.
    for id in 2..=4 {
        srv.conectar(id);
        srv.recibir(id, &Cliente::new().salida()[0]);
    }
    let s = srv.salida();
    assert_eq!(s.last(), Some(&Salida::Cerrar(4)));
    assert_eq!(srv.jugando(), 2);
    // Un mensaje que no se entiende.
    srv.recibir(2, &[0xFF; 3]);
    assert_eq!(srv.salida().last(), Some(&Salida::Cerrar(2)));
    assert_eq!(srv.jugando(), 1);
}

#[test]
fn desincronia() {
    let mut srv = Servidor::new(config(4));
    let mut clientes: Vec<Cliente> = (1..=2).map(|_| Cliente::new()).collect();
    for (i, cl) in clientes.iter_mut().enumerate() {
        srv.conectar(i as Id + 1);
        for b in cl.salida() {
            srv.recibir(i as Id + 1, &b);
        }
    }
    for s in srv.salida() {
        if let Salida::Mensaje(id, b) = s {
            clientes[id as usize - 1].recibir(&b).unwrap();
        }
    }
    for _ in 0..30 {
        srv.paso();
    }
    srv.salida();
    for (i, cl) in clientes.iter_mut().enumerate() {
        cl.huella(30, 0xAB + i as u64);
        for b in cl.salida() {
            srv.recibir(i as Id + 1, &b);
        }
    }
    let sucesos = srv.sucesos();
    assert!(sucesos.contains(&Suceso::Desincronia {
        paso: 30,
        jugadores: [0, 1],
    }));
    for s in srv.salida() {
        if let Salida::Mensaje(id, b) = s {
            clientes[id as usize - 1].recibir(&b).unwrap();
        }
    }
    for cl in &mut clientes {
        assert_eq!(cl.avisos(), [Aviso::Desincronia(30)]);
    }
}
