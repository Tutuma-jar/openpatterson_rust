//! Las imágenes de fuego y de humo de las explosiones (`Explosion_Create`, `Explosion_UpdateParts`,
//! `Explosion_Draw`; `explosion.c`). Solo se ven: la simulación lleva la explosión (su sitio, su daño y
//! cuánto dura) y aquí, con un generador aparte, salen sus imágenes como en el original. Cada una crece
//! en brillo, se mantiene y se apaga; el fuego se hincha y, al apagarse, sube y tira a rojo, y el humo
//! sale después, más grande y más despacio. Y los restos (`Debris_Create`, `Debris_UpdateParts`,
//! `Debris_Draw`): trozos que saltan, caen y giran, y las nubecillas de humo de las esquirlas. Y la
//! luz dinámica de la escena (`g_DynLight`), que es de la última explosión, cohete o V2 que la tomó.

use render::glam::{EulerRot, Mat3, Vec3};
use sim::fijo::Vec3Fx;
use sim::proyectil::{Clase, Restos};

/// Estados de una imagen (`SPR_*`).
const CRECE: u8 = 3;
const SE_MANTIENE: u8 = 4;
const SE_APAGA: u8 = 5;
const ACABADA: u8 = 6;

/// Una imagen de un grupo (`SprPart`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imagen {
    /// Posición y velocidad vertical, 16.16.
    pub pos: [i32; 3],
    pub vel_y: i32,
    /// Ángulo en la pantalla y su giro por paso, de 4096 por vuelta.
    pub angulo: i32,
    pub giro: i32,
    /// Brillo (16.16) y su ciclo.
    pub brillo: i32,
    pub crece: i32,
    pub maximo: i32,
    pub queda: i32,
    pub apaga: i32,
    /// Tamaño de la imagen, antes de la escala del grupo.
    pub ancho: i32,
    pub alto: i32,
    /// Pasos que espera para salir.
    pub espera: i32,
    pub estado: u8,
}

/// Un grupo de imágenes (`SprGroup`): el fuego o el humo de una explosión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grupo {
    pub imagenes: Vec<Imagen>,
    /// Escala (16.16) y gravedad (16.16 por paso).
    pub escala: i32,
    pub gravedad: i32,
    pub fuego: bool,
    /// Le quedan imágenes que avanzar (`state != 2`).
    pub vivo: bool,
}

/// Una explosión que se ve.
#[derive(Debug, Clone)]
pub struct Estallido {
    pub fuego: Grupo,
    pub humo: Grupo,
    /// Su número, para saber si tiene la luz, y su sitio (16.16).
    pub id: u32,
    pub centro: [i32; 3],
    /// La normal de su choque y el largo de sus estelas, hasta su primera actualización, que las echa
    /// (`burstDelay` 1).
    rafaga: Option<([i32; 3], i32)>,
}

/// De quién es la luz dinámica (`g_pDynLightObj`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Dueno {
    /// Una explosión, por su número.
    Explosion(u32),
    /// Un cohete, por su sitio en este paso.
    Cohete(Vec3Fx),
    /// El V2 del objeto de ese índice.
    V2(usize),
}

/// La luz dinámica (`g_DynLight`): color, radio y, la de una explosión, los pasos que lleva creciendo
/// (`g_ExplosionLightAge`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Luz {
    dueno: Dueno,
    color: [u8; 3],
    radio: i16,
    edad: u8,
}

/// La luz de una explosión al crearla (`Explosion_Create`) y la de un cohete (`Rocket_Create`).
const LUZ_EXPLOSION: ([u8; 3], i16) = ([0x50, 0x28, 0xA], 0x96);
const LUZ_COHETE: ([u8; 3], i16) = ([0xB4, 0xA0, 0x10], 0x1F4);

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

/// El largo de las estelas de cada explosión (`var0` de `Explosion_Create`), por su dispersión.
pub fn largo_estelas(dispersion: i32) -> i32 {
    match dispersion {
        0x320 => 0x5000,
        0xF => 0x200,
        _ => 0x1000,
    }
}

/// `gpf12` de la GTE con `IR0 = s`: cada componente por `s` / 4096, en los IR de 16 bits (saturados).
pub fn gpf12(s: i32, v: [i32; 3]) -> [i32; 3] {
    let s = i64::from(s as i16);
    v.map(|c| ((s * i64::from(c as i16)) >> 12).clamp(-0x8000, 0x7FFF) as i32)
}

/// La dirección de las estelas de `Burst_Spawn`: la normal de la explosión (16 bits) a 4096 con
/// `VectorNormalSS` (la tabla de `1/√` de libgte) y llevada a `largo` / 4096 con `gpf12`.
pub fn direccion_rafaga(normal: [i32; 3], largo: i32) -> [i32; 3] {
    let n = sim::trig::vector_normal(normal.map(|c| i32::from(c as i16))).0;
    gpf12(largo, n)
}

