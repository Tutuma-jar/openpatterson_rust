//! Los cuerpos de los demás jugadores. En un mapa de partida, los de LEVEL2P: el modelo de cada uno donde y con la
//! pose que dice la simulación ([`sim::cuerpo`]) y su arma en la mano (`g_BodyWeapons`). En los demás niveles, que no
//! traen esos modelos, el del primer enemigo en su primera pose.
//!
//! El propio no se dibuja en su vista (`Player_Draw`): la cámara va en su ojo o, muerto, en la cabeza de su cuerpo.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use assets::bsd::{Bsd, ClassExt, ObjDef};
use assets::dos_jugadores::Tables2p;
use game::Nivel;
use game::escenario::MODELOS_CUERPO;
use render::glam::{Mat4, Vec3};
use render::{Draw, Gpu, MeshId};
use sim::Mundo;
use sim::escenario::Escenario;
use sim::fijo::{Angulo, Vec3Fx};

use crate::personajes::{Posado, malla};

/// Dónde está un jugador: sus pies y su guiñada en radianes.
type Sitio = (Vec3, f32);

/// El cuerpo de un jugador.
#[derive(Default)]
struct Cuerpo {
    mesh: Option<MeshId>,
    antes: Option<Sitio>,
    ahora: Option<Sitio>,
    muerto: bool,
    /// Ha aparecido en otro sitio desde el último [`Cuerpos::sync`].
    aparece: bool,
    /// Ha aparecido en otro sitio, pero su cuerpo aún se dibuja donde estaba: hasta que cambie la marca.
    pendiente: bool,
    /// Dónde se dibuja ([`sim::cuerpo::CuerpoVisible::marca`]).
    marca: Option<Vec3Fx>,
    posado: Posado,
    /// El arma que lleva en la mano: su malla, la articulación y el punto.
    arma: Option<(MeshId, i32, [i16; 3])>,
}

impl Cuerpo {
    /// Mira en cada paso del mundo si el jugador `j` aparece en otro sitio. Su cuerpo no llega a él hasta que cambia de
    /// fotograma (`bodyMarkPos`): ese paso tampoco tiene camino que dibujar.
    fn aparecer(&mut self, j: &sim::jugador::Jugador) {
        self.aparece |= j.aparece;
        self.pendiente |= j.aparece;
        let marca = j.partida.visible.as_ref().map(|v| v.marca);
        if self.pendiente && marca != self.marca {
            self.aparece = true;
            self.pendiente = false;
        }
        self.marca = marca;
    }

    /// Dónde está tras un paso el jugador `j`, en `pos`; el cuerpo de una partida, en su marca. Al volver a la vida,
    /// reiniciar o transportarse aparece en otro sitio: no hay camino que dibujar.
    fn situar(&mut self, j: &sim::jugador::Jugador, pos: Vec3Fx, partida: bool) {
        let muerto = j.muerte > 0;
        let aparece = std::mem::take(&mut self.aparece) || (self.muerto && !muerto);
        self.muerto = muerto;
        // `Player_UpdateBodyMatrix`: la marca y el giro del jugador.
        let pos = j.partida.visible.as_ref().map_or(pos, |v| v.marca);
        let sitio = match self.ahora {
            Some(a) if muerto && !partida => a,
            _ => (Vec3::from(pos.to_f32()), Angulo(j.giro.rot[1]).radianes()),
        };
        self.antes = self.ahora.filter(|_| !aparece).or(Some(sitio));
        self.ahora = Some(sitio);
    }
}

/// Los cuerpos de todos los jugadores, por jugador.
#[derive(Default)]
pub struct Cuerpos {
    /// Los modelos de la partida ([`MODELOS_CUERPO`]: el jugador par y el impar); vacío, el del enemigo.
    modelos: Vec<u32>,
    /// La malla del enemigo, en los niveles que no son de partida.
    enemigo: Option<MeshId>,
    escala: Vec3,
    cuerpos: Vec<Cuerpo>,
    /// Las mallas de las armas de la mano, por modelo (`None`, sin malla).
    armas: HashMap<u32, Option<MeshId>>,
}

