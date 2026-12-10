//! Las entidades de la simulación y su tabla, con identificadores con generación como los `handle` del
//! original (`Handle_Register`, `g_ObjectTable`): un identificador viejo no alcanza a la entidad que
//! ocupa después su hueco. Se recorren siempre en el orden de la tabla.

use serde::{Deserialize, Serialize};

use crate::fijo::{Angulo, Vec3Fx};

/// Identificador de una entidad: hueco en la tabla y generación del hueco.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Handle {
    pub indice: u16,
    pub generacion: u16,
}

/// Una animación de pose que tiene la entidad.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Animacion {
    /// Su número en `ObjDef.anim`.
    pub numero: u16,
    /// Cuántos fotogramas tiene (más de 0).
    pub fotogramas: u16,
}

/// Lo que se anima de una entidad: por ahora, una animación de pose en bucle (sin los programas de
/// `AnimDef.cmds`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Anim {
    /// Las que tiene (al menos una).
    pub animaciones: Vec<Animacion>,
    /// La que se reproduce, en `animaciones`.
    pub actual: u16,
    pub fotograma: u16,
}

impl Anim {
    /// Un fotograma más, en bucle (`Obj_UpdateAnim` avanza uno por paso).
    pub fn avanzar(&mut self) {
        let n = self.animaciones[usize::from(self.actual)].fotogramas;
        self.fotograma = if self.fotograma + 1 >= n {
            0
        } else {
            self.fotograma + 1
        };
    }

    /// La siguiente animación, desde su primer fotograma.
    pub fn siguiente(&mut self) {
        self.actual = ((usize::from(self.actual) + 1) % self.animaciones.len()) as u16;
        self.fotograma = 0;
    }

    /// Pone la animación número `numero` si la tiene.
    pub fn poner(&mut self, numero: u16) {
        if let Some(i) = self.animaciones.iter().position(|a| a.numero == numero) {
            self.actual = i as u16;
            self.fotograma = 0;
        }
    }

    /// El número de la que se reproduce.
    pub fn numero(&self) -> u16 {
        self.animaciones[usize::from(self.actual)].numero
    }
}

/// Una entidad.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Entidad {
    /// Posición en 16.16 (`Obj.pos`, +Y abajo).
    pub pos: Vec3Fx,
    /// Giro en x, y, z (`Obj.rot`).
    pub rot: [Angulo; 3],
    /// Id de su `ObjDef`, si tiene modelo.
    pub modelo: Option<u32>,
    pub anim: Option<Anim>,
    /// Si se le puede disparar (un enemigo): su salud y lo que suelta.
    pub blanco: Option<Blanco>,
}

/// Un enemigo como blanco (la IA llega con la fase 7): salud, casco y lo que suelta al morir
/// (`EntityDefEnemy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Blanco {
    /// Salud, 16.16.
    pub vida: i32,
    /// Lleva casco: un tiro en la cabeza lo hace saltar la mitad de las veces y sobrevive.
    pub casco: bool,
    /// Muerto: se queda quieto en su última pose y deja de chocar.
    pub muerto: bool,
    /// Lo que suelta al morir: tipo de recogible (`drop_kind`, 0 nada) y cantidad.
    pub suelta: u32,
    pub cantidad: u8,
}

/// La tabla de entidades.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tabla {
    huecos: Vec<Option<Entidad>>,
    generaciones: Vec<u16>,
}

impl Tabla {
    /// Da de alta una entidad en el primer hueco libre.
    pub fn crear(&mut self, e: Entidad) -> Handle {
        let indice = match self.huecos.iter().position(Option::is_none) {
            Some(i) => {
                self.huecos[i] = Some(e);
                i
            }
            None => {
                self.huecos.push(Some(e));
                self.generaciones.push(0);
                self.huecos.len() - 1
            }
        };
        Handle {
            indice: u16::try_from(indice).expect("más de 65 536 entidades"),
            generacion: self.generaciones[indice],
        }
    }

    /// Da de baja la entidad; su hueco cambia de generación.
    pub fn borrar(&mut self, h: Handle) -> Option<Entidad> {
        let i = usize::from(h.indice);
        if self.generaciones.get(i) != Some(&h.generacion) {
            return None;
        }
        let e = self.huecos[i].take()?;
        self.generaciones[i] = self.generaciones[i].wrapping_add(1);
        Some(e)
    }

    pub fn get(&self, h: Handle) -> Option<&Entidad> {
        let i = usize::from(h.indice);
        (self.generaciones.get(i) == Some(&h.generacion))
            .then(|| self.huecos[i].as_ref())
            .flatten()
    }

    pub fn get_mut(&mut self, h: Handle) -> Option<&mut Entidad> {
        let i = usize::from(h.indice);
        if self.generaciones.get(i) != Some(&h.generacion) {
            return None;
        }
        self.huecos[i].as_mut()
    }

    /// Las entidades vivas, en el orden de la tabla.
    pub fn iter(&self) -> impl Iterator<Item = (Handle, &Entidad)> {
        self.huecos.iter().enumerate().filter_map(|(i, e)| {
            Some((
                Handle {
                    indice: i as u16,
                    generacion: self.generaciones[i],
                },
                e.as_ref()?,
            ))
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Entidad> {
        self.huecos.iter_mut().flatten()
    }

    pub fn len(&self) -> usize {
        self.huecos.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(x: i16) -> Entidad {
        Entidad {
            blanco: None,
            pos: Vec3Fx::de_unidades([x, 0, 0]),
            rot: [Angulo(0); 3],
            modelo: None,
            anim: None,
        }
    }

    #[test]
    fn identificadores_con_generacion() {
        let mut t = Tabla::default();
        let a = t.crear(e(1));
        let b = t.crear(e(2));
        assert_eq!(t.len(), 2);
        assert_eq!(t.borrar(a).map(|e| e.pos.x.entero()), Some(1));
        assert!(t.get(a).is_none());
        // El hueco se reutiliza con otra generación: el identificador viejo no lo alcanza.
        let c = t.crear(e(3));
        assert_eq!(c.indice, a.indice);
        assert_ne!(c.generacion, a.generacion);
        assert!(t.get(a).is_none() && t.borrar(a).is_none());
        assert_eq!(t.get(c).map(|e| e.pos.x.entero()), Some(3));
        let orden: Vec<i32> = t.iter().map(|(_, e)| e.pos.x.entero()).collect();
        assert_eq!(orden, [3, 2]);
        assert!(t.get(b).is_some());
    }

    #[test]
    fn animacion_en_bucle() {
        let mut a = Anim {
            animaciones: vec![
                Animacion {
                    numero: 2,
                    fotogramas: 3,
                },
                Animacion {
                    numero: 5,
                    fotogramas: 1,
                },
            ],
            actual: 0,
            fotograma: 0,
        };
        let mut vistos = Vec::new();
        for _ in 0..4 {
            a.avanzar();
            vistos.push(a.fotograma);
        }
        assert_eq!(vistos, [1, 2, 0, 1]);
        a.siguiente();
        assert_eq!((a.numero(), a.fotograma), (5, 0));
        a.avanzar();
        assert_eq!(a.fotograma, 0);
        a.siguiente();
        assert_eq!(a.numero(), 2);
        a.poner(5);
        assert_eq!(a.numero(), 5);
        a.poner(9);
        assert_eq!(a.numero(), 5);
    }
}
