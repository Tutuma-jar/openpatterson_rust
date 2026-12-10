//! El mundo: todo el estado de la simulación, que avanza un paso con un comando por jugador y se puede
//! guardar, restaurar y comparar por su huella.

use serde::{Deserialize, Serialize};

use crate::colores::ColoresAnimados;
use crate::comando::{Comando, accion};
use crate::entidad::{Entidad, Handle, Tabla};
use crate::fijo::{Angulo, Fx, Vec3Fx};
use crate::rand::Rand;
use crate::trig::{isqrt, rcos, rsin};

/// Velocidad del vuelo, en unidades del mundo por paso (×4 con [`accion::RAPIDO`]); la de la cámara
/// libre del visor.
pub const VELOCIDAD_VUELO: Fx = Fx::ent(24);

/// Límite del cabeceo: algo menos de 90° (1024 unidades), para que la mirada no llegue a la vertical.
pub const CABECEO_MAX: i32 = Angulo::de_unidades(1017).0;

/// Dónde empieza (y reaparece) un jugador.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Inicio {
    pub pos: Vec3Fx,
    pub guinada: Angulo,
    pub cabeceo: Angulo,
}

/// Un jugador: su entidad y lo que es solo suyo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Jugador {
    pub entidad: Handle,
    /// Hacia arriba (+) o abajo (−), limitado a ±[`CABECEO_MAX`]. La guiñada es la `rot[1]` de la
    /// entidad.
    pub cabeceo: Angulo,
    pub inicio: Inicio,
    /// El comando del paso anterior, para saber qué se ha pulsado en este.
    pub previo: Comando,
}