/// Las dos imágenes de las estelas de `Burst_Create`: 31×31 en (0x3F0, 0x20) y (0x3F0, 0x40), CLUT en
/// (0x3F0, 0xFC) y (0x3F0, 0xFD). Suman.
pub const TEXTURA_ESTELA: [Textura; 2] = [
    Textura {
        uv: [((0x3F0u16 & 0x3F) << 2) as u8, 0x20],
        lado: 0x1E,
        clut: (0x3F0 >> 4) | (0xFC << 6),
    },
    Textura {
        uv: [((0x3F0u16 & 0x3F) << 2) as u8, 0x40],
        lado: 0x1E,
        clut: (0x3F0 >> 4) | (0xFD << 6),
    },
];

/// Una estela del estallido de una explosión: de `desde` (gris 0x40, abajo de la imagen) a `hasta`
/// (gris 0x20, arriba).
#[derive(Debug, Clone, PartialEq)]
pub struct Estela {
    pub desde: Vec3,
    pub hasta: Vec3,
    pub textura: Textura,
}

/// El estallido de estelas de una explosión (`Burst_Spawn(pos, normal, var0, 5, 3, 2, …)`): diez que
/// se ven tres pasos.
#[derive(Debug, Clone)]
struct Rafaga {
    estelas: Vec<Estela>,
    vida: u8,
}

/// Las imágenes de fuego, de humo y la escala de cada explosión de `Explosion_Create`, por su
/// dispersión (la de la simulación).
pub fn clase(dispersion: i32) -> (usize, usize, i32) {
    match dispersion {
        0x3C => (4, 4, 0x1_0000),
        0x320 => (0x12, 0x1E, 0x4_0000),
        0xF => (6, 0xA, 0x3000),
        0x82 => (0xA, 0xC, 0x1_0000),
        0x55 => (8, 0xA, 0x1_0000),
        _ => (6, 6, 0x1_0000),
    }
}

/// Un trozo o una nube de unos restos (`DebrisPart`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trozo {
    /// Posición y velocidad, 16.16; giro en los tres ejes, de 4096 por vuelta.
    pub pos: [i32; 3],
    pub vel: [i32; 3],
    pub ang: [i32; 3],
    pub vida: i32,
    pub espera: i32,
    pub muerto: bool,
    pub gris: u8,
    /// Un triángulo (las tres primeras esquinas) en vez de un cuadrado.
    pub tri: bool,
    /// Medio ancho y medio alto.
    pub ancho: i32,
    pub alto: i32,
}

/// Unos trozos o unas nubes (`DebrisGroup`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrupoRestos {
    pub trozos: Vec<Trozo>,
    pub escala: i32,
    pub roce: i32,
    pub gravedad: i32,
    pub caida_max: i32,
    pub giro: [i32; 3],
    pub textura: Textura,
    pub vivo: bool,
}

/// Unos restos: los trozos y, con las esquirlas, su humo.
#[derive(Debug, Clone)]
pub struct Restos3 {
    pub trozos: GrupoRestos,
    pub humo: Option<GrupoRestos>,
}

/// Restos a la vez como mucho con dos jugadores (`g_NumDebris`, LEVEL2P).
pub const RESTOS_2P: usize = 5;

/// Un trozo para dibujar: sus esquinas (tres o cuatro) en el mundo, su gris y su textura.
#[derive(Debug, Clone, PartialEq)]
pub struct DibujoTrozo {
    pub esquinas: Vec<Vec3>,
    pub gris: u8,
    pub textura: Textura,
}

/// Los trozos de las explosiones: 2×2 en (0x3FF, 0x3F) con la CLUT del fuego; los de las esquirlas y
/// del efecto 3: 16×16 en (0x3F4, 0xE0), CLUT en (0x3E0, 0xFE). Opacos.
pub const TEXTURA_TROZO: Textura = Textura {
    uv: [((0x3FFu16 & 0x3F) << 2) as u8, 0x3F],
    lado: 1,
    clut: (0x3E0 >> 4) | (0xFF << 6),
};
pub const TEXTURA_ESQUIRLA: Textura = Textura {
    uv: [((0x3F4u16 & 0x3F) << 2) as u8, 0xE0],
    lado: 0xF,
    clut: (0x3E0 >> 4) | (0xFE << 6),
};

/// `BRAKE_TO_0`: acerca `x` a 0 en `f`.
fn frenar(x: i32, f: i32) -> i32 {
    if x.abs() > f {
        if x > 0 { x - f } else { x + f }
    } else {
        0
    }
}

