//! El mundo: todo el estado de la simulación, que avanza un paso con un comando por jugador y se puede
//! guardar, restaurar y comparar por su huella.

use serde::{Deserialize, Serialize};

use crate::colores::ColoresAnimados;
use crate::comando::{Comando, accion};
use crate::entidad::{Entidad, Tabla};
use crate::escenario::Escenario;
use crate::fijo::Angulo;
use crate::fijo::Vec3Fx;
use crate::jugador::{Inicio, Jugador};
use crate::objetos;
use crate::proyectil::{Explosion, Marcas, Proyectil};
use crate::rand::Rand;
use crate::recogible::Recogible;

/// Todo el estado de la simulación.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mundo {
    /// Pasos de lógica dados (`g_TickCount`).
    pub paso: u32,
    pub rand: Rand,
    pub entidades: Tabla,
    pub jugadores: Vec<Jugador>,
    pub colores: Option<ColoresAnimados>,
    pub proyectiles: Vec<Proyectil>,
    pub explosiones: Vec<Explosion>,
    pub marcas: Marcas,
    pub recogibles: Vec<Recogible>,
}

impl Mundo {
    /// Un mundo vacío con el generador sembrado con `semilla`.
    pub fn new(semilla: u32) -> Self {
        Self {
            paso: 0,
            rand: Rand::new(semilla),
            entidades: Tabla::default(),
            jugadores: Vec::new(),
            colores: None,
            proyectiles: Vec::new(),
            explosiones: Vec::new(),
            marcas: Marcas::default(),
            recogibles: Vec::new(),
        }
    }

    /// Añade un jugador en `inicio`; los jugadores se numeran en el orden en que se añaden.
    pub fn add_jugador(&mut self, inicio: Inicio) -> usize {
        let entidad = self.entidades.crear(Entidad {
            pos: inicio.pos,
            rot: [Angulo(0), inicio.guinada, Angulo(0)],
            modelo: None,
            anim: None,
            blanco: None,
        });
        self.jugadores.push(Jugador::new(entidad, inicio));
        self.jugadores.len() - 1
    }

    /// La entidad del jugador `i`.
    pub fn entidad_jugador(&self, i: usize) -> Option<&Entidad> {
        self.entidades.get(self.jugadores.get(i)?.entidad)
    }

    /// Un paso de lógica en el escenario `esc` con el comando de cada jugador, en el orden de los
    /// jugadores; a los que no tienen les toca el comando vacío. Si hay más comandos que jugadores,
    /// los que faltan entran antes del paso, cada uno en su inicio del escenario: así un jugador que
    /// se une a la partida ya empezada queda en la grabación sin nada más que su comando.
    pub fn paso(&mut self, esc: &Escenario, comandos: &[Comando]) {
        while self.jugadores.len() < comandos.len() {
            let j = self.jugadores.len();
            self.add_jugador(esc.inicio(j));
        }
        self.paso = self.paso.wrapping_add(1);
        let mut siguiente = false;
        let mut antes = Vec::with_capacity(self.jugadores.len());
        let mut disparos = Vec::new();
        for (i, j) in self.jugadores.iter_mut().enumerate() {
            let c = comandos.get(i).copied().unwrap_or_default();
            let pulsadas = c.acciones & !j.previo.acciones;
            j.previo = c;
            siguiente |= pulsadas & accion::SIGUIENTE_ANIMACION != 0;
            let Some(e) = self.entidades.get_mut(j.entidad) else {
                antes.push(Vec3Fx::CERO);
                continue;
            };
            antes.push(e.pos);
            if let Some(d) = j.paso(esc, e, &c, pulsadas, &mut self.rand) {
                disparos.push((i, d));
            }
            // Apoyado solo hasta la pasada de choques siguiente, que lo vuelve a poner si sigue encima.
            j.sobre = false;
        }
        self.choques(esc, &antes);
        for (i, d) in disparos {
            self.disparar(esc, i, d);
        }
        self.paso_proyectiles(esc);
        // Lo que sueltan los enemigos que acaban de morir.
        let mut sueltos = Vec::new();
        for e in self.entidades.iter_mut() {
            if let Some(b) = &mut e.blanco
                && b.muerto
                && b.suelta != 0
            {
                sueltos.push((b.suelta, e.pos, b.cantidad));
                b.suelta = 0;
            }
        }
        for (tipo, pos, cantidad) in sueltos {
            self.soltar(esc, tipo, pos, cantidad);
        }
        self.recoger(esc);
        for e in self.entidades.iter_mut() {
            // Un blanco muerto se queda en su última pose.
            if e.blanco.is_some_and(|b| b.muerto) {
                continue;
            }
            if let Some(a) = &mut e.anim {
                if siguiente {
                    a.siguiente();
                } else {
                    a.avanzar();
                }
            }
        }
        if let Some(c) = &mut self.colores {
            c.paso();
        }
    }

