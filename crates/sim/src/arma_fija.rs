//! La ametralladora fija (`TYPE_FIXED_GUN`, `src/level/prop.c`). El jugador se pone a ella pulsando la
//! acción desde detrás cuando su cuerpo toca la pieza del arma (`Player_OnDamage`); subido, se queda
//! quieto detrás de ella mirando hacia donde mira (`Player_UpdateMounted`) y le pide cada paso que se
//! sepa ocupada (`REQ_GUN_TAKEN`). Su programa de animación pasa entonces a la variable que dice que la
//! lleva (`GVAR_MANNED`), y con ella el arma gira con el mando dentro de sus límites, cabecea hacia donde
//! mira la cámara, que se pone a su altura, y dispara cada tres pasos mientras se mantiene el disparo
//! (`FixedGun_Update`). Con la acción se baja y vuelve a donde estaba.

use serde::{Deserialize, Serialize};

use crate::comando::accion;
use crate::entidad::{Entidad, Handle};
use crate::escenario::Escenario;
use crate::fijo::{Angulo, Fx, Vec3Fx};
use crate::gte::{girar, rot_yxz};
use crate::jugador::{ACEL_GIRO, CABECEO, GUINADA, Jugador, OJO};
use crate::proyectil::{Clase, Proyectil, Tirador};
use crate::rayo::PIEZA_APAGADA;
use crate::trig::{raiz0, ratan2};

/// `TYPE_FIXED_GUN`.
pub const TIPO: i32 = 0x1772;

/// Sus variables (`GVAR_*`).
pub mod gvar {
    /// Dispara (`GVAR_FIRING`).
    pub const DISPARA: usize = 0x5;
    /// Pasos hasta el disparo siguiente (`GVAR_WAIT`).
    pub const ESPERA: usize = 0x6;
    /// Su guiñada mientras corre el programa (`GVAR_YAW`).
    pub const GUINADA: usize = 0x8;
    /// La lleva un jugador, y la llevaba en el paso anterior (`GVAR_MANNED`, `GVAR_WAS_MANNED`).
    pub const LLEVADA: usize = 0x9;
    pub const LLEVADA_ANTES: usize = 0xA;
    /// El retroceso del último disparo: hacia atrás y en los dos giros (`GVAR_KICK_Z`, `_X`, `_Y`).
    pub const RETROCESO_Z: usize = 0xB;
    pub const RETROCESO_X: usize = 0xC;
    pub const RETROCESO_Y: usize = 0xD;
    /// Lleva algo encima en el paso anterior (`GVAR_WAS_RIDDEN`).
    pub const MONTADA_ANTES: usize = 0x4;
    /// La guiñada con la que se creó (`GVAR_BASE_YAW`).
    pub const GUINADA_BASE: usize = 0x7;
}

/// Lo que le pide el jugador (`REQ_GUN_RELEASED`, `REQ_GUN_TAKEN`).
pub mod req {
    pub const SOLTADA: u32 = 0x400;
    pub const OCUPADA: u32 = 0x4000;
}

/// Lo que se aparta la guiñada de la de su entidad, como mucho (unos 58°).
const GIRO_MAX: i32 = 0x0294_0000;
/// El ojo sobre el arma, sobre el suelo del jugador (`base`).
const OJO_SOBRE_SUELO: i32 = 0x5F;
/// Hasta dónde sube y baja la mirada sobre la altura del ojo, y lo que se mueve en un paso.
const MIRA_ARRIBA: i32 = 0x3C;
const MIRA_ABAJO: i32 = 0x6E;
const MIRA_PASO: i32 = 0x3_0000;
/// La distancia en planta del punto al que mira la cámara (`lookGoal`, `Camera_ResetOffsets`).
pub const MIRA_LEJOS: i32 = 0xC8;
/// Su esfera de límites: radio y centro sobre su origen (`boundRadius`, `boundLocal.vy`).
const RADIO_LIMITES: i32 = 100;
const CENTRO_LIMITES: i16 = -50;
/// Su bala: daño, rapidez de 600 más hasta 69 al azar (`Bullet_Create`).
const DANO: i32 = 0x5_0000;
/// Su sonido: muestra 0xB del banco 1, fuerte y con alcance 2.
const BANCO: i16 = 1;
const MUESTRA: i16 = 0xB;
/// El tono de sus casquillos.
const TONO_CASQUILLO: i32 = 0xCCCC;
/// El temblor de la cámara de quien la lleva al disparar (`Camera_Shake(…, 5, 3)`).
const SACUDIDA: (i16, u8) = (5, 3);

