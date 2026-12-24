//! Adaptadores entre las estructuras del decomp y el estado del port, para las pruebas V: montan el
//! estado del port con los campos de un vector del nativo ([`crate::vectores::Llamada`]), se llama a
//! la función del port y se leen sus campos con los nombres del nativo para compararlos con los de
//! después de la llamada.
//!
//! Cada adaptador es una tabla de [`Campo`]: el nombre del campo en la estructura del decomp, cómo se
//! lee del port y cómo se pone. Hay dos, que son también los campos del volcado por paso
//! ([`crate::volcado`]):
//!
//! - [`ObjJugador`]: el `Obj` del jugador ↔ el jugador 0 de un [`Mundo`] y su entidad;
//! - [`CtlJugador`]: el `PlayerCtl` del jugador de LEVEL ↔ el jugador 0 (vista, mira, zum, munición);
//! - [`ObjEnemigo`]: el `Obj` de un soldado o un perro ↔ un [`Enemigo`].
//!
//! Las tandas añaden campos a estas tablas y adaptadores nuevos (`PlayerCtl`, `EnemyCtl`, guiones…)
//! con el mismo trato.
//!
//! ```ignore
//! let v = Vectores::de_carpeta(dir, "Player_Funcion")?;
//! for ll in &v.llamadas {
//!     let mut m = mundo_de_prueba();
//!     ObjJugador::montar(&ll.campos_antes("obj"), &mut m)?;
//!     funcion_del_port(&mut m);
//!     let d = ObjJugador::leer(&m).diferencias(&ll.campos_despues("obj"));
//!     assert!(d.is_empty(), "llamada {}: {d:?}", ll.n);
//! }
//! ```

use sim::Mundo;
use sim::enemigo::Enemigo;
use sim::entidad::Entidad;
use sim::fijo::Fx;

use crate::vectores::Campos;

/// Un campo de una estructura del decomp en el port.
pub struct Campo<P> {
    /// Su nombre en la estructura del decomp (`pos.x`, `chan[0].frame`).
    pub nombre: &'static str,
    pub leer: fn(&P) -> i64,
    pub poner: fn(&mut P, i64),
}

/// Un adaptador: una estructura del decomp y su sitio en el port.
pub trait Adaptador {
    /// Lo del port que lleva la estructura.
    type Port: 'static;
    /// El nombre de la estructura en el decomp.
    const ESTRUCTURA: &'static str;

    fn campos() -> &'static [Campo<Self::Port>];

    /// Pone en `p` los campos de `c` que tiene el adaptador; error si falta alguno.
    fn montar(c: &Campos, p: &mut Self::Port) -> Result<(), String> {
        for campo in Self::campos() {
            (campo.poner)(p, c.get(campo.nombre)?);
        }
        Ok(())
    }

    /// Los campos de `p` con el nombre del decomp.
    fn leer(p: &Self::Port) -> Campos {
        Campos(
            Self::campos()
                .iter()
                .map(|c| (c.nombre.to_string(), (c.leer)(p)))
                .collect(),
        )
    }
}

fn ent(m: &Mundo) -> &Entidad {
    m.entidad_jugador(0).expect("el mundo no tiene jugador 0")
}

fn ent_mut(m: &mut Mundo) -> &mut Entidad {
    let h = m.jugadores[0].entidad;
    m.entidades
        .get_mut(h)
        .expect("el jugador 0 no tiene entidad")
}

/// Un valor del decomp de 32 bits.
fn i(v: i64) -> i32 {
    v as i32
}

/// El `Obj` del jugador en el jugador 0 de un [`Mundo`].
pub struct ObjJugador;

impl Adaptador for ObjJugador {
    type Port = Mundo;
    const ESTRUCTURA: &'static str = "Obj";

    fn campos() -> &'static [Campo<Mundo>] {
        &JUGADOR
    }
}

