//! La alarma (`Alarm_Create`, `Alarm_Update`, `Alarm_Start`, `AnimCmd_Alarm`; `prop.c` y
//! `anim_cmd.c`). La enciende un guion (`Level_SetState` 4, con el id del punto) o un soldado (orden
//! 73, con su índice): los demás soldados reciben `REQ_ALARM`, los objetos de la entidad del punto
//! emiten `MSG_ALARM` y suena la sirena, que se repite poco después de acabar cada toque. Calla a los
//! 0x708 pasos, al morir la entidad que nombra su punto o cuando un guion la vuelve a pedir.

use serde::{Deserialize, Serialize};

use crate::entidad::Handle;
use crate::escenario::{ClaseActor, Escenario};
use crate::fijo::Vec3Fx;
use crate::mundo::Mundo;
use crate::sonido::{Sonido, voz};

/// Lo que dura como mucho (`frames > 0x708`: 60 s).
pub const PASOS: u16 = 0x708;
/// Lo que espera la sirena tras acabar cada toque: 10 VSync (`interval`), 5 pasos.
pub const INTERVALO: u32 = 5;
/// La sirena de `Alarm_Start` (banco 0) y el aviso al encenderla (`SND0_CLICK`).
const SIRENA: i16 = 0x2C;
const AVISO: i16 = 0x13;

/// La alarma que suena (`AlarmCtl`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Alarma {
    /// El índice del punto de la escena (`g_AlarmPoint`).
    pub punto: usize,
    /// Pasos que lleva (`frames`).
    pub pasos: u16,
    /// El toque, con su voz para callarla ([`Mundo::bucles`]).
    pub sonido: Sonido,
    /// El paso en que acaba el toque en curso (ninguno: aún no ha sonado) y el del siguiente toque
    /// cuando ya está programado (`armed`, `nextTime`).
    pub fin: Option<u32>,
    pub siguiente: Option<u32>,
}

/// Lo que pide la orden 73 de un soldado: el índice del punto y el sonido (banco −1, el del modelo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PideAlarma {
    pub punto: i32,
    pub muestra: i32,
    pub tono: [i32; 2],
    pub volumen: [i32; 2],
    pub banco: i32,
}

impl Mundo {
    /// Si ha muerto la entidad que nombra el punto `k` (la de su punto, con su `var5` igual al id del
    /// punto): la alarma ya no suena (`ENT_DEAD`).
    fn punto_caido(&self, esc: &Escenario, k: usize) -> bool {
        let Some(p) = esc.puntos.get(k) else {
            return true;
        };
        let Ok(ent) = u16::try_from(p.entidad) else {
            return false;
        };
        let nombra = esc
            .guion
            .entidades
            .get(usize::from(ent))
            .is_some_and(|d| d.var5 == p.id as i16);
        nombra && self.muertas(esc).contains(&ent)
    }

    /// Las entidades muertas (`ENT_DEAD`): las de los soldados, perros y objetos que se borraron
    /// muertos ([`Self::marcar_muerta`]) y las de los objetos rotos que siguen ahí (divergencia: sus
    /// programas, que en el original los acaban borrando, aquí no lo hacen).
    pub(crate) fn muertas(&self, esc: &Escenario) -> Vec<u16> {
        let objetos = self
            .objetos
            .iter()
            .filter(|o| o.muerto)
            .filter_map(|o| esc.objetos.get(usize::from(o.def)).map(|d| d.entidad));
        self.muertas.iter().copied().chain(objetos).collect()
    }