/// Todo el estado de la simulación.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mundo {
    /// Pasos de lógica dados (`g_TickCount`).
    pub paso: u32,
    pub rand: Rand,
    pub entidades: Tabla,
    pub jugadores: Vec<Jugador>,
    pub colores: Option<ColoresAnimados>,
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
        }
    }

    /// Añade un jugador en `inicio`; los jugadores se numeran en el orden en que se añaden.
    pub fn add_jugador(&mut self, inicio: Inicio) -> usize {
        let entidad = self.entidades.crear(Entidad {
            pos: inicio.pos,
            rot: [Angulo(0), inicio.guinada, Angulo(0)],
            modelo: None,
            anim: None,
        });
        self.jugadores.push(Jugador {
            entidad,
            cabeceo: inicio.cabeceo,
            inicio,
            previo: Comando::default(),
        });
        self.jugadores.len() - 1
    }

    /// La entidad del jugador `i`.
    pub fn entidad_jugador(&self, i: usize) -> Option<&Entidad> {
        self.entidades.get(self.jugadores.get(i)?.entidad)
    }

    /// Un paso de lógica con el comando de cada jugador, en el orden de los jugadores; a los que no
    /// tienen les toca el comando vacío.
    pub fn paso(&mut self, comandos: &[Comando]) {
        self.paso = self.paso.wrapping_add(1);
        let mut siguiente = false;
        for (i, j) in self.jugadores.iter_mut().enumerate() {
            let c = comandos.get(i).copied().unwrap_or_default();
            let pulsadas = c.acciones & !j.previo.acciones;
            j.previo = c;
            siguiente |= pulsadas & accion::SIGUIENTE_ANIMACION != 0;
            let Some(e) = self.entidades.get_mut(j.entidad) else {
                continue;
            };
            if pulsadas & accion::REINICIAR != 0 {
                e.pos = j.inicio.pos;
                e.rot[1] = j.inicio.guinada;
                j.cabeceo = j.inicio.cabeceo;
                continue;
            }
            volar(e, &mut j.cabeceo, &c);
        }
        for e in self.entidades.iter_mut() {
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

/// El vuelo de la cámara libre del visor, en punto fijo: gira con el comando y se desplaza a
/// [`VELOCIDAD_VUELO`] hacia donde manda la suma de adelante (con el cabeceo), lado y vertical.
fn volar(e: &mut Entidad, cabeceo: &mut Angulo, c: &Comando) {
    e.rot[1] = e.rot[1].envuelto(c.guinada);
    *cabeceo = Angulo(
        cabeceo
            .0
            .saturating_add(c.cabeceo)
            .clamp(-CABECEO_MAX, CABECEO_MAX),
    );

    let (sy, cy) = (rsin(e.rot[1].unidades()), rcos(e.rot[1].unidades()));
    let (sp, cp) = (rsin(cabeceo.unidades()), rcos(cabeceo.unidades()));
    // Adelante, derecha y arriba en 4.12 (+Y abajo).
    let adelante = [(sy * cp) >> 12, -sp, (cy * cp) >> 12];
    let derecha = [cy, 0, -sy];
    let arriba = [0, -4096, 0];
    let vertical = i32::from(c.tiene(accion::SUBIR)) - i32::from(c.tiene(accion::BAJAR));
    let dir: [i64; 3] = std::array::from_fn(|k| {
        i64::from(adelante[k]) * i64::from(c.andar)
            + i64::from(derecha[k]) * i64::from(c.lateral)
            + i64::from(arriba[k]) * i64::from(vertical * 127)
    });
    let largo = isqrt(dir.iter().map(|d| (d * d) as u64).sum()) as i64;
    if largo == 0 {
        return;
    }
    let v = i64::from(VELOCIDAD_VUELO.0) * if c.tiene(accion::RAPIDO) { 4 } else { 1 };
    let d = dir.map(|k| Fx((v * k / largo) as i32));
    e.pos += Vec3Fx::new(d[0], d[1], d[2]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colores::ColorAnimado;
    use crate::entidad::{Anim, Animacion};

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
                        acciones: (r.rand() as u16) & (r.rand() as u16),
                        andar: r.con_signo(128) as i8,
                        lateral: r.con_signo(128) as i8,
                        guinada: r.con_signo(0x40_0000),
                        cabeceo: r.con_signo(0x20_0000),
                    })
                    .collect()
            })
            .collect()
    }

    fn jugar(m: &mut Mundo, cmds: &[Vec<Comando>]) {
        for c in cmds {
            m.paso(c);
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
        assert_eq!(m.huella(), 0x267F_A631_4D50_D203);
    }

    #[test]
    fn vuelo_como_la_camara_libre() {
        let mut m = mundo(1);
        let p0 = m.entidad_jugador(0).unwrap().pos;
        // Mirando a +Z, adelante 10 pasos: 240 unidades en Z.
        let adelante = Comando {
            andar: 127,
            ..Default::default()
        };
        for _ in 0..10 {
            m.paso(&[adelante]);
        }
        let p = m.entidad_jugador(0).unwrap().pos;
        assert_eq!((p.x, p.y, p.z), (p0.x, p0.y, p0.z + Fx::ent(240)));
        // Subir y rápido: 96 hacia −Y.
        m.paso(&[Comando {
            acciones: accion::SUBIR | accion::RAPIDO,
            ..Default::default()
        }]);
        assert_eq!(m.entidad_jugador(0).unwrap().pos.y, p.y - Fx::ent(96));
        // Girar 90° a la derecha y avanzar: hacia +X.
        m.paso(&[Comando {
            guinada: Angulo::de_unidades(1024).0,
            ..Default::default()
        }]);
        let q = m.entidad_jugador(0).unwrap().pos;
        m.paso(&[adelante]);
        let r = m.entidad_jugador(0).unwrap().pos;
        assert_eq!(r.x - q.x, Fx::ent(24));
        assert_eq!(r.z, q.z);
        // El cabeceo no pasa del límite.
        m.paso(&[Comando {
            cabeceo: Angulo::VUELTA,
            ..Default::default()
        }]);
        assert_eq!(m.jugadores[0].cabeceo.0, CABECEO_MAX);
        // Reiniciar solo al pulsar: mantenido no vuelve a actuar.
        let reiniciar = Comando {
            acciones: accion::REINICIAR,
            andar: 127,
            ..Default::default()
        };
        m.paso(&[reiniciar]);
        assert_eq!(m.entidad_jugador(0).unwrap().pos, p0);
        assert_eq!(m.jugadores[0].cabeceo, Angulo(0));
        m.paso(&[reiniciar]);
        assert_ne!(m.entidad_jugador(0).unwrap().pos, p0);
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
        m.paso(&[]);
        assert_eq!(anim(&m), [(0, 1), (0, 1)]);
        // La pulsa el segundo jugador: cambian todas.
        let sig = Comando {
            acciones: accion::SIGUIENTE_ANIMACION,
            ..Default::default()
        };
        m.paso(&[Comando::default(), sig]);
        assert_eq!(anim(&m), [(1, 0), (1, 0)]);
        m.paso(&[Comando::default(), sig]);
        assert_eq!(anim(&m), [(1, 1), (1, 1)]);
    }
}