#[derive(Default)]
pub struct Estallidos {
    lista: Vec<Estallido>,
    restos: Vec<Restos3>,
    rafagas: Vec<Rafaga>,
    /// Pasos desde el último destello de pantalla (el de la explosión grande de los guiones).
    destello: Option<u8>,
    /// El número de la explosión siguiente.
    siguiente: u32,
    luz: Option<Luz>,
    /// Ha nacido una explosión en este paso (`g_DynLightOn`).
    nueva: bool,
    /// Dónde estaban los cohetes en el paso anterior, para ver cuáles son nuevos.
    cohetes: Vec<Vec3Fx>,
    azar: u32,
}

impl Estallidos {
    pub fn new() -> Self {
        Self {
            azar: 1,
            ..Default::default()
        }
    }

    /// La semilla del generador aparte.
    pub fn semilla(&self) -> u32 {
        self.azar
    }

    /// Pone la semilla del generador aparte.
    pub fn sembrar(&mut self, semilla: u32) {
        self.azar = semilla;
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

    /// Vuelve a empezar (`InitNewLife` borra todos los objetos): sin imágenes, restos, estelas,
    /// destello ni luz. El generador sigue.
    pub fn reiniciar(&mut self) {
        let azar = self.azar;
        *self = Self::new();
        self.azar = azar;
    }

    /// Un paso: crea los restos nuevos y avanza los trozos; avanza las imágenes y la luz de las
    /// explosiones de antes (`Explosion_Update`: la primera vez echa sus estelas) y crea las de las
    /// explosiones nuevas de la simulación (cada `Explosion_Create` es un objeto aparte), que empiezan a
    /// avanzar en el paso siguiente, como su luz.
    pub fn paso(
        &mut self,
        nuevas: &[sim::proyectil::Estallido],
        restos: &[(Vec3Fx, Restos)],
        dos_jugadores: bool,
    ) {
        // Los restos de antes (`Debris_Update`): cada grupo avanza mientras le quede algo; los que
        // empiezan el paso con los dos grupos acabados se borran.
        let mut lista = std::mem::take(&mut self.restos);
        lista.retain_mut(|r| {
            let mut sigue = false;
            if r.trozos.vivo {
                avanzar_restos(&mut r.trozos);
                sigue = true;
            }
            if let Some(h) = &mut r.humo
                && h.vivo
            {
                avanzar_restos(h);
                sigue = true;
            }
            sigue
        });
        self.restos = lista;
        // Los nuevos, que empiezan a avanzar en el paso siguiente.
        for &(pos, r) in restos {
            if let Some(r) = self.crear_restos([pos.x.0, pos.y.0, pos.z.0], r, dos_jugadores) {
                self.restos.push(r);
            }
        }
        for r in &mut self.rafagas {
            r.vida -= 1;
        }
        self.destello = self
            .destello
            .and_then(|d| d.checked_add(1))
            .filter(|&d| d < 6);
        self.rafagas.retain(|r| r.vida > 0);
        let mut lista = std::mem::take(&mut self.lista);
        for e in &mut lista {
            if let Some((normal, largo)) = e.rafaga.take() {
                let r = self.crear_rafaga(e.centro, normal, largo);
                self.rafagas.push(r);
            }
            if e.fuego.vivo {
                self.avanzar(&mut e.fuego);
            }
            if e.humo.vivo {
                self.avanzar(&mut e.humo);
            }
            if let Some(l) = &mut self.luz
                && l.dueno == Dueno::Explosion(e.id)
                && avanzar_luz(l, !e.fuego.vivo)
            {
                self.luz = None;
            }
        }
        lista.retain(|e| e.fuego.vivo || e.humo.vivo);
        // Al borrar la explosión que la tiene, la luz se apaga (`Obj_Delete`).
        if let Some(Luz {
            dueno: Dueno::Explosion(id),
            ..
        }) = self.luz
            && !lista.iter().any(|e| e.id == id)
        {
            self.luz = None;
        }
        self.nueva = !nuevas.is_empty();
        for n in nuevas {
            let centro = [n.pos.x.0, n.pos.y.0, n.pos.z.0];
            let mut e = self.crear(centro, n.dispersion);
            e.rafaga = Some((n.normal, largo_estelas(n.dispersion)));
            let (color, radio) = LUZ_EXPLOSION;
            self.luz = Some(Luz {
                dueno: Dueno::Explosion(e.id),
                color,
                radio,
                edad: 0,
            });
            lista.push(e);
            // El efecto 4 de los guiones, el único de dispersión 0x320, destella.
            if n.dispersion == 0x320 {
                self.destello = Some(0);
            }
        }
        self.lista = lista;
    }

    /// La luz de los cohetes y del V2 en este paso: el cohete nuevo la toma (`Rocket_Create`) y se
    /// apaga al borrarse el que la tiene; el V2 la toma mientras dura su estallido o su luz
    /// (`V2_Update`), y se apaga al borrarse.
    pub fn seguir_luz(&mut self, mundo: &sim::Mundo) {
        let cohetes: Vec<(Vec3Fx, Vec3Fx)> = mundo
            .proyectiles
            .iter()
            .filter(|p| p.clase == Clase::Cohete)
            .map(|p| (p.previo, p.pos))
            .collect();
        if let Some(l) = &mut self.luz
            && let Dueno::Cohete(pos) = l.dueno
        {
            match cohetes.iter().find(|c| c.0 == pos || c.1 == pos) {
                Some(c) => l.dueno = Dueno::Cohete(c.1),
                None => self.luz = None,
            }
        }
        for &(previo, pos) in &cohetes {
            if !self.cohetes.iter().any(|&a| a == previo || a == pos) {
                let (color, radio) = LUZ_COHETE;
                self.luz = Some(Luz {
                    dueno: Dueno::Cohete(pos),
                    color,
                    radio,
                    edad: 0,
                });
            }
        }
        self.cohetes = cohetes.into_iter().map(|c| c.1).collect();
        if let Some(Luz {
            dueno: Dueno::V2(k),
            ..
        }) = self.luz
            && mundo.objetos.get(k).and_then(|o| o.v2.as_ref()).is_none()
        {
            self.luz = None;
        }
        for (k, o) in mundo.objetos.iter().enumerate() {
            if let Some((color, radio)) = o.v2.as_ref().and_then(|v| v.luz_escena) {
                self.luz = Some(Luz {
                    dueno: Dueno::V2(k),
                    color,
                    radio: radio as i16,
                    edad: 0,
                });
            }
        }
    }

    /// La luz dinámica de este paso, si la hay: dónde está su dueño, su color y su radio al cuadrado
    /// (`radiusSq`, del radio de 16 bits).
    pub fn luz(&self, mundo: &sim::Mundo) -> Option<render::LuzDinamica> {
        let l = self.luz?;
        let pos = match l.dueno {
            Dueno::Explosion(id) => {
                let e = self.lista.iter().find(|e| e.id == id)?;
                e.centro.map(|c| (c >> 16) as f32)
            }
            Dueno::Cohete(p) => [p.x.0, p.y.0, p.z.0].map(|c| (c >> 16) as f32),
            Dueno::V2(k) => mundo.objetos.get(k)?.v2.as_ref()?.boca.map(f32::from),
        };
        let r = i32::from(l.radio);
        (r != 0).then(|| render::LuzDinamica {
            pos,
            color: l.color,
            radio2: (r * r) as f32,
        })
    }

    /// Si en este paso ha nacido una explosión, cuya luz quema las paredes (`g_DynLightOn`: la pone `Explosion_Create`
    /// y la quita el V2 al tomar la luz).
    pub fn quema(&self) -> bool {
        self.nueva && !matches!(self.luz.map(|l| l.dueno), None | Some(Dueno::V2(_)))
    }

    /// Los restos que hay ahora, en el orden en que se crearon.
    pub fn restos(&self) -> &[Restos3] {
        &self.restos
    }

    /// `Debris_Create` con los argumentos de cada caso: los trozos salen de ±`spread` con velocidad de
    /// −`speed` a −`speed` + 2 · `speedRnd` en cada eje (casi siempre hacia −x, arriba y −z, así en el
    /// original), viven de 25 a 34 pasos y casi la mitad son triángulos; las esquirlas echan además de
    /// 6 a 9 nubecillas, una por paso, que suben. Con dos jugadores, si ya hay [`RESTOS_2P`] no se
    /// crean (después de sacar el número de trozos y de nubes, que saca quien los pide).
    pub fn crear_restos(
        &mut self,
        pos: [i32; 3],
        clase: Restos,
        dos_jugadores: bool,
    ) -> Option<Restos3> {
        // (spread, cuántos, speed, speedRnd, gris, su azar, textura, escala, nubes)
        let (spread, n, speed, azar_v, gris, azar_gris, textura, escala, nubes) = match clase {
            Restos::Explosion { escala } => {
                let n = ((self.rand() * 5) >> 15) + 0xF;
                (5, n, 0x28, 0x19, 0x50, 0x1E, TEXTURA_TROZO, escala, 0)
            }
            Restos::Esquirlas => {
                let n = ((self.rand() * 3) >> 15) + 2;
                let nubes = ((self.rand() * 4) >> 15) + 6;
                (
                    1,
                    n,
                    0x1E,
                    0x19,
                    0xF,
                    0x64,
                    TEXTURA_ESQUIRLA,
                    0x1_0000,
                    nubes,
                )
            }
            Restos::Trozos => {
                let n = ((self.rand() * 5) >> 15) + 0xF;
                (5, n, 0x28, 0x19, 0xF, 0x64, TEXTURA_ESQUIRLA, 0x1_7FFF, 0)
            }
        };
        if dos_jugadores && self.restos.len() >= RESTOS_2P {
            return None;
        }
        let mut trozos = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let vida = ((self.rand() * 10) >> 15) + 0x19;
            let p: [i32; 3] = std::array::from_fn(|k| {
                pos[k].wrapping_add(self.rango(-spread, spread << 1) << 16)
            });
            let vel: [i32; 3] = std::array::from_fn(|_| self.rango(-speed, azar_v << 1) << 16);
            let ang: [i32; 3] = std::array::from_fn(|_| self.rand() >> 3);
            let g = gris + ((self.rand() * azar_gris) >> 15) as u8;
            let tri = ((self.rand() * 100) >> 15) >= 0x33;
            let ancho = ((self.rand() * 7) >> 15) + 5;
            let alto = ((self.rand() * 7) >> 15) + 5;
            trozos.push(Trozo {
                pos: p,
                vel,
                ang,
                vida,
                espera: 0,
                muerto: false,
                gris: g,
                tri,
                ancho,
                alto,
            });
        }
        let humo = (nubes > 0).then(|| {
            let mut v = Vec::new();
            for j in 0..nubes {
                let vida = ((self.rand() * 2) >> 15) + 0x14;
                // Así en el original: el signo va antes del desplazamiento (−2, −3 o −4).
                let sube = ((-(self.rand() * 2) >> 15) - 2) << 16;
                v.push(Trozo {
                    pos,
                    vel: [0, sube, 0],
                    ang: [0; 3],
                    vida,
                    espera: j,
                    muerto: false,
                    gris: 0,
                    tri: false,
                    ancho: 5,
                    alto: 6,
                });
            }
            GrupoRestos {
                trozos: v,
                escala: 0x1_0000,
                roce: 2,
                gravedad: -4,
                caida_max: 0x96_0000,
                giro: [0; 3],
                textura: TEXTURA_HUMO,
                vivo: true,
            }
        });
        Some(Restos3 {
            trozos: GrupoRestos {
                trozos,
                escala,
                roce: 0x2_0000,
                gravedad: 0x2_0000,
                caida_max: 0x4B_0000,
                giro: [0x96, 0x64, 0xC8],
                textura,
                vivo: true,
            },
            humo,
        })
    }