    /// Antes de borrar el objeto `h`: si es un soldado, un perro o un objeto muerto, su entidad queda
    /// muerta (`Enemy_OnDelete`, `Obj_Delete`) para el resto de la vida.
    pub(crate) fn marcar_muerta(&mut self, esc: &Escenario, h: Handle) {
        let soldado = self
            .enemigos
            .iter()
            .find(|e| e.entidad == h && e.muerto())
            .and_then(|e| esc.soldados.get(usize::from(e.def)).map(|d| d.entidad));
        let objeto = self
            .objetos
            .iter()
            .find(|o| o.entidad == h && o.muerto)
            .and_then(|o| esc.objetos.get(usize::from(o.def)).map(|d| d.entidad));
        for e in soldado.into_iter().chain(objeto) {
            if !self.muertas.contains(&e) {
                self.muertas.push(e);
            }
        }
    }

    /// `Alarm_Start`: la alarma del último punto con el id `id`, con la sirena. Si ya suena una, la
    /// acaba en el paso siguiente.
    pub(crate) fn alarma_de_guion(&mut self, esc: &Escenario, id: i32) {
        let Some(k) = esc.puntos.iter().rposition(|p| p.id == id) else {
            return;
        };
        if self.punto_caido(esc, k) {
            return;
        }
        if self.alarma != -1 {
            if let Some(a) = &mut self.sirena {
                a.pasos = PASOS + 1;
            }
            return;
        }
        let p = PideAlarma {
            punto: k as i32,
            muestra: i32::from(SIRENA),
            tono: [0x8000, 0],
            volumen: [0x2_0000, 0],
            banco: 0,
        };
        self.encender_alarma(esc, p, None);
    }

    /// `AnimCmd_Alarm`: la alarma que pide el soldado `quien`, si no suena ninguna.
    pub(crate) fn alarma_de_soldado(&mut self, esc: &Escenario, p: PideAlarma, quien: Handle) {
        if self.alarma < 0 {
            self.encender_alarma(esc, p, Some(quien));
        }
    }

    /// `Alarm_Create` y lo que sigue: la sirena (el tono, el de la misión), el aviso, `REQ_ALARM` a los
    /// soldados vivos (salvo quien la da) y `MSG_ALARM` de los objetos de la entidad del punto.
    fn encender_alarma(&mut self, esc: &Escenario, p: PideAlarma, quien: Option<Handle>) {
        let Ok(punto) = usize::try_from(p.punto) else {
            return;
        };
        let tono = match esc.mision {
            4 | 8 | 9 => 0x1_0000,
            3 if esc.nivel != 1 => 0x1_0000,
            2 | 3 | 5 => 0x8000,
            _ => p.tono[0],
        };
        let (Ok(banco), Ok(muestra)) = (i16::try_from(p.banco), i16::try_from(p.muestra)) else {
            return;
        };
        let id = self.siguiente_bucle;
        self.siguiente_bucle = self.siguiente_bucle.checked_add(1).unwrap_or(1);
        self.bucles.push(id);
        let mut s = Sonido::new(banco, muestra, None, Vec3Fx::CERO, p.volumen[0])
            .tono(tono, p.tono[1])
            .banderas(voz::PLANO);
        s.volumen_azar = p.volumen[1];
        s.bucle_guion = id;
        self.sirena = Some(Alarma {
            punto,
            pasos: 0,
            sonido: s,
            fin: None,
            siguiente: None,
        });
        self.alarma = punto as i32;
        self.sonar(
            esc,
            Sonido::new(0, AVISO, None, Vec3Fx::CERO, 0x1_0000)
                .tono(0x1_0000, 0x3333)
                .banderas(voz::PLANO),
        );
        for en in &mut self.enemigos {
            if en.clase == ClaseActor::Soldado && !en.muerto() && Some(en.entidad) != quien {
                en.anim.peticion |= crate::enemigo::req::ALARMA;
            }
        }
        let Some(ent) = esc
            .puntos
            .get(punto)
            .and_then(|p| u16::try_from(p.entidad).ok())
        else {
            return;
        };
        let de_la_entidad: Vec<Handle> = self
            .enemigos
            .iter()
            .filter(|e| {
                esc.soldados
                    .get(usize::from(e.def))
                    .is_some_and(|d| d.entidad == ent)
            })
            .map(|e| e.entidad)
            .chain(
                self.objetos
                    .iter()
                    .filter(|o| {
                        esc.objetos
                            .get(usize::from(o.def))
                            .is_some_and(|d| d.entidad == ent)
                    })
                    .map(|o| o.entidad),
            )
            .collect();
        for h in de_la_entidad {
            self.mandar(esc, crate::guion::msg::ALARM, Some(h), None, None, None);
        }
    }