fn escala(def: &ObjDef) -> Vec3 {
    Vec3::from(def.scale.map(|v| v as f32 / 65536.0))
}

impl Cuerpos {
    /// Los modelos de los cuerpos del nivel: los de la partida o, si no los trae, el del primer enemigo
    /// con esqueleto que se pueda dibujar.
    pub fn new(gpu: &mut Gpu, nivel: &Nivel) -> Self {
        let bsd = &nivel.bsd;
        let se_ve = |m: u32| {
            bsd.obj_def(m)
                .is_some_and(|def| malla(bsd, def, 0, 0).is_some())
        };
        if nivel.partida && MODELOS_CUERPO.iter().all(|&m| se_ve(m)) {
            return Self {
                modelos: MODELOS_CUERPO.to_vec(),
                escala: bsd.obj_def(MODELOS_CUERPO[0]).map_or(Vec3::ONE, escala),
                ..Default::default()
            };
        }
        let enemigos = bsd.entities.iter().flat_map(|e| &e.list).filter_map(|e| {
            match &e.def.script.as_ref()?.class {
                ClassExt::Enemy { obj_defs, .. } => bsd.obj_def(*obj_defs.first()?),
                _ => None,
            }
        });
        for def in enemigos.filter(|d| game::nivel::tiene_esqueleto(d)) {
            if let Some(data) = malla(bsd, def, 0, 0) {
                log::info!("cuerpo de los jugadores: modelo {:08X}", def.id);
                return Self {
                    enemigo: Some(gpu.create_mesh(&data)),
                    escala: escala(def),
                    ..Default::default()
                };
            }
        }
        log::warn!("el nivel no tiene un modelo para los demás jugadores");
        Self::default()
    }

    /// Los jugadores que aparecen en otro sitio en este paso del mundo; de un [`Self::sync`] a otro puede haber
    /// varios (en red).
    pub fn aparecen(&mut self, mundo: &Mundo) {
        for (j, c) in mundo.jugadores.iter().zip(&mut self.cuerpos) {
            c.aparecer(j);
        }
    }

    /// Lo que ha hecho cada jugador en este paso de lógica. Fuera de los mapas de partida, un muerto se
    /// queda donde cayó: su entidad sigue a su cámara de la muerte, que no se ve.
    pub fn sync(
        &mut self,
        gpu: &mut Gpu,
        bsd: &Bsd,
        tablas: &Tables2p,
        esc: &Escenario,
        mundo: &Mundo,
    ) {
        let partida = !self.modelos.is_empty();
        self.cuerpos
            .resize_with(mundo.jugadores.len(), Cuerpo::default);
        for (k, (j, c)) in mundo.jugadores.iter().zip(&mut self.cuerpos).enumerate() {
            let Some(e) = mundo.entidades.get(j.entidad) else {
                c.ahora = None;
                continue;
            };
            c.situar(j, e.pos, partida);
            if !partida {
                continue;
            }
            if let Some(v) = &j.partida.visible
                && let Some(a) = esc.partida.cuerpos[k % 2].get(usize::from(v.anim))
            {
                c.posado.paso_hecho(usize::from(a.pose), &v.pose);
            }
            c.arma = j
                .armas
                .arma(&esc.armas)
                .map(|d| d.tipo)
                .and_then(|t| tablas.body_weapons.get(usize::from(t)))
                .and_then(|w| {
                    let mesh = *self.armas.entry(w.model).or_insert_with(|| {
                        let data = render::escena::objdef_mesh(bsd.obj_def(w.model)?)?;
                        Some(gpu.create_mesh(&data))
                    });
                    Some((mesh?, w.joint, w.offset))
                });
        }
    }

    /// Antes de dibujar: la malla de cada uno a `alpha` del paso anterior al actual.
    pub fn posar(&mut self, gpu: &mut Gpu, bsd: &Bsd, alpha: f32) {
        if self.modelos.is_empty() {
            return;
        }
        for (k, c) in self.cuerpos.iter_mut().enumerate() {
            let Some(data) = bsd
                .obj_def(self.modelos[k % 2])
                .and_then(|def| c.posado.posar(bsd, def, alpha))
            else {
                continue;
            };
            match c.mesh {
                Some(m) => gpu.update_mesh(m, &data),
                None => c.mesh = Some(gpu.create_mesh(&data)),
            }
        }
    }