/// `rot` y `spin` son los de su cuerpo y su arma, que `Player_UpdateAim` hace girar hacia lo que apunta
/// ([`sim::giro::Giro`]); la guiñada y el cabeceo de la vista son `PlayerCtl.yaw` y `pitch` ([`CtlJugador`]).
static JUGADOR: [Campo<Mundo>; 18] = [
    Campo {
        nombre: "rot.x",
        leer: |m| m.jugadores[0].giro.rot[0].into(),
        poner: |m, v| m.jugadores[0].giro.rot[0] = i(v),
    },
    Campo {
        nombre: "rot.y",
        leer: |m| m.jugadores[0].giro.rot[1].into(),
        poner: |m, v| m.jugadores[0].giro.rot[1] = i(v),
    },
    Campo {
        nombre: "spin.x",
        leer: |m| m.jugadores[0].giro.spin[0].into(),
        poner: |m, v| m.jugadores[0].giro.spin[0] = i(v),
    },
    Campo {
        nombre: "spin.y",
        leer: |m| m.jugadores[0].giro.spin[1].into(),
        poner: |m, v| m.jugadores[0].giro.spin[1] = i(v),
    },
    Campo {
        nombre: "pos.x",
        leer: |m| ent(m).pos.x.0.into(),
        poner: |m, v| ent_mut(m).pos.x = Fx(i(v)),
    },
    Campo {
        nombre: "pos.y",
        leer: |m| ent(m).pos.y.0.into(),
        poner: |m, v| ent_mut(m).pos.y = Fx(i(v)),
    },
    Campo {
        nombre: "pos.z",
        leer: |m| ent(m).pos.z.0.into(),
        poner: |m, v| ent_mut(m).pos.z = Fx(i(v)),
    },
    Campo {
        nombre: "health",
        leer: |m| m.jugadores[0].vida.into(),
        poner: |m, v| m.jugadores[0].vida = i(v),
    },
    Campo {
        nombre: "maxHealth",
        leer: |m| m.jugadores[0].vida_max.into(),
        poner: |m, v| m.jugadores[0].vida_max = i(v),
    },
    Campo {
        nombre: "vel.x",
        leer: |m| m.jugadores[0].vel.x.0.into(),
        poner: |m, v| m.jugadores[0].vel.x = Fx(i(v)),
    },
    Campo {
        nombre: "vel.y",
        leer: |m| m.jugadores[0].vel.y.0.into(),
        poner: |m, v| m.jugadores[0].vel.y = Fx(i(v)),
    },
    Campo {
        nombre: "vel.z",
        leer: |m| m.jugadores[0].vel.z.0.into(),
        poner: |m, v| m.jugadores[0].vel.z = Fx(i(v)),
    },
    Campo {
        nombre: "speed",
        leer: |m| m.jugadores[0].avance.0.into(),
        poner: |m, v| m.jugadores[0].avance = Fx(i(v)),
    },
    Campo {
        nombre: "move.x",
        leer: |m| m.jugadores[0].mov.x.0.into(),
        poner: |m, v| m.jugadores[0].mov.x = Fx(i(v)),
    },
    Campo {
        nombre: "move.y",
        leer: |m| m.jugadores[0].mov.y.0.into(),
        poner: |m, v| m.jugadores[0].mov.y = Fx(i(v)),
    },
    Campo {
        nombre: "move.z",
        leer: |m| m.jugadores[0].mov.z.0.into(),
        poner: |m, v| m.jugadores[0].mov.z = Fx(i(v)),
    },
    Campo {
        nombre: "floorY",
        leer: |m| m.jugadores[0].suelo_y.0.into(),
        poner: |m, v| m.jugadores[0].suelo_y = Fx(i(v)),
    },
    Campo {
        nombre: "onGround",
        leer: |m| i64::from(m.jugadores[0].en_suelo),
        poner: |m, v| m.jugadores[0].en_suelo = v != 0,
    },
];

/// El `PlayerCtl` del jugador de LEVEL (`level.h`) en el jugador 0 de un [`Mundo`]: los campos cuyo
/// equivalente está claro. El de LEVEL2P es otra estructura: con dos jugadores no se vuelca.
pub struct CtlJugador;

impl Adaptador for CtlJugador {
    type Port = Mundo;
    const ESTRUCTURA: &'static str = "PlayerCtl";

    fn campos() -> &'static [Campo<Mundo>] {
        &CTL_JUGADOR
    }
}

/// La munición de reserva (`ammo`) o del cargador (`clip`) de la ranura `k`; 0 en las ranuras que el
/// nivel no usa (las trazas del nativo las tienen a 0).
fn ranura(v: &[i16], k: usize) -> i64 {
    v.get(k).map_or(0, |&x| x.into())
}

macro_rules! municion {
    ($nombre:literal, $campo:ident, $k:literal) => {
        Campo {
            nombre: $nombre,
            leer: |m| ranura(&m.jugadores[0].armas.$campo, $k),
            poner: |m, v| {
                if let Some(x) = m.jugadores[0].armas.$campo.get_mut($k) {
                    *x = v as i16;
                }
            },
        }
    };
}

static CTL_JUGADOR: [Campo<Mundo>; 18] = [
    // El C acumula la guiñada en un `s32` sin dar la vuelta; el port la tiene en una vuelta ([`sim::fijo::Angulo`]):
    // el comparador las compara módulo una vuelta ([`crate::comparar::angulo`]).
    Campo {
        nombre: "yaw",
        leer: |m| ent(m).rot[1].0.into(),
        poner: |m, v| ent_mut(m).rot[1].0 = i(v),
    },
    Campo {
        nombre: "pitch",
        leer: |m| m.jugadores[0].cabeceo.0.into(),
        poner: |m, v| m.jugadores[0].cabeceo.0 = i(v),
    },
    Campo {
        nombre: "crossX",
        leer: |m| m.jugadores[0].cruz[0].into(),
        poner: |m, v| m.jugadores[0].cruz[0] = i(v),
    },
    Campo {
        nombre: "crossY",
        leer: |m| m.jugadores[0].cruz[1].into(),
        poner: |m, v| m.jugadores[0].cruz[1] = i(v),
    },
    Campo {
        nombre: "crossRangeX",
        leer: |m| m.jugadores[0].rango_mira[0].into(),
        poner: |m, v| m.jugadores[0].rango_mira[0] = i(v),
    },
    Campo {
        nombre: "crossRangeY",
        leer: |m| m.jugadores[0].rango_mira[1].into(),
        poner: |m, v| m.jugadores[0].rango_mira[1] = i(v),
    },
    Campo {
        nombre: "zoom",
        leer: |m| m.jugadores[0].armas.zoom.into(),
        poner: |m, v| m.jugadores[0].armas.zoom = i(v),
    },
    Campo {
        nombre: "slot",
        leer: |m| m.jugadores[0].armas.ranura.into(),
        poner: |m, v| m.jugadores[0].armas.ranura = v as u8,
    },
    municion!("ammo[0]", municion, 0),
    municion!("ammo[1]", municion, 1),
    municion!("ammo[2]", municion, 2),
    municion!("ammo[3]", municion, 3),
    municion!("clip[0]", cargador, 0),
    municion!("clip[1]", cargador, 1),
    municion!("clip[2]", cargador, 2),
    municion!("clip[3]", cargador, 3),
    Campo {
        nombre: "knockFrames",
        leer: |m| m.jugadores[0].empuje_pasos.into(),
        poner: |m, v| m.jugadores[0].empuje_pasos = v as u8,
    },
    Campo {
        nombre: "lastHitBy",
        leer: |m| m.jugadores[0].causa.into(),
        poner: |m, v| m.jugadores[0].causa = i(v),
    },
];