    /// La pasada de choques después de mover a todos (`Obj_CollideAll`): cada jugador con los que le
    /// siguen y con las cajas de los objetos. Los que vuelan no chocan.
    fn choques(&mut self, esc: &Escenario, antes: &[Vec3Fx]) {
        let datos: Vec<Option<([i16; 3], Vec3Fx)>> = self
            .jugadores
            .iter()
            .map(|j| {
                let e = self.entidades.get(j.entidad)?;
                (!j.vuelo).then(|| (objetos::limites(j, e), e.pos))
            })
            .collect();
        for i in 0..self.jugadores.len() {
            let Some((centro, _)) = datos[i] else {
                continue;
            };
            for k in i + 1..self.jugadores.len() {
                let Some((otro, _)) = datos[k] else {
                    continue;
                };
                if !objetos::se_tocan(centro, objetos::RADIO_LIMITES, otro, objetos::RADIO_LIMITES)
                {
                    continue;
                }
                let (pi, pk) = (self.pos_jugador(i), self.pos_jugador(k));
                objetos::apartar(&mut self.jugadores[i], pi, pk);
                objetos::apartar(&mut self.jugadores[k], pk, pi);
            }
            let j = &mut self.jugadores[i];
            let Some(e) = self.entidades.get_mut(j.entidad) else {
                continue;
            };
            for caja in &esc.cajas {
                objetos::chocar(caja, j, e, centro, antes[i]);
            }
        }
    }

    fn pos_jugador(&self, i: usize) -> Vec3Fx {
        self.entidad_jugador(i).map_or(Vec3Fx::CERO, |e| e.pos)
    }

    /// El estado serializado.
    pub fn guardar(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("serializar en memoria no falla")
    }