    pub fn meshes(&self) -> impl Iterator<Item = MeshId> + '_ {
        self.enemigo
            .into_iter()
            .chain(self.cuerpos.iter().filter_map(|c| c.mesh))
            .chain(self.armas.values().flatten().copied())
    }

    /// Los cuerpos que ve el jugador `yo`, todos menos el suyo, con su arma, a `alpha` del paso anterior
    /// al actual.
    pub fn draws(&self, yo: usize, alpha: f32) -> impl Iterator<Item = Draw> + '_ {
        self.cuerpos
            .iter()
            .enumerate()
            .filter(move |&(k, _)| k != yo)
            .flat_map(move |(_, c)| self.dibujos(c, alpha))
            .flatten()
    }

    fn dibujos(&self, c: &Cuerpo, alpha: f32) -> [Option<Draw>; 2] {
        let (Some((pb, gb)), Some((pa, ga))) = (c.ahora, c.antes) else {
            return [None; 2];
        };
        // La guiñada por el camino corto.
        let d = (gb - ga + PI).rem_euclid(TAU) - PI;
        // El del enemigo, muerto, tumbado de espaldas sobre los pies.
        let tumbado = if c.muerto && self.enemigo.is_some() {
            Mat4::from_rotation_x(FRAC_PI_2)
        } else {
            Mat4::IDENTITY
        };
        let model = Mat4::from_translation(pa.lerp(pb, alpha))
            * Mat4::from_rotation_y(ga + d * alpha)
            * tumbado
            * Mat4::from_scale(self.escala);
        let cuerpo = c.mesh.or(self.enemigo).map(|mesh| Draw { mesh, model });
        let arma = c.arma.and_then(|(mesh, junta, v)| {
            let model = model * c.posado.en_junta(junta, v)?;
            Some(Draw { mesh, model })
        });
        [cuerpo, arma]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El cuerpo de un jugador que vuelve, se transporta o reinicia aparece en el sitio nuevo; el que anda va de un paso
    /// a otro.
    #[test]
    fn el_cuerpo_aparece_sin_camino() {
        use crate::personajes::saltos;
        for salto in saltos::SALTOS {
            let (esc, mut m) = saltos::mundo();
            let mut cs = Cuerpos::default();
            cs.cuerpos.push(Cuerpo::default());
            let situar = |cs: &mut Cuerpos, m: &Mundo| {
                cs.aparecen(m);
                let pos = m.entidad_jugador(0).unwrap().pos;
                cs.cuerpos[0].situar(&m.jugadores[0], pos, true);
            };
            situar(&mut cs, &m);
            let n = saltos::dar(salto, &esc, &mut m, |m| situar(&mut cs, m));
            assert!(n > 0, "{salto:?}");
            assert!(cs.cuerpos[0].antes == cs.cuerpos[0].ahora, "{salto:?}");
            // Tras morir, el cuerpo sigue un paso donde cayó y luego aparece en el sitio nuevo, también sin camino.
            let aqui = |cs: &Cuerpos, m: &Mundo| {
                let e = m.entidad_jugador(0).unwrap().pos;
                let (x, _) = cs.cuerpos[0].ahora.unwrap();
                x.distance(Vec3::from(e.to_f32())) < 100.0
            };
            assert_eq!(aqui(&cs, &m), salto != saltos::Salto::Muerte, "{salto:?}");
            if salto == saltos::Salto::Muerte {
                saltos::andar(&esc, &mut m);
                situar(&mut cs, &m);
                let c = &cs.cuerpos[0];
                assert!(c.antes == c.ahora && aqui(&cs, &m), "{salto:?}");
            }
            let antes = cs.cuerpos[0].ahora;
            saltos::andar(&esc, &mut m);
            situar(&mut cs, &m);
            let c = &cs.cuerpos[0];
            assert!(c.antes == antes && c.ahora != antes, "{salto:?}");
        }
    }
}