/// Lo que hace falta de su modelo, que no tiene esqueleto: su pieza (el punto medio de dos vértices,
/// `Obj_CalcHitPoints`) y los dos puntos del cañón (`Bullet_Create(obj, 0x94, 0x38, …)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DefArmaFija {
    /// El centro de su pieza en el modelo, su radio, sus zonas y su clase de partida (`PART_*`).
    pub pieza: [i16; 3],
    pub radio: i32,
    pub zonas: i32,
    pub clase: i32,
    /// La culata y la boca del cañón, en el modelo.
    pub culata: [i16; 3],
    pub boca: [i16; 3],
}

/// Un jugador subido a una ametralladora fija.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Montado {
    /// La entidad del arma (`hMount`). `None` desde que se baja hasta el paso siguiente, en que
    /// vuelve a andar (`PL_MOUNTED` dura un paso más que `hMount`).
    pub arma: Option<Handle>,
    /// Dónde estaba al subirse (`mountSavedPos`), donde vuelve al bajarse.
    pub guardada: Vec3Fx,
    /// La altura del punto al que mira la cámara sobre los pies (`CameraCtl.lookGoal.y`, 16.16): la
    /// mueve el cabeceo y da el del arma.
    pub mira: i32,
}

impl Jugador {
    /// La subida del punto al que mira la cámara sobre el ojo mientras va en una ametralladora fija
    /// (−Y arriba, en unidades), a [`MIRA_LEJOS`] en planta.
    pub fn mira_montado(&self) -> Option<i32> {
        let m = self.montado?;
        m.arma?;
        Some(self.ojo - (m.mira >> 16))
    }
}

/// Envuelve un ángulo de 16.16 entre −media vuelta y media vuelta (`WRAP_ANGLE`).
fn envolver(mut a: i32) -> i32 {
    while a < -0x0800_0000 {
        a = a.wrapping_add(0x1000_0000);
    }
    while a > 0x0800_0000 {
        a = a.wrapping_sub(0x1000_0000);
    }
    a
}

/// Un punto del modelo del arma en el mundo, con su posición y su giro (`RenderObj_JointToWorld` de
/// un modelo sin esqueleto).
fn al_mundo(pos: Vec3Fx, rot: [Angulo; 3], v: [i16; 3]) -> [i32; 3] {
    let m = rot_yxz(rot.map(Angulo::unidades));
    let w = girar(&m, v);
    let p = crate::proyectil::unidades(pos);
    std::array::from_fn(|k| p[k] + w[k])
}

/// El centro de su esfera de límites en el mundo (`bound`: `boundLocal` con su matriz).
pub(crate) fn centro_limites(pos: Vec3Fx, rot: [Angulo; 3]) -> [i16; 3] {
    al_mundo(pos, rot, [0, CENTRO_LIMITES, 0]).map(|c| c as i16)
}

/// La guiñada y el cabeceo (en unidades) de `desde` hacia `hasta` (`Vec_AnglesTo`).
pub fn angulos(desde: [i32; 3], hasta: [i32; 3]) -> (i32, i32) {
    // `Vec_AnglesTo` resta los puntos en 16.16 de 32 bits y desplaza (`(to->vx - from->vx) >> 16`,
    // projectile.c:799-808): la diferencia da la vuelta en 16 bits, la de `ratan2` y la del cuadrado
    // de la GTE (`gte_sqr_r2`, IR1-IR3) por igual.
    let d: [i32; 3] = std::array::from_fn(|k| i32::from(hasta[k].wrapping_sub(desde[k]) as i16));
    // `SquareRoot0` de la suma en 32 bits (MAC de la GTE).
    let planta = raiz0((d[0] * d[0]).wrapping_add(d[2] * d[2]));
    (ratan2(d[0], d[2]), -ratan2(d[1], planta))
}