/// El `Obj` de un soldado o un perro en su [`Enemigo`].
pub struct ObjEnemigo;

impl Adaptador for ObjEnemigo {
    type Port = Enemigo;
    const ESTRUCTURA: &'static str = "Obj";

    fn campos() -> &'static [Campo<Enemigo>] {
        &ENEMIGO
    }
}

/// Un campo de 32 bits de un enemigo.
macro_rules! campo_enemigo {
    ($nombre:literal, $($c:tt)+) => {
        Campo {
            nombre: $nombre,
            leer: |e| e.$($c)+.into(),
            poner: |e, v| e.$($c)+ = i(v),
        }
    };
}

/// Un campo 16.16 ([`Fx`]) de un enemigo.
macro_rules! campo_enemigo_fx {
    ($nombre:literal, $($c:tt)+) => {
        Campo {
            nombre: $nombre,
            leer: |e| e.$($c)+.0.into(),
            poner: |e, v| e.$($c)+ = Fx(i(v)),
        }
    };
}

static ENEMIGO: [Campo<Enemigo>; 27] = [
    campo_enemigo_fx!("pos.x", c.pos.x),
    campo_enemigo_fx!("pos.y", c.pos.y),
    campo_enemigo_fx!("pos.z", c.pos.z),
    campo_enemigo!("rot.x", c.rot[0]),
    campo_enemigo!("rot.y", c.rot[1]),
    campo_enemigo!("rot.z", c.rot[2]),
    campo_enemigo_fx!("prevPos.x", c.previa.x),
    campo_enemigo_fx!("prevPos.y", c.previa.y),
    campo_enemigo_fx!("prevPos.z", c.previa.z),
    campo_enemigo!("vel.x", c.vel[0]),
    campo_enemigo!("vel.y", c.vel[1]),
    campo_enemigo!("vel.z", c.vel[2]),
    campo_enemigo!("speed", c.rapidez),
    campo_enemigo!("maxSpeed", c.rapidez_max),
    campo_enemigo!("spin.x", c.giro[0]),
    campo_enemigo!("spin.y", c.giro[1]),
    campo_enemigo!("spin.z", c.giro[2]),
    campo_enemigo!("move.x", c.mov[0]),
    campo_enemigo!("move.y", c.mov[1]),
    campo_enemigo!("move.z", c.mov[2]),
    Campo {
        nombre: "onGround",
        leer: |e| i64::from(e.c.en_suelo),
        poner: |e, v| e.c.en_suelo = v != 0,
    },
    campo_enemigo!("floorY", c.suelo_y),
    campo_enemigo!("velScale", c.escala_vel),
    campo_enemigo!("height", c.alto),
    campo_enemigo!("health", c.vida),
    campo_enemigo!("maxHealth", c.vida_max),
    campo_enemigo!("instance", instancia),
];

#[cfg(test)]
mod tests {
    use super::*;
    use sim::fijo::{Angulo, Vec3Fx};

    #[test]
    fn el_jugador_va_y_vuelve() {
        let mut m = Mundo::new(1);
        m.add_jugador(sim::Inicio {
            pos: Vec3Fx::de_unidades([1, 2, 3]),
            guinada: Angulo(0),
            cabeceo: Angulo(0),
        });
        let mut c = ObjJugador::leer(&m);
        assert_eq!(c.get("pos.y"), Ok(2 << 16));
        for (k, (_, v)) in c.0.iter_mut().enumerate() {
            *v = k as i64 * 7 - 30;
        }
        // onGround es un booleano.
        c.0.insert("onGround".into(), 1);
        ObjJugador::montar(&c, &mut m).unwrap();
        assert_eq!(ObjJugador::leer(&m), c);
        let mut falta = c.clone();
        falta.0.remove("speed");
        assert!(ObjJugador::montar(&falta, &mut m).is_err());
    }
}
