//! Recogibles (`pickup.c`): munición, salud y los de mensaje. Se cogen al tocarlos (su esfera de
//! límites contra la del jugador) y desaparecen; los enemigos sueltan el suyo al morir
//! (`Pickup_Drop`).

use serde::{Deserialize, Serialize};

use crate::armas::VIDA_MAX;
use crate::escenario::Escenario;
use crate::fijo::{Angulo, Fx, Vec3Fx};
use crate::jugador::Jugador;
use crate::mundo::Mundo;
use crate::objetos::CENTRO_DE_PIE;

/// Qué da una clase de recogible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Efecto {
    /// Salud, 16.16 (`HealthPickup_Init`).
    Salud(i32),
    /// Munición del arma de ese tipo ([`crate::armas::tipo`]); la cantidad es la del recogible.
    Municion(u8),
    /// Manda un mensaje a los guiones (`MsgPickup_OnTouch`): sin guiones, solo desaparece.
    Mensaje,
}

/// Una clase de recogible (`g_PickupKinds`), con la esfera de límites de su modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaseRecogible {
    /// Tipo de la entidad (hash), el de `EntityDefPickup.kind` y `dropKind`.
    pub tipo: u32,
    /// Id de su `ObjDef`, si tiene.
    pub modelo: Option<u32>,
    pub efecto: Efecto,
    /// Centro de la esfera de límites sobre su origen (`boundLocal`) y su radio (`boundRadius`).
    pub centro: [i16; 3],
    pub radio: i32,
}

/// La salud de la cantimplora, el botiquín y el botiquín grande.
pub const SALUD: [i32; 3] = [0xD_0000, 0x20_0000, 0x40_0000];
/// A menos de esto del suelo, el recogible se posa en él (`Pickup_Create`).
const POSARSE: i32 = 55;
/// Pasos que se ve el aviso de lo cogido (`Text_AddFading(…, 0x28, …)`, en los que su color sube 11
/// pasos y se queda): `Text_Update` lo descuenta ya en el paso en que se coge y lo quita al llegar a
/// 0, así que se ve 39.
pub const PASOS_AVISO: u16 = 0x28 - 1;

/// Un recogible en el mundo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Recogible {
    /// Índice de su clase en [`Escenario::recogibles`].
    pub clase: u8,
    pub pos: Vec3Fx,
    pub rot: [Angulo; 3],
    /// Munición que da (la de la entidad, `Pickup_InitAmount`).
    pub cantidad: u8,
    /// La entidad de la escena de la que nació, si nació de una (`Obj.entity`).
    pub entidad: Option<u16>,
    /// El modelo con el que se dibuja y del que sale su esfera, si no es el de su clase: el del arma
    /// que suelta un soldado (`Pickup_Drop`).
    #[serde(default)]
    pub modelo: Option<u32>,
}

/// Lo último que cogió un jugador, para el aviso del HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Aviso {
    /// Índice de la clase de recogible.
    pub clase: u8,
    /// Pasos desde que lo cogió.
    pub pasos: u16,
}

impl Escenario {
    /// El índice de la clase de recogible de tipo `tipo` (`Pickup_FindKind`).
    pub fn clase_recogible(&self, tipo: u32) -> Option<u8> {
        self.recogibles
            .iter()
            .position(|c| c.tipo == tipo)
            .map(|i| i as u8)
    }
}

impl Mundo {
    /// Pone un recogible de la clase `clase` (`Pickup_Create`): a menos de 55 del suelo, se posa.
    pub fn poner_recogible(
        &mut self,
        esc: &Escenario,
        clase: u8,
        mut pos: Vec3Fx,
        rot: [Angulo; 3],
        cantidad: u8,
    ) {
        if usize::from(clase) >= esc.recogibles.len() {
            return;
        }
        if let Some(s) = crate::suelo::suelo(esc, pos)
            && ((pos.y.0 >> 16) - s.altura).abs() < POSARSE
        {
            pos.y = Fx::ent(s.altura);
        }
        self.recogibles.push(Recogible {
            clase,
            pos,
            rot,
            cantidad,
            entidad: None,
            modelo: None,
        });
    }

    /// Lo que suelta un enemigo (`Pickup_Drop`) o un objeto (`Pickup_DropFromProp`), con el modelo
    /// `modelo` si no es el de su clase.
    pub(crate) fn soltar(
        &mut self,
        esc: &Escenario,
        tipo: u32,
        pos: Vec3Fx,
        rot: [Angulo; 3],
        cantidad: u8,
        modelo: Option<u32>,
    ) {
        if let Some(c) = esc.clase_recogible(tipo) {
            let n = self.recogibles.len();
            self.poner_recogible(esc, c, pos, rot, cantidad);
            if let Some(r) = self.recogibles.get_mut(n) {
                r.modelo = modelo;
            }
        }
    }