/// `Player_UpdateMounted` sin la muerte (que lo baja antes): si el arma ya no está (o la soltó en el
/// paso anterior) vuelve a andar donde estaba; con la acción la suelta y vuelve allí; si no, se pone
/// 150 detrás de ella en su eje, mirando hacia donde mira. `arma` es la posición y el giro del arma.
/// Devuelve lo que le pide al arma.
pub(crate) fn paso_montado(
    j: &mut Jugador,
    e: &mut Entidad,
    arma: Option<(Vec3Fx, [Angulo; 3])>,
    pulsadas: u16,
) -> u32 {
    let Some(m) = j.montado else {
        return 0;
    };
    let Some((pos, rot)) = arma.filter(|_| m.arma.is_some()) else {
        // `Camera_ResetOffsets`, y vuelve con gravedad a donde estaba.
        j.montado = None;
        j.ojo = OJO;
        j.desmontado = true;
        j.gravedad = true;
        e.pos = m.guardada;
        return 0;
    };
    if pulsadas & accion::USAR != 0 {
        j.montado = Some(Montado { arma: None, ..m });
        j.desmontado = true;
        j.gravedad = true;
        e.pos = m.guardada;
        return req::SOLTADA;
    }
    j.gravedad = false;
    let mr = rot_yxz(rot.map(Angulo::unidades));
    let dir = [mr[0][2], mr[1][2], mr[2][2]];
    e.rot[1] = rot[1].envuelto(0);
    j.giro.rot[1] = e.rot[1].0;
    e.pos = Vec3Fx::new(
        Fx(pos.x.0.wrapping_add(((-dir[0] * 75) >> 11) << 16)),
        Fx(j.suelo_y.0.wrapping_add(((-dir[1] * 155) >> 12) << 16)),
        Fx(pos.z.0.wrapping_add(((-dir[2] * 75) >> 11) << 16)),
    );
    req::OCUPADA
}

impl crate::Mundo {
    /// La parte de `Obj_CollideAll` entre los jugadores y las ametralladoras fijas: si la esfera de límites
    /// y alguna pieza del jugador tocan las del arma (que no esté apagada), `Player_OnDamage` con
    /// `TYPE_FIXED_GUN` (`player.c:1293-1310`). Lo sube a ella con la acción pulsada en este paso, sin
    /// apuntar, cambiar de arma ni lanzar una granada, sin estar ya subido ni haberse bajado en este paso, y
    /// si está detrás de ella; y, se suba o no, el arma pasa a ser la causa y su pieza 1 se apaga
    /// ([`crate::jugador::Jugador::toca_arma_fija`], `player.c:1381-1383`). `usar` dice, por jugador, si
    /// ha pulsado la acción.
    pub(crate) fn montar(&mut self, esc: &Escenario, usar: &[bool]) {
        let armas: Vec<(Handle, DefArmaFija, i32)> = self
            .objetos
            .iter()
            .filter_map(|o| {
                let d = esc.objetos.get(usize::from(o.def))?.arma_fija?;
                Some((o.entidad, d, o.piezas))
            })
            .collect();
        if armas.is_empty() {
            return;
        }
        // Los muertos no están entre los objetivos (`muerte` > 0): ya no tocan el arma, como en el C, donde
        // `Player_Die` les quita `onDamage` (`player.c:221`).
        let objetivos = self.objetivos(esc);
        for i in 0..self.jugadores.len() {
            let Some(j) = self.jugadores.get(i) else {
                continue;
            };
            if j.vuelo {
                continue;
            }
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            let Some(o) = objetivos
                .iter()
                .find(|o| matches!(o.quien, crate::proyectil::Quien::Jugador(k) if k == i))
            else {
                continue;
            };
            let (pj, limites) = (e.pos, crate::objetos::limites(j, e));
            // Las que toca, y si está detrás de cada una.
            let tocadas: Vec<(Handle, bool)> = armas
                .iter()
                .filter_map(|&(h, d, clase)| {
                    let g = self.entidades.get(h)?;
                    let centro = centro_limites(g.pos, g.rot);
                    if clase == PIEZA_APAGADA
                        || !crate::objetos::se_tocan(
                            limites,
                            j.armas.radio_limites,
                            centro,
                            RADIO_LIMITES,
                        )
                    {
                        return None;
                    }
                    // `Obj_PartsTouch`: alguna pieza del jugador que no esté apagada.
                    let c = al_mundo(g.pos, g.rot, d.pieza);
                    let toca = o.piezas.iter().zip(&o.radios).any(|(p, &r)| {
                        let d2: i64 = (0..3).map(|k| i64::from(c[k] - p.pos[k]).pow(2)).sum();
                        let rr = i64::from(r + d.radio);
                        p.clase != PIEZA_APAGADA && rr * rr - d2 > 0
                    });
                    if !toca {
                        return None;
                    }
                    // `Obj_FacesAlong`: del jugador al arma, hacia donde mira el arma.
                    let m = rot_yxz(g.rot.map(Angulo::unidades));
                    let a = crate::proyectil::unidades(g.pos);
                    let b = crate::proyectil::unidades(pj);
                    let detras = (0..3)
                        .map(|k| i64::from(m[k][2]) * i64::from(a[k] - b[k]))
                        .sum::<i64>()
                        > 0;
                    Some((h, detras))
                })
                .collect();
            for (h, detras) in tocadas {
                let j = &self.jugadores[i];
                let a = &j.armas;
                let puede = usar.get(i).copied().unwrap_or(false)
                    && j.muerte == 0
                    && j.montado.is_none()
                    && !j.desmontado
                    && !a.apuntando
                    && !a.cambiando
                    && a.lanzamiento == 0;
                if puede && detras {
                    let yo = j.entidad;
                    self.jugadores[i].montado = Some(Montado {
                        arma: Some(h),
                        guardada: pj,
                        mira: 0,
                    });
                    // `Obj_NotifyTriggers`: la acción en los volúmenes donde está, otra vez.
                    self.actuar(esc, yo);
                }
                self.jugadores[i].toca_arma_fija();
            }
        }
    }

