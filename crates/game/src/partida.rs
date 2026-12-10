//! La partida: el mundo de la simulación creado desde un nivel y un [`Arranque`].

use assets::bsd::{ClassExt, SceneDef};
use sim::colores::{ColorAnimado, ColoresAnimados, PLAZAS};
use sim::entidad::{Anim, Animacion, Entidad};
use sim::escenario::Escenario;
use sim::fijo::{Angulo, Fx, Vec3Fx};
use sim::{Arranque, Inicio, Mundo};

use crate::nivel::{self, EYE_HEIGHT, Nivel};

/// Crea el mundo del nivel `nivel` con el arranque `a`:
///
/// - un jugador por cada uno de `a.jugadores`, en su punto de inicio (el del jugador 0 si el suyo no
///   existe, y el centro del nivel si tampoco); el 0, en `a.vista` si la hay, y entonces en modo
///   vuelo, para que la cámara se quede donde se ha puesto;
/// - una entidad por cada objeto con esqueleto y alguna animación con fotogramas, con la primera (o
///   `a.animacion` si la tiene);
/// - el mensaje 0 a las entidades con guion, que crean los soldados y los recogibles (sin guiones,
///   todos al empezar);
/// - los colores animados de la escena.
pub fn crear(nivel: &Nivel, a: &Arranque) -> Mundo {
    let esc = crate::escenario::escenario(nivel);
    crear_con(nivel, &esc, a)
}

/// [`crear`] con el escenario ya hecho.
pub fn crear_con(nivel: &Nivel, esc: &Escenario, a: &Arranque) -> Mundo {
    let mut m = Mundo::new(a.semilla);
    for j in 0..usize::from(a.jugadores.max(1)) {
        let mut inicio = inicio(nivel, j);
        if let (0, Some([x, y, z, g, c])) = (j, a.vista) {
            inicio = Inicio {
                pos: Vec3Fx::new(Fx::ent(x), Fx::ent(y - i32::from(EYE_HEIGHT)), Fx::ent(z)),
                guinada: Angulo::de_unidades(g).envuelto(0),
                cabeceo: Angulo::de_unidades(c),
            };
        }
        let i = m.add_jugador(inicio);
        m.jugadores[i].municion_llena = a.municion_llena;
        if j == 0 && a.vista.is_some() {
            m.jugadores[i].vuelo = true;
        }
    }
    // Con guiones, los soldados, perros y recogibles los crean ellos (`Scene_InitEntityScripts` y
    // `Func_Spawn`); sin guiones, todos al empezar.
    let guiones = !esc.guion.guiones.is_empty();
    if !guiones {
        for k in 0..esc.soldados.len() {
            m.add_enemigo(esc, k as u16);
        }
    }
    for o in nivel.objetos() {
        if o.blanco.is_some() && esc.actor(o.def).is_some() {
            continue;
        }
        let Some(def) = nivel.bsd.obj_def(o.def) else {
            continue;
        };
        if !nivel::tiene_esqueleto(def) {
            continue;
        }
        let n = def.anim.as_ref().map_or(0, Vec::len);
        let animaciones: Vec<Animacion> = (0..n)
            .filter_map(|i| {
                let f = nivel::fotogramas(&nivel.bsd, def, i);
                (f > 0).then(|| Animacion {
                    numero: i as u16,
                    fotogramas: u16::try_from(f).unwrap_or(u16::MAX),
                })
            })
            .collect();
        if animaciones.is_empty() {
            continue;
        }
        let mut anim = Anim {
            animaciones,
            actual: 0,
            fotograma: 0,
        };
        if let Some(n) = a.animacion {
            anim.poner(n);
        }
        m.entidades.crear(Entidad {
            pos: Vec3Fx::de_unidades(o.pos),
            rot: o.rot.map(|r| Angulo::de_unidades(i32::from(r))),
            modelo: Some(o.def),
            anim: Some(anim),
            blanco: o.blanco,
        });
    }
    // Los recogibles de la escena (`Pickup_CreateForEntity`).
    if let (false, Some(ents)) = (guiones, &nivel.bsd.entities) {
        for e in &ents.list {
            let d = &e.def;
            let Some(ClassExt::Pickup { amount, kind, .. }) = d.script.as_ref().map(|s| &s.class)
            else {
                continue;
            };
            let Some(c) = esc.clase_recogible(*kind) else {
                continue;
            };
            m.poner_recogible(
                esc,
                c,
                Vec3Fx::de_unidades([d.pos[0], d.pos[1], d.pos[2]]),
                [d.rot[0], d.rot[1], d.rot[2]].map(|r| Angulo::de_unidades(i32::from(r))),
                *amount,
            );
        }
    }
    m.colores = colores(&nivel.bsd.scene);
    if guiones {
        m.arrancar_guiones(esc);
    }
    m
}

/// Cuántos jugadores pueden tener su propio inicio en el escenario; el resto aparece en el del 0.
pub const JUGADORES_MAX: usize = 8;

/// Dónde empieza el jugador `j`: en su punto de inicio, en el del jugador 0 si el suyo no existe, y en
/// el centro del nivel si tampoco.
pub fn inicio(nivel: &Nivel, j: usize) -> Inicio {
    let (pos, rot) = nivel
        .inicio(j)
        .or_else(|| nivel.inicio(0))
        .unwrap_or((nivel.centro(), 0));
    Inicio {
        pos: Vec3Fx::de_unidades(pos),
        guinada: Angulo::de_unidades(i32::from(rot)),
        cabeceo: Angulo(0),
    }
}

/// Los colores animados de `SceneDef`: las listas y el estado inicial que trae el archivo (índice,
/// color y contador de cada `AnimColor`, en +0xDC + 0x14 · i).
fn colores(scene: &SceneDef) -> Option<ColoresAnimados> {
    if scene.anim_colors == 0 {
        return None;
    }
    let word = |at: usize| {
        scene
            .raw
            .get(at..at + 4)
            .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let n = (scene.anim_colors.max(0) as usize).min(PLAZAS);
    let lista = (0..PLAZAS)
        .map(|i| {
            let at = 0xDC + 0x14 * i;
            ColorAnimado {
                colores: if i < n {
                    scene.anim_color_tab.get(i).cloned().unwrap_or_default()
                } else {
                    Vec::new()
                },
                indice: word(at + 8),
                color: word(at + 0xC),
                contador: word(at + 0x10) as i32,
            }
        })
        .collect();
    Some(ColoresAnimados { lista })
}

/// El nivel que sigue a `id` en `ids` (el orden del disco), si lo hay (`Progress_NextLevel`).
pub fn siguiente(ids: &[String], id: &str) -> Option<String> {
    let i = ids.iter().position(|x| x == id)?;
    ids.get(i + 1).cloned()
}

/// El mundo de `nivel` tras ganar el anterior, `antes`: una partida nueva con el arranque `a` y tantos
/// jugadores como había, que sigue contando los pasos (las huellas de la red van por paso).
pub fn pasar(nivel: &Nivel, a: &Arranque, antes: &Mundo) -> Mundo {
    let a = Arranque {
        nivel: nivel.id.clone(),
        jugadores: u8::try_from(antes.jugadores.len()).unwrap_or(u8::MAX),
        vista: None,
        ..a.clone()
    };
    let mut m = crear(nivel, &a);
    m.paso = antes.paso;
    m
}
