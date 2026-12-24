//! Un jugador que recorre el nivel para las grabaciones de combate (`replay generar --piloto`): va
//! a los volúmenes en los que los guiones esperan al jugador, del más cercano al más lejano, y
//! dispara a los soldados que ve. No es la IA del juego ni juega bien: solo hace que los guiones
//! creen soldados y que estos peleen, para que la grabación los recorra.

use sim::comando::{Comando, accion};
use sim::escenario::Escenario;
use sim::fijo::Vec3Fx;
use sim::proyectil::Quien;
use sim::trig::ratan2;
use sim::{Mundo, rayo};

/// Distancia a la que dispara a un soldado que ve.
const ALCANCE: i32 = 3000;
/// Giro máximo por paso (unidades de 4096 por vuelta).
const GIRO_MAX: i32 = 96;
/// Pasos sin moverse que da por perdido un volumen.
const ATASCO: u32 = 240;

pub struct Piloto {
    /// Los volúmenes por visitar: número de entidad del guion.
    pendientes: Vec<usize>,
    meta: Option<usize>,
    /// La menor distancia a la meta hasta ahora y los pasos sin acercarse más.
    quieto: (i32, u32),
    paso: u32,
}

impl Piloto {
    /// Los volúmenes del nivel que reaccionan al jugador; los de la salida (los que ganan el nivel)
    /// los deja para el final.
    pub fn new(esc: &Escenario) -> Self {
        let pendientes = esc
            .guion
            .entidades
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.al_entrar_jugador.is_empty())
            .map(|(k, _)| k)
            .collect();
        Self {
            pendientes,
            meta: None,
            quieto: (i32::MAX, 0),
            paso: 0,
        }
    }

    /// El comando del jugador 0 en este paso.
    pub fn comando(&mut self, m: &Mundo, esc: &Escenario) -> Comando {
        self.paso += 1;
        let (Some(j), Some(e)) = (m.jugadores.first(), m.entidad_jugador(0)) else {
            return Comando::default();
        };
        if j.muerte > 0 {
            return Comando::default();
        }
        let yo = [e.pos.x.0 >> 16, e.pos.y.0 >> 16, e.pos.z.0 >> 16];
        let ojo = [yo[0], yo[1] + j.ojo, yo[2]];
        let guinada = e.rot[1].unidades();
        let cabeceo = j.cabeceo.unidades();
        // Un soldado vivo a la vista: se para, apunta al pecho y dispara a golpes.
        if let Some(blanco) = self.blanco(m, esc, ojo) {
            let d = [blanco[0] - ojo[0], blanco[1] - ojo[1], blanco[2] - ojo[2]];
            let llano = ((f64::from(d[0]).powi(2) + f64::from(d[2]).powi(2)).sqrt()) as i32;
            let g = giro(ratan2(d[0], d[2]) - guinada);
            let c = giro(ratan2(-d[1], llano) - cabeceo);
            let apuntado = g.abs() < 24;
            return Comando {
                acciones: if apuntado && self.paso % 2 == 0 {
                    accion::DISPARAR
                } else {
                    0
                },
                guinada: g << 16,
                cabeceo: c << 16,
                ..Comando::default()
            };
        }
        // Si no, hacia el volumen pendiente más cercano, con la vista al frente.
        let llegado = |k: usize| {
            let v = &esc.guion.entidades[k];
            let r = i32::from(v.tam[0]).max(200);
            let d = [i32::from(v.pos[0]) - yo[0], i32::from(v.pos[2]) - yo[2]];
            d[0].abs() < r && d[1].abs() < r
        };
        if let Some(k) = self.meta
            && (llegado(k) || self.quieto.1 > ATASCO)
        {
            self.pendientes.retain(|&p| p != k);
            self.meta = None;
            self.quieto = (i32::MAX, 0);
        }
        if self.meta.is_none() {
            self.meta = self.pendientes.iter().copied().min_by_key(|&k| {
                let p = esc.guion.entidades[k].pos;
                let d = [
                    i64::from(p[0]) - i64::from(yo[0]),
                    i64::from(p[2]) - i64::from(yo[2]),
                ];
                d[0] * d[0] + d[1] * d[1]
            });
        }
        let Some(k) = self.meta else {
            return Comando::default();
        };
        let p = esc.guion.entidades[k].pos;
        // Atascado: no se acerca más a la meta.
        let dist = (i32::from(p[0]) - yo[0])
            .abs()
            .max((i32::from(p[2]) - yo[2]).abs());
        if dist < self.quieto.0 - 50 {
            self.quieto = (dist, 0);
        } else {
            self.quieto.1 += 1;
        }
        let g = giro(ratan2(i32::from(p[0]) - yo[0], i32::from(p[2]) - yo[2]) - guinada);
        // Atascado a medias: de lado un rato para rodear lo que estorba, a un lado y luego al otro.
        let lateral = match self.quieto.1 {
            n if n > ATASCO * 2 / 3 => -127,
            n if n > ATASCO / 3 => 127,
            _ => 0,
        };
        Comando {
            andar: if g.abs() < 400 { 127 } else { 0 },
            lateral,
            guinada: g << 16,
            cabeceo: giro(-cabeceo) << 16,
            ..Comando::default()
        }
    }

    /// El pecho del soldado vivo más cercano que se ve desde `ojo`, a menos de [`ALCANCE`].
    fn blanco(&self, m: &Mundo, esc: &Escenario, ojo: [i32; 3]) -> Option<[i32; 3]> {
        let desde = Vec3Fx::de_unidades(ojo.map(|c| c as i16));
        m.objetivos(esc)
            .into_iter()
            .filter_map(|o| match o.quien {
                Quien::Enemigo(h) => {
                    let en = m.enemigo(h)?;
                    if en.muerto() {
                        return None;
                    }
                    let p = o.piezas.get(7).or(o.piezas.first())?.pos;
                    Some(p.map(i32::from))
                }
                Quien::Jugador(_) | Quien::Muerto(_) => None,
            })
            .filter(|p| {
                let d = [p[0] - ojo[0], p[1] - ojo[1], p[2] - ojo[2]];
                d.iter().all(|c| c.abs() < ALCANCE)
                    && rayo::mundo(esc, desde, Vec3Fx::de_unidades(p.map(|c| c as i16))).is_none()
            })
            .min_by_key(|p| {
                let d = [p[0] - ojo[0], p[2] - ojo[2]];
                i64::from(d[0]).pow(2) + i64::from(d[1]).pow(2)
            })
    }
}

/// Un giro en unidades de 4096 por vuelta, entre −2048 y 2047, recortado a [`GIRO_MAX`].
fn giro(a: i32) -> i32 {
    (((a + 2048).rem_euclid(4096)) - 2048).clamp(-GIRO_MAX, GIRO_MAX)
}