    /// `Alarm_Update`: cuenta sus pasos, calla al acabar o al morir la entidad de su punto y, cuando
    /// acaba un toque, programa el siguiente tras el intervalo y lo suena al llegar.
    pub(crate) fn paso_alarma(&mut self, esc: &Escenario) {
        let Some(a) = &self.sirena else {
            return;
        };
        let (pasos, punto) = (a.pasos + 1, a.punto);
        if pasos > PASOS || self.punto_caido(esc, punto) {
            self.apagar_alarma();
            return;
        }
        let ahora = self.paso;
        let Some(a) = &mut self.sirena else {
            return;
        };
        a.pasos = pasos;
        if a.siguiente.is_none() && a.fin.is_none_or(|f| f <= ahora) {
            a.siguiente = Some(if a.fin.is_some() {
                ahora + INTERVALO
            } else {
                ahora
            });
        }
        if a.siguiente.is_some_and(|s| s <= ahora) {
            let s = a.sonido;
            a.fin = Some(ahora + esc.duracion(s.banco, s.muestra, s.tono));
            a.siguiente = None;
            self.sonar(esc, s);
        }
    }

    /// `Alarm_OnDelete`: calla la sirena y deja el nivel sin alarma.
    fn apagar_alarma(&mut self) {
        if let Some(a) = self.sirena.take() {
            self.bucles.retain(|&b| b != a.sonido.bucle_guion);
        }
        self.alarma = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::escenario::PuntoEscena;

    fn escenario() -> Escenario {
        let mut duraciones = vec![vec![0u16; 0x40]];
        duraciones[0][usize::from(SIRENA as u16)] = 10;
        duraciones[0][usize::from(AVISO as u16)] = 10;
        Escenario {
            puntos: vec![
                PuntoEscena {
                    id: 7,
                    entidad: -1,
                    ..Default::default()
                },
                PuntoEscena {
                    id: 7,
                    entidad: -1,
                    ..Default::default()
                },
            ],
            duraciones,
            ..Default::default()
        }
    }

    #[test]
    fn la_sirena_se_repite_y_calla_a_los_0x708_pasos() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.alarma_de_guion(&esc, 7);
        // El último punto con ese id.
        assert_eq!(m.alarma, 1);
        let id = m.sirena.as_ref().unwrap().sonido.bucle_guion;
        assert!(m.bucles.contains(&id));
        let mut toques = Vec::new();
        for k in 0..100 {
            m.paso(&esc, &[]);
            if m.sonidos.iter().any(|s| s.muestra == SIRENA) {
                toques.push(k);
            }
        }
        // Con tono 0x8000 suena 20 pasos, y 5 después, otra vez.
        assert_eq!(toques, [0, 25, 50, 75]);
        for _ in 100..usize::from(PASOS) {
            m.paso(&esc, &[]);
        }
        assert!(m.sirena.is_some());
        m.paso(&esc, &[]);
        assert!(m.sirena.is_none());
        assert_eq!(m.alarma, -1);
        assert!(!m.bucles.contains(&id));
    }

    #[test]
    fn otra_alarma_de_guion_la_acaba() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.alarma_de_guion(&esc, 7);
        m.paso(&esc, &[]);
        m.alarma_de_guion(&esc, 7);
        assert_eq!(m.alarma, 1);
        m.paso(&esc, &[]);
        assert_eq!(m.alarma, -1);
        // Y un id que no existe no hace nada.
        m.alarma_de_guion(&esc, 8);
        assert!(m.sirena.is_none());
    }
}
