//! Las imágenes de fuego y de humo de las explosiones (`Explosion_Create`, `Explosion_UpdateParts`,
//! `Explosion_Draw`; `explosion.c`). Solo se ven: la simulación lleva la explosión (su sitio, su daño y
//! cuánto dura) y aquí, con un generador aparte, salen sus imágenes como en el original. Cada una crece
//! en brillo, se mantiene y se apaga; el fuego se hincha y, al apagarse, sube y tira a rojo, y el humo
//! sale después, más grande y más despacio.

use render::glam::Vec3;

/// Estados de una imagen (`SPR_*`).
const CRECE: u8 = 3;
const SE_MANTIENE: u8 = 4;
const SE_APAGA: u8 = 5;
const ACABADA: u8 = 6;

/// Una imagen de un grupo (`SprPart`).
#[derive(Debug, Clone)]
struct Imagen {
    /// Posición y velocidad vertical, 16.16.
    pos: [i32; 3],
    vel_y: i32,
    /// Ángulo en la pantalla y su giro por paso, de 4096 por vuelta.
    angulo: i32,
    giro: i32,
    /// Brillo (16.16) y su ciclo.
    brillo: i32,
    crece: i32,
    maximo: i32,
    queda: i32,
    apaga: i32,
    /// Tamaño de la imagen, antes de la escala del grupo.
    ancho: i32,
    alto: i32,
    /// Pasos que espera para salir.
    espera: i32,
    estado: u8,
}

/// Un grupo de imágenes (`SprGroup`): el fuego o el humo de una explosión.
#[derive(Debug, Clone)]
struct Grupo {
    imagenes: Vec<Imagen>,
    /// Escala (16.16) y gravedad (16.16 por paso).
    escala: i32,
    gravedad: i32,
    fuego: bool,
    /// Le quedan imágenes que avanzar (`state != 2`).
    vivo: bool,
}

/// Una explosión que se ve.
#[derive(Debug, Clone)]
struct Estallido {
    fuego: Grupo,
    humo: Grupo,
    /// El sitio y la dispersión de la explosión de la simulación, para no crearla dos veces.
    origen: ([i32; 3], i32),
}

/// Cómo es la imagen de un grupo en la VRAM: su esquina en la página x 0x3C0, su lado y su CLUT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Textura {
    pub uv: [u8; 2],
    pub lado: u8,
    pub clut: u16,
}

/// El fuego: 64×64 en (0x3E0, 0x20), CLUT en (0x3E0, 0xFF); el humo: 32×32 en (0x3E8, 0), CLUT en
/// (0x3E0, 0xFA). Los dos suman (`blend` 2).
pub const TEXTURA_FUEGO: Textura = Textura {
    uv: [((0x3E0u16 & 0x3F) << 2) as u8, 0x20],
    lado: 0x3F,
    clut: (0x3E0 >> 4) | (0xFF << 6),
};
pub const TEXTURA_HUMO: Textura = Textura {
    uv: [((0x3E8u16 & 0x3F) << 2) as u8, 0],
    lado: 0x1F,
    clut: (0x3E0 >> 4) | (0xFA << 6),
};

/// Una imagen para dibujar: dónde, qué tamaño en el mundo, girada cuánto en la pantalla, de qué
/// color y con qué textura.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dibujo {
    pub pos: Vec3,
    /// Medio ancho y medio alto en unidades del mundo.
    pub medio: [f32; 2],
    pub angulo: f32,
    pub color: [u8; 3],
    pub textura: Textura,
}

/// Las imágenes de fuego, de humo y la escala de cada explosión de `Explosion_Create`, por su
/// dispersión (la de la simulación).
fn clase(dispersion: i32) -> (usize, usize, i32) {
    match dispersion {
        0x3C => (4, 4, 0x1_0000),
        0x320 => (0x12, 0x1E, 0x4_0000),
        0xF => (6, 0xA, 0x3000),
        0x82 => (0xA, 0xC, 0x1_0000),
        0x55 => (8, 0xA, 0x1_0000),
        _ => (6, 6, 0x1_0000),
    }
}

#[derive(Default)]
pub struct Estallidos {
    lista: Vec<Estallido>,
    /// Las explosiones de la simulación del paso anterior.
    vistas: Vec<([i32; 3], i32)>,
    azar: u32,
}

impl Estallidos {
    pub fn new() -> Self {
        Self {
            azar: 1,
            ..Default::default()
        }
    }

    /// `rand()` aparte: 0–0x7FFF.
    fn rand(&mut self) -> i32 {
        self.azar = self.azar.wrapping_mul(0x41C6_4E6D).wrapping_add(12345);
        ((self.azar >> 16) & 0x7FFF) as i32
    }