    /// Los recogibles que tocan los jugadores, en el orden de los jugadores. Muerto, solo los de
    /// mensaje, que no miran quién los toca (`MsgPickup_OnTouch`).
    pub(crate) fn recoger(&mut self, esc: &Escenario) {
        for i in 0..self.jugadores.len() {
            let j = &self.jugadores[i];
            if j.vuelo {
                continue;
            }
            let muerto = j.muerte > 0;
            let radio_limites = j.armas.radio_limites;
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            let alto = if j.agachado { 0 } else { CENTRO_DE_PIE };
            let centro = [e.pos.x.0 >> 16, (e.pos.y.0 >> 16) + alto, e.pos.z.0 >> 16];
            let mut k = 0;
            while k < self.recogibles.len() {
                let r = &self.recogibles[k];
                let Some(c) = esc
                    .recogibles
                    .get(usize::from(r.clase))
                    .filter(|c| !muerto || c.efecto == Efecto::Mensaje)
                else {
                    k += 1;
                    continue;
                };
                // La esfera del modelo con el que se creó.
                let (cr, radio) = r
                    .modelo
                    .and_then(|m| esc.armas_enemigo.iter().find(|w| w.modelo == m))
                    .and_then(|w| w.limites)
                    .unwrap_or((c.centro, c.radio));
                let p = [
                    (r.pos.x.0 >> 16) + i32::from(cr[0]),
                    (r.pos.y.0 >> 16) + i32::from(cr[1]),
                    (r.pos.z.0 >> 16) + i32::from(cr[2]),
                ];
                let d: i64 = (0..3).map(|q| i64::from(p[q] - centro[q]).pow(2)).sum();
                let s = i64::from(radio_limites + radio);
                if d < s * s && coger(&mut self.jugadores[i], esc, r.clase, c.efecto, r.cantidad) {
                    let r = self.recogibles.remove(k);
                    // Su entidad queda sin objeto (`Obj_Delete` quita `ENT_SPAWNED`): otro `Spawn`
                    // la vuelve a crear.
                    if let Some(c) = r
                        .entidad
                        .and_then(|e| self.guiones.creadas.get_mut(usize::from(e)))
                    {
                        *c = false;
                    }
                    // La cantimplora y los botiquines (`HealthPickup_OnTouch`) y la munición
                    // (`Pickup_OnTouch`) suenan desde el jugador.
                    let sonido = match c.efecto {
                        Efecto::Salud(v) if v == SALUD[0] => Some((0x1F, 0x2_0000)),
                        Efecto::Salud(_) => Some((0x1E, 0x2_0000)),
                        Efecto::Municion(_) => Some((crate::sonido::snd0::MUNICION, 0x1_0000)),
                        Efecto::Mensaje => None,
                    };
                    let h = self.jugadores[i].entidad;
                    let pos = self.entidades.get(h).map_or(r.pos, |e| e.pos);
                    if let Some((n, v)) = sonido {
                        let s = crate::sonido::Sonido::new(0, n, Some(h), pos, v);
                        self.sonar(esc, s.tono(0x1_0000, 0x3333));
                    }
                    // Y la recarga del arma que la usa (`Player_AddAmmo`), de su banco o del de su
                    // modelo.
                    if let Efecto::Municion(t) = c.efecto
                        && let Some(d) = esc.armas.iter().find(|d| d.tipo == t)
                        && d.sonido_recarga[0] >= 0
                    {
                        let [n, banco] = d.sonido_recarga;
                        let banco = crate::sonido::banco(i32::from(banco), d.banco);
                        let actual = self.jugadores[i].armas.arma(&esc.armas);
                        let banderas = actual.map_or(0, |a| ((a.banderas >> 3) & 2) as u8);
                        let s = crate::sonido::Sonido::new(banco, n, Some(h), pos, 0x1_0000);
                        self.sonar(esc, s.tono(0x7FFF, 0).banderas(banderas));
                    }
                    // `MsgPickup_OnTouch`: los de las clases 15 a 19 mandan su mensaje. Divergencia:
                    // el emisor es su entidad, no el objeto del recogible, que aquí no existe.
                    if c.efecto == Efecto::Mensaje
                        && let Some(&m) = usize::from(r.clase)
                            .checked_sub(15)
                            .and_then(|n| crate::guion::msg::RECOGIBLES.get(n))
                    {
                        self.mandar(esc, m, None, r.entidad, None, None);
                    }
                } else {
                    k += 1;
                }
            }
        }
    }
}

