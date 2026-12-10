//! Grabaciones (cómo empieza la partida y los comandos de cada paso) y trazas (cómo va el estado en
//! cada paso). Una grabación reproducida da siempre la misma traza: es la base de las pruebas de
//! regresión, de la red y de las repeticiones.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::comando::Comando;
use crate::escenario::Escenario;
use crate::mundo::Mundo;

/// Versión del formato de [`Grabacion`]. Sube cuando cambia el formato o la simulación de forma que
/// las grabaciones viejas ya no dan lo mismo.
pub const VERSION: u32 = 4;

/// Firma del principio de un archivo de grabación (`.opgrab`).
const FIRMA: &[u8; 8] = b"OPGRAB\r\n";

/// Cómo empieza una partida: lo que, además de los comandos, decide el resultado.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arranque {
    /// Nivel, `misión_nivel` (`1_1`).
    pub nivel: String,
    /// Semilla del generador de la simulación.
    pub semilla: u32,
    pub jugadores: u8,
    /// La animación con la que empiezan las entidades animadas que la tienen.
    pub animacion: Option<u16>,
    /// Dónde empieza el jugador 0 si no es en su inicio: x, y, z del ojo (unidades del mundo) y
    /// guiñada y cabeceo (4096 por vuelta).
    pub vista: Option<[i32; 5]>,
    /// Con todas las armas del nivel cargadas al máximo (`CHEAT_AMMO`): sin él, una partida nueva
    /// empieza sin munición (`g_GameOpts.mis[].lv[].ammo` a −1).
    pub municion_llena: bool,
}

/// Una grabación.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grabacion {
    pub version: u32,
    pub arranque: Arranque,
    /// Por paso, un comando por jugador.
    pub comandos: Vec<Vec<Comando>>,
}

impl Grabacion {
    pub fn new(arranque: Arranque) -> Self {
        Self {
            version: VERSION,
            arranque,
            comandos: Vec::new(),
        }
    }

    /// El archivo: la firma y la grabación con `postcard`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = FIRMA.to_vec();
        out.extend(postcard::to_allocvec(self).expect("serializar en memoria no falla"));
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let datos = bytes
            .strip_prefix(FIRMA)
            .ok_or("no es una grabación (falta la firma OPGRAB)")?;
        let g: Self = postcard::from_bytes(datos).map_err(|e| format!("grabación dañada: {e}"))?;
        if g.version != VERSION {
            return Err(format!(
                "grabación de la versión {}, se espera la {VERSION}",
                g.version
            ));
        }
        Ok(g)
    }
}

/// La traza: una línea de texto por paso, para que un cambio se vea con un `diff`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traza {
    pub lineas: Vec<String>,
}

impl Traza {
    /// La línea del estado de `m`: el paso, la huella y, por jugador, su posición (16.16 en
    /// hexadecimal), guiñada y cabeceo, y su salud (16.16), ranura, cargador y munición.
    pub fn linea(m: &Mundo) -> String {
        let mut s = format!("{:6} {:016X}", m.paso, m.huella());
        for j in &m.jugadores {
            if let Some(e) = m.entidades.get(j.entidad) {
                let _ = write!(
                    s,
                    " | {:08X} {:08X} {:08X} {:07X} {:08X} {:06X} {} {} {}",
                    e.pos.x.0,
                    e.pos.y.0,
                    e.pos.z.0,
                    e.rot[1].0,
                    j.cabeceo.0,
                    j.vida,
                    j.armas.ranura,
                    j.armas
                        .cargador
                        .get(usize::from(j.armas.ranura))
                        .unwrap_or(&0),
                    j.armas
                        .municion
                        .get(usize::from(j.armas.ranura))
                        .unwrap_or(&0),
                );
            }
        }
        s
    }

    pub fn anotar(&mut self, m: &Mundo) {
        self.lineas.push(Self::linea(m));
    }

    /// La huella del último paso.
    pub fn ultima(&self) -> Option<&str> {
        self.lineas.last().map(String::as_str)
    }

    pub fn texto(&self) -> String {
        let mut s = self.lineas.join("\n");
        s.push('\n');
        s
    }

    pub fn from_texto(s: &str) -> Self {
        Self {
            lineas: s.lines().map(str::to_string).collect(),
        }
    }

    /// El primer paso en que `self` y `otra` difieren (por número de línea, desde 0), si lo hay.
    pub fn primera_diferencia(&self, otra: &Traza) -> Option<usize> {
        let n = self.lineas.len().max(otra.lineas.len());
        (0..n).find(|&i| self.lineas.get(i) != otra.lineas.get(i))
    }
}

/// Reproduce los comandos de `g` sobre `m` (ya preparado con su arranque) en el escenario `esc` y
/// devuelve la traza: la línea del estado inicial y una por paso.
pub fn reproducir(m: &mut Mundo, esc: &Escenario, g: &Grabacion) -> Traza {
    let mut t = Traza::default();
    t.anotar(m);
    for c in &g.comandos {
        m.paso(esc, c);
        t.anotar(m);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fijo::{Angulo, Vec3Fx};
    use crate::jugador::Inicio;
    use crate::suelo::pruebas::{suelo_plano, zona};

    fn escenario() -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-3000, -3000, 3000, 3000],
                &suelo_plano(-3000, -3000, 3000, 3000, 0),
            )],
            ..Default::default()
        }
    }

    fn grabacion() -> Grabacion {
        let mut g = Grabacion::new(Arranque {
            nivel: "1_1".into(),
            semilla: 3,
            jugadores: 2,
            animacion: Some(4),
            vista: None,
            municion_llena: false,
        });
        for i in 0..50 {
            g.comandos.push(vec![
                Comando {
                    andar: 127,
                    guinada: i * 0x10_0000,
                    ..Default::default()
                },
                Comando {
                    lateral: -64,
                    ..Default::default()
                },
            ]);
        }
        g
    }

    fn mundo() -> Mundo {
        let mut m = Mundo::new(3);
        for x in [0, 500] {
            m.add_jugador(Inicio {
                pos: Vec3Fx::de_unidades([x, 0, 0]),
                guinada: Angulo(0),
                cabeceo: Angulo(0),
            });
        }
        m
    }

    #[test]
    fn archivo_ida_y_vuelta() {
        let g = grabacion();
        let bytes = g.to_bytes();
        assert_eq!(Grabacion::from_bytes(&bytes), Ok(g));
        assert!(Grabacion::from_bytes(b"otra cosa").is_err());
        let mut vieja = grabacion();
        vieja.version = 0;
        assert!(Grabacion::from_bytes(&vieja.to_bytes()).is_err());
    }

    #[test]
    fn la_misma_traza_cada_vez() {
        let g = grabacion();
        let a = reproducir(&mut mundo(), &escenario(), &g);
        let b = reproducir(&mut mundo(), &escenario(), &g);
        assert_eq!(a.lineas.len(), 51);
        assert_eq!(a.primera_diferencia(&b), None);
        assert_eq!(Traza::from_texto(&a.texto()), a);
        // Un comando distinto se nota desde su paso.
        let mut g2 = g.clone();
        g2.comandos[20][1].lateral = 10;
        let c = reproducir(&mut mundo(), &escenario(), &g2);
        assert_eq!(a.primera_diferencia(&c), Some(21));
    }
}