    /// `RAND_RANGE(a, n)`: en [a, a + n).
    fn rango(&mut self, a: i32, n: i32) -> i32 {
        a + ((self.rand() * n) >> 15)
    }

    /// Un paso: crea las de las explosiones nuevas de la simulación y avanza las imágenes.
    pub fn paso(&mut self, explosiones: &[sim::proyectil::Explosion]) {
        let ahora: Vec<([i32; 3], i32)> = explosiones
            .iter()
            .map(|e| ([e.pos.x.0, e.pos.y.0, e.pos.z.0], e.dispersion))
            .collect();
        for &o in &ahora {
            if !self.vistas.contains(&o) && !self.lista.iter().any(|e| e.origen == o) {
                let e = self.crear(o);
                self.lista.push(e);
            }
        }
        self.vistas = ahora;
        let mut lista = std::mem::take(&mut self.lista);
        for e in &mut lista {
            if e.fuego.vivo {
                self.avanzar(&mut e.fuego);
            }
            if e.humo.vivo {
                self.avanzar(&mut e.humo);
            }
        }
        lista.retain(|e| e.fuego.vivo || e.humo.vivo);
        self.lista = lista;
    }

    /// `Explosion_Create`: las imágenes de fuego, todas a la vez, y las de humo, que salen de 8 a 27
    /// pasos después, repartidas en ±`dispersion`.
    fn crear(&mut self, origen: ([i32; 3], i32)) -> Estallido {
        let (pos, d) = origen;
        let (fuegos, humos, escala) = clase(d);
        let cerca = |s: &mut Self| -> [i32; 3] {
            std::array::from_fn(|k| pos[k].wrapping_add(s.rango(-d, d << 1) << 16))
        };
        let mut fuego = Vec::with_capacity(fuegos);
        for _ in 0..fuegos {
            let pos = cerca(self);
            let giro = ((self.rand() * 0x32) >> 15) - 0x19;
            let angulo = self.rand() >> 3;
            let apaga = (((self.rand() * 2) >> 15) + 3) << 16;
            let ancho = (((self.rand() * 0x64) >> 15) + 0x23) * 2;
            let alto = (((self.rand() * 0x64) >> 15) + 0x23) * 2;
            fuego.push(Imagen {
                pos,
                vel_y: 0,
                angulo,
                giro,
                brillo: 0x5_0000,
                crece: 0x14_0000,
                maximo: 0x40_0000,
                queda: 5,
                apaga,
                ancho,
                alto,
                espera: 0,
                estado: CRECE,
            });
        }
        let mut humo = Vec::with_capacity(humos);
        for _ in 0..humos {
            let pos = cerca(self);
            let giro = (self.rand() * 3) >> 13;
            let angulo = self.rand() >> 3;
            let maximo = (((self.rand() * 0xA) >> 15) + 0x14) << 16;
            let espera = ((self.rand() * 0x14) >> 15) + 8;
            humo.push(Imagen {
                pos,
                vel_y: 0,
                angulo,
                giro,
                brillo: 0,
                crece: 0x5_0000,
                maximo,
                queda: 0x2D,
                apaga: 0x5_0000,
                ancho: 0x78,
                alto: 0x78,
                espera,
                estado: CRECE,
            });
        }
        Estallido {
            fuego: Grupo {
                imagenes: fuego,
                escala,
                gravedad: -0x200,
                fuego: true,
                vivo: true,
            },
            humo: Grupo {
                imagenes: humo,
                escala: escala * 2,
                gravedad: -0x2000,
                fuego: false,
                vivo: true,
            },
            origen,
        }
    }