    /// `Burst_Spawn` y `Burst_Create` con 5 de cada imagen: cada estela sale de ±8 del centro y va a lo
    /// largo de la normal de la explosión (`inl_SetHitNormal`, de 0x28: la de su giro o la del choque)
    /// llevada a `largo` ([`direccion_rafaga`]), girada al azar en los tres ejes y multiplicada por 0x80 a
    /// 0x47C / 4096 ([`Estallidos::estelas_rafaga`]).
    fn crear_rafaga(&mut self, pos: [i32; 3], normal: [i32; 3], largo: i32) -> Rafaga {
        let dir = direccion_rafaga(normal, largo);
        let unidades = |p: [i32; 3]| Vec3::from(p.map(|c| c as f32 / 65536.0));
        let estelas = self
            .estelas_rafaga(pos, dir, 5)
            .into_iter()
            .map(|(tanda, desde, hasta)| Estela {
                desde: unidades(desde),
                hasta: unidades(hasta),
                textura: TEXTURA_ESTELA[tanda],
            })
            .collect();
        Rafaga { estelas, vida: 3 }
    }

    /// Las `2 · n` estelas de `Burst_Create` en `pos` (16.16) con la dirección `dir` (la de
    /// [`direccion_rafaga`]), en su orden: las `n` de la tanda 0 y luego las de la 1, sacadas a la vez
    /// (`INIT_BURST_SPRITE(i, 1)` e `INIT_BURST_SPRITE(j, 2)`). Cada una sale de `pos` ± 8 y llega a
    /// `dir` girada con `RotMatrix` (de 0 a 0xF80 en cada eje, de un `rand`) por `ApplyMatrixSV` y llevada
    /// a `s` / 4096 con `gpf12` (`s` de 0x80 a 0x47C): (tanda, desde, hasta) en 16.16.
    pub fn estelas_rafaga(
        &mut self,
        pos: [i32; 3],
        dir: [i32; 3],
        n: usize,
    ) -> Vec<(usize, [i32; 3], [i32; 3])> {
        let dir = dir.map(|c| c as i16);
        let mut tandas = [Vec::with_capacity(n), Vec::with_capacity(n)];
        for _ in 0..n {
            for t in &mut tandas {
                let r = self.rand();
                let desde = [
                    pos[0].wrapping_add(((r & 0xF) - 8) << 16),
                    pos[1].wrapping_add((((r >> 4) & 0xF) - 8) << 16),
                    pos[2].wrapping_add((((r >> 8) & 0xF) - 8) << 16),
                ];
                let s = ((self.rand() & 0xFF) + 0x20) << 2;
                let r = self.rand();
                let giro = [(r & 0x1F) << 7, (r << 2) & 0xF80, (r >> 3) & 0xF80];
                let a = sim::gte::aplicar_giro(&sim::gte::rot_xyz(giro), dir);
                let a = gpf12(s, a);
                let hasta = std::array::from_fn(|k| desde[k].wrapping_add(a[k] << 16));
                t.push((desde, hasta));
            }
        }
        let [a, b] = tandas;
        a.into_iter()
            .map(|(d, h)| (0, d, h))
            .chain(b.into_iter().map(|(d, h)| (1, d, h)))
            .collect()
    }