/// El jugador toca un recogible (`HealthPickup_OnTouch`, `Pickup_OnTouch`, `MsgPickup_OnTouch`):
/// devuelve si lo coge.
fn coger(j: &mut Jugador, esc: &Escenario, clase: u8, efecto: Efecto, cantidad: u8) -> bool {
    match efecto {
        Efecto::Salud(s) => {
            // Con la salud llena no se coge.
            if j.vida == VIDA_MAX {
                return false;
            }
            j.vida = j.vida.saturating_add(s).min(VIDA_MAX);
        }
        Efecto::Municion(t) => {
            // En la ranura de su arma, si no está llena; sin ranura para el arma, se queda.
            let Some(r) = esc.armas.iter().position(|d| d.tipo == t) else {
                return false;
            };
            let a = &mut j.armas;
            if a.municion
                .get(r)
                .zip(a.municion_max.get(r))
                .is_none_or(|(m, x)| m >= x)
            {
                return false;
            }
            a.sumar_municion(r, i16::from(cantidad));
        }
        Efecto::Mensaje => return true,
    }
    j.aviso = Some(Aviso { clase, pasos: 0 });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::armas::tipo;
    use crate::comando::Comando;
    use crate::jugador::Inicio;
    use crate::suelo::pruebas::{suelo_plano, zona};

    fn escenario() -> Escenario {
        let clase = |tipo, efecto| ClaseRecogible {
            tipo,
            modelo: None,
            efecto,
            centro: [0, -20, 0],
            radio: 30,
        };
        Escenario {
            zonas: vec![zona(
                [-5000, -5000, 5000, 5000],
                &suelo_plano(-5000, -5000, 5000, 5000, 0),
            )],
            armas: crate::armas::pruebas::ranuras(),
            recogibles: vec![
                clase(0x10, Efecto::Salud(SALUD[0])),
                clase(0x11, Efecto::Municion(tipo::GARAND)),
                clase(0x12, Efecto::Mensaje),
            ],
            ..Default::default()
        }
    }

    fn mundo(esc: &Escenario) -> Mundo {
        let mut m = Mundo::new(1);
        m.add_jugador(Inicio {
            pos: Vec3Fx::de_unidades([0, 0, 0]),
            guinada: Angulo(0),
            cabeceo: Angulo(0),
        });
        m.paso(esc, &[Comando::default()]);
        m
    }

    #[test]
    fn la_salud_no_se_coge_llena() {
        let esc = escenario();
        let mut m = mundo(&esc);
        m.poner_recogible(
            &esc,
            0,
            Vec3Fx::de_unidades([0, -30, 50]),
            [Angulo(0); 3],
            0,
        );
        // Se posa en el suelo.
        assert_eq!(m.recogibles[0].pos.y, Fx::CERO);
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.recogibles.len(), 1);
        m.jugadores[0].vida = VIDA_MAX - 0x8_0000;
        m.paso(&esc, &[Comando::default()]);
        assert!(m.recogibles.is_empty());
        assert_eq!(m.jugadores[0].vida, VIDA_MAX);
        assert_eq!(m.jugadores[0].aviso.map(|a| a.clase), Some(0));
    }

    #[test]
    fn la_municion_se_suma_hasta_el_tope() {
        let esc = escenario();
        let mut m = mundo(&esc);
        // Lejos, no se coge.
        m.poner_recogible(
            &esc,
            1,
            Vec3Fx::de_unidades([0, 0, 1000]),
            [Angulo(0); 3],
            8,
        );
        m.poner_recogible(&esc, 1, Vec3Fx::de_unidades([0, 0, 0]), [Angulo(0); 3], 8);
        let r = esc
            .armas
            .iter()
            .position(|d| d.tipo == tipo::GARAND)
            .unwrap();
        let antes = m.jugadores[0].armas.municion[r];
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.recogibles.len(), 1);
        let ahora = m.jugadores[0].armas.municion[r] + m.jugadores[0].armas.cargador[r];
        assert_eq!(ahora, antes.max(0) + 8);
        // Llena (y con el cargador sin vaciar, para que no recargue), no se coge.
        m.jugadores[0].armas.municion[r] = m.jugadores[0].armas.municion_max[r];
        m.jugadores[0].armas.cargador[r] = 1;
        m.recogibles[0].pos = Vec3Fx::CERO;
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.recogibles.len(), 1);
    }

    #[test]
    fn el_de_mensaje_desaparece() {
        let esc = escenario();
        let mut m = mundo(&esc);
        m.poner_recogible(&esc, 2, Vec3Fx::CERO, [Angulo(0); 3], 0);
        m.paso(&esc, &[Comando::default()]);
        assert!(m.recogibles.is_empty());
        assert_eq!(m.jugadores[0].aviso, None);
    }
}