    /// `Explosion_UpdateParts`: la gravedad y el ciclo de brillo de cada imagen; el fuego se hincha
    /// hasta 170 y, al apagarse, cambia algo de tamaño y sube.
    fn avanzar(&mut self, g: &mut Grupo) {
        let mut vivo = false;
        for i in 0..g.imagenes.len() {
            let p = &mut g.imagenes[i];
            if p.espera != 0 {
                p.espera -= 1;
                vivo = true;
                continue;
            }
            p.vel_y += g.gravedad;
            p.pos[1] = p.pos[1].wrapping_add(p.vel_y);
            p.angulo += p.giro;
            let mut cambia = false;
            match p.estado {
                CRECE => {
                    p.brillo += p.crece;
                    if p.brillo >= p.maximo {
                        p.estado = SE_MANTIENE;
                        p.brillo = p.maximo;
                    }
                    vivo = true;
                }
                SE_MANTIENE => {
                    p.queda -= 1;
                    if p.queda == 0 {
                        p.estado = SE_APAGA;
                        cambia = g.fuego;
                    }
                    vivo = true;
                }
                SE_APAGA => {
                    p.brillo -= p.apaga;
                    if p.brillo <= 0 {
                        p.estado = ACABADA;
                        p.brillo = 0;
                    }
                    if g.fuego {
                        p.vel_y -= 0x8000;
                    }
                    vivo = true;
                }
                _ => {}
            }
            let hincha = g.fuego && p.estado != ACABADA && p.estado != SE_APAGA;
            if cambia {
                let a = ((self.rand() * 20) >> 15) - 10;
                let b = ((self.rand() * 20) >> 15) - 10;
                let p = &mut g.imagenes[i];
                p.ancho += a;
                p.alto += b;
            }
            if hincha {
                let r = ((self.rand() * 4) >> 15) + 12;
                let p = &mut g.imagenes[i];
                if p.ancho < 0xAA {
                    p.ancho += r;
                }
                if p.alto < 0xAA {
                    p.alto += r;
                }
            }
        }
        g.vivo = vivo;
    }

    /// Lo que se ve (`Explosion_Draw`): las imágenes que han salido y no han acabado, el fuego y luego
    /// el humo. El tamaño en el mundo es el de la imagen a la escala del grupo, × 2 por las filas de la
    /// matriz de la cámara, y el alto, a 0x600/960. El fuego que se apaga tira a rojo. `alpha` es lo
    /// que va del paso al siguiente, para que suban suaves.
    pub fn dibujos(&self, alpha: f32) -> Vec<Dibujo> {
        let mut out = Vec::new();
        for e in &self.lista {
            for (g, textura) in [(&e.fuego, TEXTURA_FUEGO), (&e.humo, TEXTURA_HUMO)] {
                if !g.vivo {
                    continue;
                }
                let escala = (g.escala >> 4) as f32 / 4096.0;
                for p in &g.imagenes {
                    if p.estado == ACABADA || p.espera > 0 {
                        continue;
                    }
                    let b = (p.brillo >> 16) as u8;
                    let color = if g.fuego && p.estado == SE_APAGA {
                        let menos = |k: u8| {
                            let c = b.wrapping_sub(k);
                            if c > 0x80 { 0 } else { c }
                        };
                        [b, menos(10), menos(15)]
                    } else {
                        [b; 3]
                    };
                    out.push(Dibujo {
                        pos: Vec3::from(p.pos.map(|c| c as f32 / 65536.0))
                            + Vec3::Y * (p.vel_y as f32 / 65536.0 * alpha),
                        medio: [
                            p.ancho as f32 * escala,
                            p.alto as f32 * escala * 0x600 as f32 / 960.0,
                        ],
                        angulo: p.angulo as f32 * std::f32::consts::TAU / 4096.0,
                        color,
                        textura,
                    });
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::fijo::Vec3Fx;
    use sim::proyectil::Explosion;

    fn explosion(dispersion: i32) -> Explosion {
        Explosion {
            pos: Vec3Fx::de_unidades([0, -100, 500]),
            radio: 0,
            dispersion,
            dano: 0,
            fuego: 0,
            edad: 0,
        }
    }

    #[test]
    fn el_fuego_crece_se_apaga_y_luego_el_humo() {
        let mut e = Estallidos::new();
        let ex = [explosion(0x4B)];
        e.paso(&ex);
        assert_eq!(e.lista.len(), 1);
        // La misma explosión en el paso siguiente no crea otra.
        e.paso(&ex);
        assert_eq!(e.lista.len(), 1);
        // El fuego sale enseguida; el humo, a partir del paso 8.
        let fuego = e
            .dibujos(0.0)
            .iter()
            .filter(|d| d.textura == TEXTURA_FUEGO)
            .count();
        assert_eq!(fuego, 6);
        assert!(e.dibujos(0.0).iter().all(|d| d.textura != TEXTURA_HUMO));
        let mut pasos = 2;
        let mut humo_visto = false;
        let mut rojo = false;
        while !e.lista.is_empty() {
            e.paso(&[]);
            pasos += 1;
            let d = e.dibujos(0.0);
            humo_visto |= d.iter().any(|d| d.textura == TEXTURA_HUMO);
            rojo |= d
                .iter()
                .any(|d| d.textura == TEXTURA_FUEGO && d.color[0] > d.color[2]);
            assert!(pasos < 400);
        }
        assert!(humo_visto && rojo);
        // El humo: hasta 27 de espera, (0x1D / 5 → 6) para crecer, 45 quieto y 6 para apagarse.
        assert!((60..=90).contains(&pasos), "{pasos}");
    }
}