    /// El gris del destello de pantalla, que suma (`ScreenFlash_Create(1, 1, 2, 2, 0xC0…, 0x80…)`):
    /// tras un paso de espera, 0xC0 dos pasos, 0xA0 y 0x80 dos más. `ScreenFlash_Update` colorea la
    /// primitiva del búfer que se acaba de dibujar, así que cada color se ve un fotograma tarde.
    pub fn destello(&self) -> Option<u8> {
        match self.destello? {
            1 | 2 => Some(0xC0),
            3 => Some(0xA0),
            4 | 5 => Some(0x80),
            _ => None,
        }
    }

    /// Las estelas que se ven.
    pub fn estelas(&self) -> impl Iterator<Item = &Estela> {
        self.rafagas.iter().flat_map(|r| &r.estelas)
    }

    /// Los trozos que se ven (`Debris_Draw`): un cuadrado (o triángulo) de ±ancho × ±alto girado con su
    /// ángulo (`RotMatrixYXZ`) y a la escala del grupo, con su gris. `hondo` da la profundidad en la
    /// vista: no se dibuja el de la tercera esquina detrás de la cámara o a 0x1000 o más (su SZ, al
    /// doble, de 0x2000).
    pub fn trozos(&self, hondo: impl Fn(Vec3) -> f32) -> Vec<DibujoTrozo> {
        let mut out = Vec::new();
        for r in &self.restos {
            let g = &r.trozos;
            if !g.vivo {
                continue;
            }
            let s = (g.escala >> 4) as f32 / 4096.0;
            for t in &g.trozos {
                if t.muerto || t.espera != 0 {
                    continue;
                }
                let a = t
                    .ang
                    .map(|k| (k & 0xFFF) as f32 * std::f32::consts::TAU / 4096.0);
                let m = Mat3::from_euler(EulerRot::YXZ, a[1], a[0], a[2]);
                let c = Vec3::from(t.pos.map(|k| k as f32 / 65536.0));
                let (w, h) = (t.ancho as f32 * s, t.alto as f32 * s);
                let mut esquinas = vec![
                    c + m * Vec3::new(-w, -h, 0.0),
                    c + m * Vec3::new(w, -h, 0.0),
                    c + m * Vec3::new(-w, h, 0.0),
                ];
                let z = hondo(esquinas[2]) * 2.0;
                if z < 0.0 || (z as i32 >> 4) >= 0x200 {
                    continue;
                }
                if !t.tri {
                    esquinas.push(c + m * Vec3::new(w, h, 0.0));
                }
                out.push(DibujoTrozo {
                    esquinas,
                    gris: t.gris,
                    textura: g.textura,
                });
            }
        }
        out
    }