    /// `FixedGun_Update`: su programa (con su guiñada en `GVAR_YAW`); si la lleva un jugador, el giro
    /// y el cabeceo con su mando, la cámara a su altura y el disparo con su botón; y, mientras dispara,
    /// una bala cada tres pasos desde la boca del cañón, con retroceso al azar, fogonazo y sonido.
    pub(crate) fn paso_arma_fija(&mut self, esc: &Escenario, k: usize) {
        let o = &self.objetos[k];
        let (h, def) = (o.entidad, o.def);
        let Some(d) = esc.objetos.get(usize::from(def)) else {
            return;
        };
        let (Some(f), home) = (d.arma_fija, envolver(i32::from(d.rot[1]) << 16)) else {
            return;
        };
        let Some(g) = self.entidades.get(h) else {
            return;
        };
        // Con la matriz del paso anterior: el original la rehace después de `onUpdate`.
        let (pos, rot_antes) = (g.pos, g.rot);
        // Disparadores, su guiñada en `GVAR_YAW` y su programa.
        self.animar_objeto_con(esc, k, true, Some(gvar::GUINADA));
        let Some(k) = self.objetos.iter().position(|o| o.entidad == h) else {
            return;
        };
        let Some(mut rot) = self.entidades.get(h).map(|e| e.rot) else {
            return;
        };
        let spin = self.objetos[k].giro[1];
        let Some(mut a) = self.objetos[k].anim.take() else {
            return;
        };
        rot[1] = Angulo(a.vars[gvar::GUINADA]);
        let llevada = a.vars[gvar::LLEVADA] != 0;
        let jinete = llevada
            .then(|| {
                self.jugadores
                    .iter()
                    .position(|j| j.montado.and_then(|m| m.arma) == Some(h))
            })
            .flatten();
        // Sin nadie subido la suelta (`REQ_GUN_RELEASED`). En el original esta petición se pierde (se
        // borra al acabar `onUpdate`), el arma se queda tomada y luego dispararía con un jinete nulo:
        // aquí sobrevive al borrado y la ve su programa en el paso siguiente.
        let soltar = llevada && jinete.is_none();
        if let Some(i) = jinete {
            let j = &mut self.jugadores[i];
            let base = (pos.y.0 >> 16) - ((j.suelo_y.0 >> 16) + OJO_SOBRE_SUELO);
            let c = j.previo;
            a.vars[gvar::DISPARA] = i32::from(c.tiene(accion::DISPARAR));
            let mut mira = j.montado.map_or(0, |m| m.mira);
            if a.vars[gvar::LLEVADA_ANTES] != a.vars[gvar::LLEVADA] {
                j.ojo = base;
                mira = base << 16;
            }
            // La guiñada: la mitad de lo que pide el mando, si es más de una unidad; si no, la
            // dieciseisava parte de su giro. Dentro de ±GIRO_MAX de la de su entidad.
            let giro = j.ejes[GUINADA]
                .leer(c.girar, ACEL_GIRO)
                .wrapping_add(c.guinada);
            rot[1].0 = rot[1]
                .0
                .wrapping_add(if (giro.wrapping_add(0x1_0000) as u32) > 0x2_0000 {
                    (spin.wrapping_mul(3).wrapping_add(giro)) >> 1
                } else {
                    spin >> 4
                });
            let mut y = envolver(rot[1].0);
            let dif = envolver(y.wrapping_sub(home));
            if dif.abs() > GIRO_MAX {
                y = if dif < 0 {
                    home - GIRO_MAX
                } else {
                    home + GIRO_MAX
                };
            }
            rot[1] = Angulo(y);
            // El cabeceo mueve la altura a la que mira la cámara (el eje del original es negativo
            // hacia arriba; un octavo, hasta 3 por paso); el del ratón, lo que sube a esa distancia.
            // La cruceta cabecea sin triángulo (`CtlDigitalUpdate(pad, AXIS_PITCH, 0)`: sin el botón
            // que lo habilita), y en el comando sin triángulo es andar; sin ella, el stick derecho y,
            // si no, el izquierdo (`CtlAxisValueWith(pad, 0, 2, 0)`). En todos los esquemas el cabeceo y andar
            // comparten la cruceta, con el botón que los habilita al revés (`CtlLoadScheme`); con la vista
            // invertida, la cruceta y el stick de andar cabecean del revés (el cabeceo del comando ya lo
            // está), y el stick de andar solo cabecea con `g_CtlAxesOn` ([`Jugador::cabeceo_del_andar`]).
            let boton = |e: i8| e == 127 || e <= -127;
            let e = if boton(c.mirar) || !boton(c.andar) {
                c.mirar
            } else if j.mando.invertir {
                c.andar.saturating_neg()
            } else {
                c.andar
            };
            let mut eje = j.ejes[CABECEO].leer(e, ACEL_GIRO);
            if eje == 0 && c.andar != 0 && !boton(c.andar) {
                eje = j.cabeceo_del_andar(c.andar);
            }
            let raton = -((i64::from(c.cabeceo) * 1257) >> 12) as i32;
            let paso = ((-eje) >> 3)
                .clamp(-MIRA_PASO, MIRA_PASO)
                .wrapping_add(raton);
            if paso != 0 {
                let (lo, hi) = ((base - MIRA_ARRIBA) << 16, (base + MIRA_ABAJO) << 16);
                mira = mira.wrapping_add(paso).clamp(lo, hi);
            }
            // El arma cabecea hacia ese punto, a la distancia en planta que da `SquareRoot0` del
            // cuadrado de la de la cámara (`lookGoal` x y z: 0 y `MIRA_LEJOS`), que no es exacta.
            rot[0] = Angulo(-ratan2((mira >> 16) - base, raiz0(MIRA_LEJOS * MIRA_LEJOS)) << 16);
            if let Some(m) = &mut j.montado {
                m.mira = mira;
            }
        }
        // El disparo, cada tres pasos.
        if a.vars[gvar::DISPARA] != 0 && !soltar {
            if a.vars[gvar::ESPERA] > 0 {
                a.vars[gvar::ESPERA] -= 1;
                a.vars[gvar::RETROCESO_Z..=gvar::RETROCESO_Y].fill(0);
            } else {
                self.disparar_arma_fija(esc, h, f, pos, rot_antes, jinete, &mut a);
            }
        } else {
            a.vars[gvar::ESPERA] = 0;
            a.vars[gvar::RETROCESO_Z..=gvar::RETROCESO_Y].fill(0);
        }
        a.vars[gvar::MONTADA_ANTES] = 0;
        a.vars[gvar::LLEVADA_ANTES] = a.vars[gvar::LLEVADA];
        // Lo de un paso se borra tras `onUpdate`.
        a.estado = 0;
        a.peticion = if soltar { req::SOLTADA } else { 0 };
        a.guion = 0;
        if let Some(o) = self.objetos.get_mut(k) {
            o.anim = Some(a);
        }
        if let Some(e) = self.entidades.get_mut(h) {
            e.rot = rot;
        }
    }