    /// Un estado de [`Mundo::guardar`].
    pub fn cargar(bytes: &[u8]) -> Result<Self, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    /// La huella del estado.
    pub fn huella(&self) -> u64 {
        crate::hash::fnv1a(&self.guardar())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colores::ColorAnimado;
    use crate::entidad::{Anim, Animacion};
    use crate::fijo::{Fx, Vec3Fx};
    use crate::jugador::CABECEO_MAX;
    use crate::suelo::pruebas::{suelo_plano, zona};

    /// Un suelo a 0 de −3000 a 3000 en x y z.
    pub fn escenario() -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-3000, -3000, 3000, 3000],
                &suelo_plano(-3000, -3000, 3000, 3000, 0),
            )],
            ..Default::default()
        }
    }

    /// Un paso en [`escenario`].
    fn paso(m: &mut Mundo, c: &[Comando]) {
        m.paso(&escenario(), c);
    }

    /// Un mundo de prueba: `n` jugadores, dos entidades animadas y colores animados.
    fn mundo(n: usize) -> Mundo {
        let mut m = Mundo::new(1234);
        for i in 0..n {
            m.add_jugador(Inicio {
                pos: Vec3Fx::de_unidades([100 * i as i16, -200, 300]),
                guinada: Angulo::de_unidades(512 * i as i32),
                cabeceo: Angulo(0),
            });
        }
        for (k, largos) in [[10u16, 7], [3, 25]].into_iter().enumerate() {
            m.entidades.crear(Entidad {
                pos: Vec3Fx::de_unidades([k as i16, 0, 0]),
                rot: [Angulo(0); 3],
                modelo: Some(k as u32),
                anim: Some(Anim {
                    animaciones: largos
                        .iter()
                        .enumerate()
                        .map(|(i, &f)| Animacion {
                            numero: i as u16,
                            fotogramas: f,
                        })
                        .collect(),
                    actual: 0,
                    fotograma: 0,
                }),
                blanco: None,
            });
        }
        m.colores = Some(ColoresAnimados {
            lista: vec![ColorAnimado {
                colores: vec![0x0300_00FF, 0x0500_FF00],
                indice: 0,
                color: 0,
                contador: 1,
            }],
        });
        m
    }

    /// Comandos pseudoaleatorios de `n` jugadores para `pasos` pasos.
    fn comandos(n: usize, pasos: usize, semilla: u32) -> Vec<Vec<Comando>> {
        let mut r = Rand::new(semilla);
        (0..pasos)
            .map(|_| {
                (0..n)
                    .map(|_| Comando {
                        // Sin VOLAR ni REINICIAR, casi nunca.
                        acciones: (r.rand() as u16)
                            & (r.rand() as u16)
                            & !(accion::VOLAR | accion::REINICIAR),
                        andar: [127, -127, 0, r.con_signo(128) as i8][r.hasta(4) as usize],
                        lateral: [127, -127, 0, r.con_signo(128) as i8][r.hasta(4) as usize],
                        girar: [127, -127, 0, 0][r.hasta(4) as usize],
                        mirar: [127, -127, 0, 0][r.hasta(4) as usize],
                        guinada: r.con_signo(0x40_0000),
                        cabeceo: r.con_signo(0x20_0000),
                    })
                    .collect()
            })
            .collect()
    }

    fn jugar(m: &mut Mundo, cmds: &[Vec<Comando>]) {
        for c in cmds {
            paso(m, c);
        }
    }

    #[test]
    fn mismas_entradas_mismo_resultado() {
        for n in [1, 4] {
            let cmds = comandos(n, 300, 99);
            let (mut a, mut b) = (mundo(n), mundo(n));
            jugar(&mut a, &cmds);
            jugar(&mut b, &cmds);
            assert_eq!(a, b);
            assert_eq!(a.huella(), b.huella());
            assert_eq!(a.paso, 300);
            // Otras entradas, otro resultado.
            let mut c = mundo(n);
            jugar(&mut c, &comandos(n, 300, 100));
            assert_ne!(a.huella(), c.huella());
        }
    }

    #[test]
    fn guardar_y_seguir() {
        let cmds = comandos(4, 200, 5);
        let mut a = mundo(4);
        jugar(&mut a, &cmds[..100]);
        let guardado = a.guardar();
        jugar(&mut a, &cmds[100..]);
        let mut b = Mundo::cargar(&guardado).expect("cargar");
        jugar(&mut b, &cmds[100..]);
        assert_eq!(a, b);
    }

    /// Si cambia, algo ha cambiado el resultado de la simulación: si es a propósito, se actualiza.
    #[test]
    fn huella_dorada() {
        let mut m = mundo(2);
        jugar(&mut m, &comandos(2, 500, 7));
        assert_eq!(m.huella(), 0xA9F6_D27B_EF6A_343B);
    }

    #[test]
    fn vuelo_como_la_camara_libre() {
        let mut m = mundo(1);
        let p0 = m.entidad_jugador(0).unwrap().pos;
        paso(
            &mut m,
            &[Comando {
                acciones: accion::VOLAR,
                ..Default::default()
            }],
        );
        assert!(m.jugadores[0].vuelo);
        assert_eq!(m.entidad_jugador(0).unwrap().pos, p0);
        // Mirando a +Z, adelante 10 pasos: 240 unidades en Z.
        let adelante = Comando {
            andar: 127,
            ..Default::default()
        };
        for _ in 0..10 {
            paso(&mut m, &[adelante]);
        }
        let p = m.entidad_jugador(0).unwrap().pos;
        assert_eq!((p.x, p.y, p.z), (p0.x, p0.y, p0.z + Fx::ent(240)));
        // Subir y rápido: 96 hacia −Y.
        paso(
            &mut m,
            &[Comando {
                acciones: accion::SUBIR | accion::RAPIDO,
                ..Default::default()
            }],
        );
        assert_eq!(m.entidad_jugador(0).unwrap().pos.y, p.y - Fx::ent(96));
        // Girar 90° a la derecha y avanzar: hacia +X.
        paso(
            &mut m,
            &[Comando {
                guinada: Angulo::de_unidades(1024).0,
                ..Default::default()
            }],
        );
        let q = m.entidad_jugador(0).unwrap().pos;
        paso(&mut m, &[adelante]);
        let r = m.entidad_jugador(0).unwrap().pos;
        assert_eq!(r.x - q.x, Fx::ent(24));
        assert_eq!(r.z, q.z);
        // El cabeceo no pasa del límite.
        paso(
            &mut m,
            &[Comando {
                cabeceo: Angulo::VUELTA,
                ..Default::default()
            }],
        );
        assert_eq!(m.jugadores[0].cabeceo.0, CABECEO_MAX);
        // Reiniciar solo al pulsar: mantenido no vuelve a actuar.
        let reiniciar = Comando {
            acciones: accion::REINICIAR | accion::VOLAR,
            andar: 127,
            ..Default::default()
        };
        paso(&mut m, &[reiniciar]);
        assert_eq!(m.entidad_jugador(0).unwrap().pos, p0);
        assert_eq!(m.jugadores[0].cabeceo, Angulo(0));
        paso(&mut m, &[reiniciar]);
        assert_ne!(m.entidad_jugador(0).unwrap().pos, p0);
        // Al salir del vuelo, cae al suelo.
        for _ in 0..40 {
            paso(&mut m, &[Comando::default()]);
        }
        assert!(m.jugadores[0].vuelo);
        paso(
            &mut m,
            &[Comando {
                acciones: accion::VOLAR,
                ..Default::default()
            }],
        );
        for _ in 0..40 {
            paso(&mut m, &[Comando::default()]);
        }
        assert!(m.jugadores[0].en_suelo);
        assert_eq!(m.entidad_jugador(0).unwrap().pos.y, Fx::CERO);
    }

    #[test]
    fn entra_un_jugador_con_su_comando() {
        let mut esc = escenario();
        esc.inicios = vec![
            Inicio::default(),
            Inicio {
                pos: Vec3Fx::de_unidades([500, 0, 0]),
                guinada: Angulo::de_unidades(1024),
                cabeceo: Angulo(0),
            },
        ];
        let mut m = mundo(1);
        let quieto = Comando::default();
        m.paso(&esc, &[quieto]);
        assert_eq!(m.jugadores.len(), 1);
        // Llegan dos comandos más: entran el 1 en su inicio y el 2 en el del 0, y ya dan su paso.
        let adelante = Comando {
            andar: 127,
            ..Default::default()
        };
        m.paso(&esc, &[quieto, quieto, adelante]);
        assert_eq!(m.jugadores.len(), 3);
        let e1 = m.entidad_jugador(1).unwrap();
        assert_eq!(
            (e1.pos.x, e1.rot[1]),
            (Fx::ent(500), Angulo::de_unidades(1024))
        );
        assert_eq!(m.jugadores[2].inicio, Inicio::default());
        assert!(m.entidad_jugador(2).unwrap().pos.z > Fx::CERO);
        // Con menos comandos no sale nadie: los que faltan reciben el vacío.
        m.paso(&esc, &[quieto]);
        assert_eq!(m.jugadores.len(), 3);
        // Lo mismo que si hubieran estado desde el principio en la grabación.
        let mut otro = mundo(1);
        otro.paso(&esc, &[quieto]);
        otro.paso(&esc, &[quieto, quieto, adelante]);
        otro.paso(&esc, &[quieto]);
        assert_eq!(m.huella(), otro.huella());
    }

    #[test]
    fn siguiente_animacion_al_pulsar() {
        let mut m = mundo(2);
        let anim = |m: &Mundo| -> Vec<(u16, u16)> {
            m.entidades
                .iter()
                .filter_map(|(_, e)| e.anim.as_ref().map(|a| (a.numero(), a.fotograma)))
                .collect()
        };
        paso(&mut m, &[]);
        assert_eq!(anim(&m), [(0, 1), (0, 1)]);
        // La pulsa el segundo jugador: cambian todas.
        let sig = Comando {
            acciones: accion::SIGUIENTE_ANIMACION,
            ..Default::default()
        };
        paso(&mut m, &[Comando::default(), sig]);
        assert_eq!(anim(&m), [(1, 0), (1, 0)]);
        paso(&mut m, &[Comando::default(), sig]);
        assert_eq!(anim(&m), [(1, 1), (1, 1)]);
    }
}