    /// `Explosion_Create`: las imágenes de fuego, todas a la vez (el retardo que suma `rand() >> 15`
    /// es siempre 0, pero gasta su número), y las de humo, que salen de 8 a 27 pasos después,
    /// repartidas en ±`dispersion`.
    pub fn crear(&mut self, pos: [i32; 3], d: i32) -> Estallido {
        let (fuegos, humos, escala) = clase(d);
        let cerca = |s: &mut Self| -> [i32; 3] {
            std::array::from_fn(|k| pos[k].wrapping_add(s.rango(-d, d << 1) << 16))
        };
        let mut fuego = Vec::with_capacity(fuegos);
        let mut acc = 0;
        for _ in 0..fuegos {
            let pos = cerca(self);
            let giro = ((self.rand() * 0x32) >> 15) - 0x19;
            let angulo = self.rand() >> 3;
            let apaga = (((self.rand() * 2) >> 15) + 3) << 16;
            let ancho = (((self.rand() * 0x64) >> 15) + 0x23) * 2;
            let alto = (((self.rand() * 0x64) >> 15) + 0x23) * 2;
            let espera = acc;
            acc += self.rand() >> 15;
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
                espera,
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
            id: {
                self.siguiente = self.siguiente.wrapping_add(1);
                self.siguiente
            },
            centro: pos,
            rafaga: None,
        }
    }