    /// Un disparo del arma `h`: con jinete, una bala suya en la dirección del cañón, que no da a los
    /// jugadores, con casquillo, temblor y un disparo más en las estadísticas; sola, una de enemigo hacia
    /// el jugador 0. Luego el retroceso al azar, que tuerce la bala, y el sonido.
    #[allow(clippy::too_many_arguments)]
    fn disparar_arma_fija(
        &mut self,
        esc: &Escenario,
        h: Handle,
        f: DefArmaFija,
        pos: Vec3Fx,
        rot: [Angulo; 3],
        jinete: Option<usize>,
        a: &mut crate::anim::Animador,
    ) {
        let boca = al_mundo(pos, rot, f.boca);
        let rapidez = (self.rand.rand() % 70) as i32 + 0x258;
        let (g, c, tirador, arma) = match jinete {
            Some(i) => {
                let culata = al_mundo(pos, rot, f.culata);
                let (g, c) = angulos(culata, boca);
                (g, c, Tirador::Jugador(i as u8), crate::proyectil::ARMA_FIJA)
            }
            None => {
                let Some(j) = self.jugadores.first() else {
                    return;
                };
                let p = self.pos_jugador(0);
                let blanco = [
                    p.x.0 >> 16,
                    (p.y.0 - ((j.altura << 16) >> 1)) >> 16,
                    p.z.0 >> 16,
                ];
                let (g, c) = angulos(boca, blanco);
                (g, c, Tirador::Enemigo(h), 0)
            }
        };
        if let Some(i) = jinete {
            if self.rand.hasta(100) >= 0x33 {
                self.casquillo(pos, TONO_CASQUILLO);
            }
            if let Some(j) = self.jugadores.get_mut(i) {
                j.sacudir(SACUDIDA.0, SACUDIDA.1);
                // `PadSetVibration(pad, 0, 0xFF, 3, 1)`.
                j.vibrar(false, 0xFF, 3, 1);
            }
            self.estadisticas.disparos += 1;
        }
        let rz = self.rand.hasta(20) - 10;
        let rx = self.rand.hasta(66) - 33;
        let ry = self.rand.hasta(40) - 20;
        a.vars[gvar::RETROCESO_Z] = rz;
        a.vars[gvar::RETROCESO_X] = rx;
        a.vars[gvar::RETROCESO_Y] = ry;
        let inicio = Vec3Fx::de_unidades(boca.map(|v| v as i16));
        let dir = crate::proyectil::direccion(g + ry, c + rx);
        self.proyectiles.push(Proyectil {
            clase: Clase::Bala,
            tirador,
            arma,
            pos: inicio,
            previo: inicio,
            vel: crate::proyectil::velocidad(dir, rapidez),
            vida: crate::proyectil::VIDA_BALA,
            dano: DANO,
            sin_choque: 0,
            espoleta: 0,
            gravedad: 0,
            rodando: false,
            choco: false,
            humo: None,
            salida: None,
            contado: false,
            rebota: false,
            granada: Default::default(),
            quieto: false,
        });
        let s = crate::sonido::Sonido::new(BANCO, MUESTRA, Some(h), pos, 0x2_0000)
            .tono(0x1_0000, 0x1800)
            .alcance(2);
        self.sonar(esc, s);
        a.vars[gvar::ESPERA] = 2;
    }
}

#[cfg(test)]
mod pruebas {
    /// `Vec_AnglesTo` resta en 16.16 de 32 bits: con los puntos a 40000 unidades en x, la diferencia da la
    /// vuelta a 40000 − 65536 = −25536, en la guiñada y en la distancia en planta del cabeceo.
    #[test]
    fn la_diferencia_da_la_vuelta_en_16_bits() {
        assert_eq!(
            super::angulos([-20000, 0, 0], [20000, 1000, 0]),
            super::angulos([0, 0, 0], [40000 - 65536, 1000, 0])
        );
    }
}