    /// `Explosion_UpdateParts`: la gravedad y el ciclo de brillo de cada imagen; el fuego se hincha
    /// hasta 170 y, al apagarse, cambia algo de tamaño y sube.
    pub fn avanzar(&mut self, g: &mut Grupo) {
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
    /// el humo. El medio tamaño en el mundo es la mitad de la imagen a la escala del grupo, × 2 por las
    /// filas de la matriz de la cámara (`Sprite_Draw`: el alto, a 0x600/960 en la vista, pasa por la
    /// fila de 5/4 y sale igual que el ancho). El fuego que se apaga tira a rojo. `alpha` es lo que va
    /// del paso al siguiente, para que suban suaves.
    pub fn dibujos(&self, alpha: f32) -> Vec<Dibujo> {
        let mut out = Vec::new();
        // Las nubecillas de las esquirlas, con el doble de lo que les queda de vida de gris.
        for h in self.restos.iter().filter_map(|r| r.humo.as_ref()) {
            if !h.vivo {
                continue;
            }
            let escala = (h.escala >> 4) as f32 / 4096.0;
            for t in &h.trozos {
                if t.muerto || t.espera != 0 {
                    continue;
                }
                out.push(Dibujo {
                    pos: Vec3::from(t.pos.map(|c| c as f32 / 65536.0))
                        + Vec3::Y * (t.vel[1] as f32 / 65536.0 * alpha),
                    medio: [medio(t.ancho, escala), medio(t.alto, escala)],
                    angulo: 0.0,
                    color: [(t.vida << 1).clamp(0, 255) as u8; 3],
                    textura: h.textura,
                });
            }
        }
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
                        medio: [medio(p.ancho, escala), medio(p.alto, escala)],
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

/// Medio lado en el mundo de una imagen de lado `lado` a `escala`: `lado >> 1` en la vista, × 2 por
/// la matriz de la cámara (`Sprite_Draw`).
pub fn medio(lado: i32, escala: f32) -> f32 {
    ((lado >> 1) * 2) as f32 * escala
}

/// Un paso de la luz de una explosión (`Explosion_Update`): 8 pasos crece y luego se apaga; con el
/// fuego acabado, la suelta (devuelve `true`). Los colores son bytes y el radio, de 16 bits.
fn avanzar_luz(l: &mut Luz, fuego_acabado: bool) -> bool {
    if l.edad < 8 {
        l.edad += 1;
        l.radio = l.radio.wrapping_add(0xAF);
        l.color[0] = l.color[0].wrapping_add(8);
        l.color[1] = l.color[1].wrapping_add(3);
        l.color[2] = l.color[2].wrapping_add(1);
        false
    } else {
        l.color[0] = l.color[0].wrapping_sub(4);
        l.color[1] = l.color[1].wrapping_sub(3);
        if l.color[2] != 0 {
            l.color[2] -= 1;
        }
        l.radio = l.radio.wrapping_sub(0x4B);
        fuego_acabado
    }
}

/// `Debris_UpdateParts`: cuenta la vida de cada trozo, y los que ya salieron caen (hasta su tope),
/// frenan en el plano y giran.
pub fn avanzar_restos(g: &mut GrupoRestos) {
    let mut vivo = false;
    for t in &mut g.trozos {
        if t.muerto {
            continue;
        }
        if t.vida != 0 {
            t.vida -= 1;
        } else {
            t.muerto = true;
        }
        if t.espera != 0 {
            t.espera -= 1;
        } else {
            if t.vel[1].abs() < g.caida_max.abs() && g.gravedad != 0 {
                t.vel[1] += g.gravedad;
            }
            for k in 0..3 {
                t.pos[k] = t.pos[k].wrapping_add(t.vel[k]);
            }
            t.vel[2] = frenar(t.vel[2], g.roce);
            t.vel[0] = frenar(t.vel[0], g.roce);
            for k in 0..3 {
                t.ang[k] += g.giro[k];
            }
        }
        vivo = true;
    }
    g.vivo = vivo;
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::proyectil::Estallido as Nueva;

    fn explosion(pos: [i16; 3], dispersion: i32) -> Nueva {
        Nueva {
            pos: Vec3Fx::de_unidades(pos),
            dispersion,
            normal: [0, 0, 0x28],
        }
    }

    #[test]
    fn el_fuego_crece_se_apaga_y_luego_el_humo() {
        let mut e = Estallidos::new();
        e.paso(&[explosion([0, -100, 500], 0x4B)], &[], false);
        assert_eq!(e.lista.len(), 1);
        e.paso(&[], &[], false);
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
            e.paso(&[], &[], false);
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

    /// Dos explosiones en el mismo sitio, una tras otra, son dos.
    #[test]
    fn la_misma_explosion_dos_veces_se_ve_dos_veces() {
        let mut e = Estallidos::new();
        let ex = [explosion([0, 0, 0], 0x55)];
        e.paso(&ex, &[], false);
        e.paso(&ex, &[], false);
        assert_eq!(e.lista.len(), 2);
    }

    #[test]
    fn los_restos_saltan_caen_y_se_acaban() {
        let mut e = Estallidos::new();
        let pos = Vec3Fx::de_unidades([0, 0, 0]);
        let hondo = |_: Vec3| 100.0;
        e.paso(&[], &[(pos, Restos::Explosion { escala: 0x1_7FFF })], false);
        let n = e.trozos(hondo).len();
        assert!((15..=19).contains(&n), "{n}");
        assert!(e.trozos(hondo).iter().all(|t| t.textura == TEXTURA_TROZO));
        // Lejos (o detrás) no se ven.
        assert!(e.trozos(|_| 4096.0).is_empty());
        assert!(e.trozos(|_| -1.0).is_empty());
        // Las esquirlas echan humo, una nube más por paso desde el siguiente al de crearlas.
        e.paso(&[], &[(pos, Restos::Esquirlas)], false);
        let humo = |e: &Estallidos| {
            e.dibujos(0.0)
                .iter()
                .filter(|d| d.textura == TEXTURA_HUMO)
                .count()
        };
        assert_eq!(humo(&e), 1);
        e.paso(&[], &[], false);
        assert_eq!(humo(&e), 2);
        // Al principio suben; luego caen.
        let alto = |e: &Estallidos| {
            e.trozos(hondo)
                .iter()
                .filter(|t| t.textura == TEXTURA_TROZO)
                .map(|t| t.esquinas[0].y)
                .sum::<f32>()
        };
        let antes = alto(&e);
        for _ in 0..25 {
            e.paso(&[], &[], false);
        }
        assert!(alto(&e) > antes);
        for _ in 0..20 {
            e.paso(&[], &[], false);
        }
        assert!(e.restos.is_empty());
    }

    /// Con dos jugadores, como mucho 5 restos a la vez (`g_NumDebris`).
    #[test]
    fn con_dos_jugadores_como_mucho_cinco_restos() {
        let mut e = Estallidos::new();
        let pos = Vec3Fx::de_unidades([0, 0, 0]);
        e.paso(&[], &[(pos, Restos::Esquirlas); 7], true);
        assert_eq!(e.restos.len(), RESTOS_2P);
        e.paso(&[], &[(pos, Restos::Esquirlas); 7], false);
        assert_eq!(e.restos.len(), RESTOS_2P + 7);
    }

    #[test]
    fn el_estallido_echa_diez_estelas_por_tres_pasos() {
        let mut e = Estallidos::new();
        // Las echa en su primera actualización, la del paso siguiente.
        e.paso(&[explosion([0, 0, 0], 0x55)], &[], false);
        assert_eq!(e.estelas().count(), 0);
        e.paso(&[], &[], false);
        assert_eq!(e.estelas().count(), 10);
        for t in e.estelas() {
            let l = (t.hasta - t.desde).length();
            assert!((120.0..1160.0).contains(&l), "{l}");
        }
        e.paso(&[], &[], false);
        e.paso(&[], &[], false);
        assert_eq!(e.estelas().count(), 10);
        e.paso(&[], &[], false);
        assert_eq!(e.estelas().count(), 0);
    }

    #[test]
    fn la_explosion_grande_destella() {
        let mut e = Estallidos::new();
        let mut grises = Vec::new();
        e.paso(&[explosion([0, 0, 0], 0x320)], &[], false);
        grises.push(e.destello());
        for _ in 0..7 {
            e.paso(&[], &[], false);
            grises.push(e.destello());
        }
        assert_eq!(
            grises,
            [
                None,
                Some(0xC0),
                Some(0xC0),
                Some(0xA0),
                Some(0x80),
                Some(0x80),
                None,
                None
            ]
        );
    }

    /// La luz de una explosión crece 8 pasos desde el siguiente al de crearla (de 0x96 a 0x60E de
    /// radio) y se apaga con el fuego.
    #[test]
    fn la_explosion_ilumina_y_se_apaga() {
        let mut e = Estallidos::new();
        let m = sim::Mundo::new(1);
        e.paso(&[explosion([10, 20, 30], 0x55)], &[], false);
        let l = e.luz(&m).expect("luz");
        assert_eq!(l.pos, [10.0, 20.0, 30.0]);
        assert_eq!(l.color, [0x50, 0x28, 0xA]);
        assert_eq!(l.radio2, (0x96 * 0x96) as f32);
        e.paso(&[], &[], false);
        let l = e.luz(&m).expect("luz");
        assert_eq!(l.color, [0x58, 0x2B, 0xB]);
        assert_eq!(l.radio2, ((0x96 + 0xAF) * (0x96 + 0xAF)) as f32);
        for _ in 0..7 {
            e.paso(&[], &[], false);
        }
        let l = e.luz(&m).expect("luz");
        assert_eq!(l.color, [0x90, 0x40, 0x12]);
        assert_eq!(l.radio2, (0x60E * 0x60E) as f32);
        let mut pasos = 0;
        while e.luz(&m).is_some() {
            e.paso(&[], &[], false);
            pasos += 1;
            assert!(pasos < 100);
        }
        assert!(!e.lista.is_empty());
        e.reiniciar();
        assert!(e.lista.is_empty());
    }
}
