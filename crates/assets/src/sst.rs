//! Guiones de los menús `.SST` (29 en `DATA\GLOBAL.RSC`, `global\script\*.sst`).
//!
//! Un guion es una lista de registros seguidos, sin cabecera ni índice. Cada uno empieza por un `s32`
//! con su tipo (`REC_*`), y del tipo sale el tamaño: todos son fijos salvo la tabla (9), que lleva
//! `n` palabras detrás. La constructora del juego los recorre hasta el final del archivo y con ellos
//! monta la pantalla, sus elementos, imágenes, modelos, vídeos, tabla y actores (decomp: `REC_*` y
//! `MenuRec*`, `shell.h:592-754`; `Menu_Parse` 0x80049E90, `src/shell/menu.c:424`;
//! `docs/motor/menus.md`). Aquí solo se leen los registros: el orden (a qué elemento va cada imagen)
//! lo interpreta quien monte el menú.
//!
//! Los campos que el juego copia sin que nadie los lea se guardan como bytes crudos.

use crate::Error;
use crate::reader::Reader;

/// Color de la GPU (`CVECTOR`): r, g, b y el código.
pub type Color = [u8; 4];

/// `VECTOR` del SDK: x, y, z y relleno, en `s32`.
pub type Vector = [i32; 4];

const NAME: usize = 0x1C;

/// Aspecto de un modelo de menú (`ModelLook`, 0x2C bytes, `shell.h:243`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// Color del modelo (el cuarto byte es relleno).
    pub color: Color,
    /// Direcciones de las tres luces, una fila por luz (se cargan cambiadas de signo).
    pub light: [i16; 9],
    /// Color de cada luz, por columnas: R, G y B de la luz 0, de la 1 y de la 2 (0x1000 = 1).
    pub light_color: [u16; 9],
    /// Color de fondo (el cuarto byte es relleno).
    pub back: Color,
}

/// Un juego de luz de una pose, en 16.16 (`PoseLight`, `shell.h:325`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoseLight {
    pub back: Vector,
    pub dir: [Vector; 3],
    pub color: [Vector; 3],
}

/// Una pose de actor en 16.16 (`PoseFx`, 0x10C bytes, `shell.h:332`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pose {
    /// Los dos juegos de luz (`ActorTrack.altLight` elige).
    pub light: [PoseLight; 2],
    pub pos: Vector,
    pub rot: Vector,
    /// Centro de proyección.
    pub screen_x: i32,
    pub screen_y: i32,
    /// Escala, igual en los tres ejes.
    pub scale: i32,
}

/// Imagen de un elemento con la textura entera (`MenuRecImage`, 0x48 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub name: String,
    /// Es el rótulo del elemento; si no, una opción más.
    pub fixed: bool,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// UV giradas.
    pub rotated: u8,
    /// Usa `w` y `h`.
    pub sized: u8,
    /// Textura en el segundo `.rsc`.
    pub alt_rsc: u8,
    /// Posición en la tabla de ordenación.
    pub depth: i32,
    /// Los dos extremos del vaivén de color.
    pub from: Color,
    pub to: Color,
    /// Pasos del vaivén de color (-1: ninguno).
    pub pulse_period: i32,
}

/// Imagen recortada de la textura (`MenuRecSubImage`, 0x50 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubImage {
    pub name: String,
    pub fixed: bool,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Rectángulo de la textura.
    pub sub_x: i32,
    pub sub_y: i32,
    pub sub_w: i32,
    pub sub_h: i32,
    pub sized: u8,
    pub alt_rsc: u8,
    pub depth: i32,
    pub color: Color,
}

/// Caja de un elemento (`MenuRecBox`, 0x4C bytes). Ningún `.sst` del disco la usa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuBox {
    pub name: String,
    /// Es la caja fija del elemento.
    pub fixed: bool,
    /// +0x24..+0x44: `Menu_Parse` los copia a campos de `MenuBox` que nadie lee.
    pub unused: [u8; 0x20],
    pub depth: i32,
    pub color: Color,
}

/// Modelo 3D de un elemento (`MenuRecModel`, 0x118 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Es el modelo fijo del elemento.
    pub fixed: bool,
    /// Modelo en el segundo `.rsc`.
    pub alt_rsc: u8,
    /// Texturas en el segundo `.rsc`.
    pub tex_alt_rsc: u8,
    /// Recurso del modelo.
    pub name: String,
    /// Lista de texturas.
    pub tex_name: String,
    /// Tipo de modelo (`& 0x3F`) y banderas de `Model_Create`.
    pub flags: i32,
    /// Centro de proyección (0x7FFFFFFF: el de la pantalla).
    pub screen_x: i32,
    pub screen_y: i32,
    pub pos: [i32; 3],
    /// Giro inicial (solo se usa la palabra baja de cada uno).
    pub rot: [i32; 3],
    pub look: [Look; 2],
    /// Cuál de los dos aspectos se usa.
    pub variant: i32,
    /// +0xC0: se copia sin que nadie lo lea.
    pub unused_c0: i32,
    /// Semitransparente.
    pub semi: u8,
    /// Quinto argumento de `Model_Create`.
    pub ot_bias: i32,
    /// +0xCC..+0xF0: se copian sin que nadie los lea.
    pub unused_cc: [u8; 0x24],
    /// Escala (0x1000 = 1).
    pub scale: [i32; 3],
    /// Segunda lista de texturas (mapa de entorno).
    pub tex2_name: String,
}

/// Actor de la pantalla (`MenuRecActor`, 0x74 bytes): un modelo con una pista de claves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub name: String,
    pub tex_name: String,
    pub tex2_name: String,
    pub flags: i32,
    /// Recursos en el segundo `.rsc`.
    pub alt_rsc: u8,
    /// Lleva copia de sombra.
    pub has_shadow: u8,
    pub shadow_scale: Vector,
    pub ot_bias: i32,
}

/// Una clave de la pista del último actor (`MenuRecKey`, 0x124 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// Pasos hasta la clave siguiente.
    pub steps: i32,
    /// Animación del modelo.
    pub anim: i32,
    /// Mezcla de vértices.
    pub blend: i32,
    pub pose: Pose,
    /// Sonido de la clave y su argumento.
    pub sfx_id: i32,
    pub sfx_arg: i32,
}

/// Un registro del guion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record {
    /// 1 `REC_MENU` (0x20): pantalla nueva.
    Menu { name: String },
    /// 2 `REC_ITEM` (0x40): elemento de la pantalla en curso.
    Item {
        name: String,
        /// Pantalla a la que lleva.
        link: String,
        /// Estilo de dibujo (el juego lo limita a 0..=0xF).
        style: i32,
    },
    /// 3 `REC_IMAGE`.
    Image(Image),
    /// 4 `REC_BOX`.
    Box(MenuBox),
    /// 5 `REC_BACKDROP` (4): abre el elemento suelto `Menu.backdrop`.
    Backdrop,
    /// 6 `REC_SUB_IMAGE`.
    SubImage(SubImage),
    /// 7 `REC_MOVIE` (0x28): vídeo del elemento en curso.
    Movie {
        name: String,
        last_frame: i32,
        double_speed: i32,
    },
    /// 8 `REC_MODEL`.
    Model(Box<Model>),
    /// 9 `REC_TABLE` (0xC + 4·n): tabla de palabras de la pantalla.
    Table(Vec<u32>),
    /// 0xA `REC_ACTOR`.
    Actor(Actor),
    /// 0xB `REC_KEY`.
    Key(Box<Key>),
    /// 0xC `REC_OVERLAY` (4): abre el elemento suelto `Menu.overlay`.
    Overlay,
}

impl Record {
    /// El tipo `REC_*` del registro.
    pub fn kind(&self) -> u32 {
        match self {
            Record::Menu { .. } => 1,
            Record::Item { .. } => 2,
            Record::Image(_) => 3,
            Record::Box(_) => 4,
            Record::Backdrop => 5,
            Record::SubImage(_) => 6,
            Record::Movie { .. } => 7,
            Record::Model(_) => 8,
            Record::Table(_) => 9,
            Record::Actor(_) => 0xA,
            Record::Key(_) => 0xB,
            Record::Overlay => 0xC,
        }
    }
}

/// Lee todos los registros de un guion; el último debe acabar justo al final del archivo.
pub fn parse(data: &[u8]) -> Result<Vec<Record>, Error> {
    let mut r = Reader::new(data);
    let mut records = Vec::new();
    while r.remaining() > 0 {
        let at = r.pos();
        let rec = match r.u32()? {
            1 => Record::Menu {
                name: r.cstr(NAME)?,
            },
            2 => Record::Item {
                name: r.cstr(NAME)?,
                link: r.cstr(NAME)?,
                style: r.i32()?,
            },
            3 => Record::Image(image(&mut r)?),
            4 => Record::Box(menu_box(&mut r)?),
            5 => Record::Backdrop,
            6 => Record::SubImage(sub_image(&mut r)?),
            7 => Record::Movie {
                name: r.cstr(NAME)?,
                last_frame: r.i32()?,
                double_speed: r.i32()?,
            },
            8 => Record::Model(Box::new(model(&mut r)?)),
            9 => {
                let count = r.i32()?;
                let _ptr = r.u32()?; // lo rellena Menu_Parse al cargar
                let n = usize::try_from(count)
                    .ok()
                    .filter(|&n| n <= r.remaining() / 4)
                    .ok_or_else(|| Error::bad(at + 4, format!("tabla de {count} palabras")))?;
                Record::Table((0..n).map(|_| r.u32()).collect::<Result<_, _>>()?)
            }
            0xA => Record::Actor(actor(&mut r)?),
            0xB => Record::Key(Box::new(key(&mut r)?)),
            0xC => Record::Overlay,
            t => return Err(Error::bad(at, format!("registro de tipo {t}"))),
        };
        records.push(rec);
    }
    Ok(records)
}

fn color(r: &mut Reader) -> Result<Color, Error> {
    Ok(r.bytes(4)?.try_into().expect("4 bytes"))
}

fn vector(r: &mut Reader) -> Result<Vector, Error> {
    Ok([r.i32()?, r.i32()?, r.i32()?, r.i32()?])
}

fn vec3(r: &mut Reader) -> Result<[i32; 3], Error> {
    Ok([r.i32()?, r.i32()?, r.i32()?])
}

fn raw<const N: usize>(r: &mut Reader) -> Result<[u8; N], Error> {
    Ok(r.bytes(N)?.try_into().expect("N bytes"))
}

fn image(r: &mut Reader) -> Result<Image, Error> {
    let name = r.cstr(NAME)?;
    let fixed = r.u8()? != 0;
    r.skip(3)?;
    let [x, y, w, h] = vector(r)?;
    let rotated = r.u8()?;
    let sized = r.u8()?;
    let alt_rsc = r.u8()?;
    r.skip(1)?;
    Ok(Image {
        name,
        fixed,
        x,
        y,
        w,
        h,
        rotated,
        sized,
        alt_rsc,
        depth: r.i32()?,
        from: color(r)?,
        to: color(r)?,
        pulse_period: r.i32()?,
    })
}

fn sub_image(r: &mut Reader) -> Result<SubImage, Error> {
    let name = r.cstr(NAME)?;
    let fixed = r.u8()? != 0;
    r.skip(3)?;
    let [x, y, w, h] = vector(r)?;
    let [sub_x, sub_y, sub_w, sub_h] = vector(r)?;
    let sized = r.u8()?;
    let alt_rsc = r.u8()?;
    r.skip(2)?;
    Ok(SubImage {
        name,
        fixed,
        x,
        y,
        w,
        h,
        sub_x,
        sub_y,
        sub_w,
        sub_h,
        sized,
        alt_rsc,
        depth: r.i32()?,
        color: color(r)?,
    })
}

fn menu_box(r: &mut Reader) -> Result<MenuBox, Error> {
    let name = r.cstr(NAME)?;
    let fixed = r.u8()? != 0;
    r.skip(3)?;
    Ok(MenuBox {
        name,
        fixed,
        unused: raw(r)?,
        depth: r.i32()?,
        color: color(r)?,
    })
}

fn look(r: &mut Reader) -> Result<Look, Error> {
    let color = color(r)?;
    let mut light = [0; 9];
    for v in &mut light {
        *v = r.i16()?;
    }
    let mut light_color = [0; 9];
    for v in &mut light_color {
        *v = r.u16()?;
    }
    Ok(Look {
        color,
        light,
        light_color,
        back: self::color(r)?,
    })
}

fn model(r: &mut Reader) -> Result<Model, Error> {
    let fixed = r.u8()? != 0;
    let alt_rsc = r.u8()?;
    let tex_alt_rsc = r.u8()?;
    let name = r.cstr(NAME)?;
    let tex_name = r.cstr(NAME)?;
    r.skip(1)?;
    let flags = r.i32()?;
    let screen_x = r.i32()?;
    let screen_y = r.i32()?;
    let pos = vec3(r)?;
    let rot = vec3(r)?;
    let look = [look(r)?, look(r)?];
    let variant = r.i32()?;
    let unused_c0 = r.i32()?;
    let semi = r.u8()?;
    r.skip(3)?;
    Ok(Model {
        fixed,
        alt_rsc,
        tex_alt_rsc,
        name,
        tex_name,
        flags,
        screen_x,
        screen_y,
        pos,
        rot,
        look,
        variant,
        unused_c0,
        semi,
        ot_bias: r.i32()?,
        unused_cc: raw(r)?,
        scale: vec3(r)?,
        tex2_name: r.cstr(NAME)?,
    })
}

fn actor(r: &mut Reader) -> Result<Actor, Error> {
    let name = r.cstr(NAME)?;
    let tex_name = r.cstr(NAME)?;
    let tex2_name = r.cstr(NAME)?;
    let flags = r.i32()?;
    let alt_rsc = r.u8()?;
    let has_shadow = r.u8()?;
    r.skip(2)?;
    Ok(Actor {
        name,
        tex_name,
        tex2_name,
        flags,
        alt_rsc,
        has_shadow,
        shadow_scale: vector(r)?,
        ot_bias: r.i32()?,
    })
}

fn pose_light(r: &mut Reader) -> Result<PoseLight, Error> {
    Ok(PoseLight {
        back: vector(r)?,
        dir: [vector(r)?, vector(r)?, vector(r)?],
        color: [vector(r)?, vector(r)?, vector(r)?],
    })
}

fn key(r: &mut Reader) -> Result<Key, Error> {
    let steps = r.i32()?;
    let anim = r.i32()?;
    let blend = r.i32()?;
    let pose = Pose {
        light: [pose_light(r)?, pose_light(r)?],
        pos: vector(r)?,
        rot: vector(r)?,
        screen_x: r.i32()?,
        screen_y: r.i32()?,
        scale: r.i32()?,
    };
    Ok(Key {
        steps,
        anim,
        blend,
        pose,
        sfx_id: r.i32()?,
        sfx_arg: r.i32()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(d: &mut Vec<u8>, s: &str) {
        let mut b = [0u8; NAME];
        b[..s.len()].copy_from_slice(s.as_bytes());
        d.extend_from_slice(&b);
    }

    fn w(d: &mut Vec<u8>, v: i32) {
        d.extend_from_slice(&v.to_le_bytes());
    }

    /// Un guion con un registro de cada tipo, del tamaño que dice `shell.h`.
    fn guion() -> Vec<u8> {
        let mut d = Vec::new();
        w(&mut d, 1);
        name(&mut d, "mtitle");
        w(&mut d, 2);
        name(&mut d, "start");
        name(&mut d, "mplay");
        w(&mut d, 3);
        w(&mut d, 5);
        w(&mut d, 3);
        name(&mut d, "logo");
        d.extend_from_slice(&[1, 0, 0, 0]);
        for v in [10, 20, 30, 40] {
            w(&mut d, v);
        }
        d.extend_from_slice(&[1, 1, 0, 0]);
        w(&mut d, 7);
        d.extend_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
        w(&mut d, -1);
        w(&mut d, 4);
        name(&mut d, "caja");
        d.extend_from_slice(&[0; 4]);
        d.extend_from_slice(&[0xAB; 0x20]);
        w(&mut d, 9);
        d.extend_from_slice(&[9, 8, 7, 0]);
        w(&mut d, 6);
        name(&mut d, "trozo");
        d.extend_from_slice(&[0; 4]);
        for v in 1..=8 {
            w(&mut d, v);
        }
        d.extend_from_slice(&[1, 0, 0, 0]);
        w(&mut d, 2);
        d.extend_from_slice(&[1, 1, 1, 0]);
        w(&mut d, 7);
        name(&mut d, "intro");
        w(&mut d, 99);
        w(&mut d, 1);
        w(&mut d, 8);
        d.extend_from_slice(&[1, 0, 1]);
        name(&mut d, "clerka");
        name(&mut d, "tex");
        d.push(0);
        d.extend_from_slice(&[0x11; 0x118 - 0x40]);
        w(&mut d, 9);
        w(&mut d, 2);
        w(&mut d, 0);
        w(&mut d, 0x1234);
        w(&mut d, -5);
        w(&mut d, 0xA);
        name(&mut d, "clerkb");
        name(&mut d, "t1");
        name(&mut d, "t2");
        w(&mut d, 0x42);
        d.extend_from_slice(&[0, 1, 0, 0]);
        for v in [1, 2, 3, 0, 77] {
            w(&mut d, v);
        }
        w(&mut d, 0xB);
        w(&mut d, 30);
        w(&mut d, 2);
        w(&mut d, 0);
        for i in 0..0x10C / 4 {
            w(&mut d, i);
        }
        w(&mut d, 12);
        w(&mut d, 34);
        w(&mut d, 0xC);
        d
    }

    #[test]
    fn todos_los_registros() {
        let recs = parse(&guion()).unwrap();
        let kinds: Vec<u32> = recs.iter().map(Record::kind).collect();
        assert_eq!(kinds, [1, 2, 5, 3, 4, 6, 7, 8, 9, 0xA, 0xB, 0xC]);
        assert_eq!(
            recs[1],
            Record::Item {
                name: "start".into(),
                link: "mplay".into(),
                style: 3
            }
        );
        let Record::Image(img) = &recs[3] else {
            panic!()
        };
        assert!(img.fixed);
        assert_eq!((img.x, img.h, img.sized, img.depth), (10, 40, 1, 7));
        assert_eq!((img.to, img.pulse_period), ([4, 5, 6, 0], -1));
        let Record::Box(b) = &recs[4] else { panic!() };
        assert_eq!((b.unused[0], b.depth, b.color), (0xAB, 9, [9, 8, 7, 0]));
        let Record::SubImage(s) = &recs[5] else {
            panic!()
        };
        assert_eq!(
            (s.sub_h, s.sized, s.depth, s.color),
            (8, 1, 2, [1, 1, 1, 0])
        );
        let Record::Model(m) = &recs[7] else { panic!() };
        assert_eq!((m.name.as_str(), m.tex_name.as_str()), ("clerka", "tex"));
        assert!(m.fixed);
        assert_eq!(m.tex_alt_rsc, 1);
        assert_eq!(recs[8], Record::Table(vec![0x1234, 0xFFFF_FFFB]));
        let Record::Actor(a) = &recs[9] else { panic!() };
        assert_eq!(
            (a.flags, a.has_shadow, a.shadow_scale, a.ot_bias),
            (0x42, 1, [1, 2, 3, 0], 77)
        );
        let Record::Key(k) = &recs[10] else { panic!() };
        assert_eq!((k.steps, k.anim, k.sfx_id, k.sfx_arg), (30, 2, 12, 34));
        assert_eq!(k.pose.light[0].back, [0, 1, 2, 3]);
        assert_eq!(k.pose.pos, [56, 57, 58, 59]);
        assert_eq!(k.pose.scale, 66);
    }

    #[test]
    fn datos_cortados() {
        let d = guion();
        for n in [3, 0x1F, d.len() - 1] {
            assert!(parse(&d[..n]).is_err(), "cortado en {n}");
        }
        // Tabla que dice tener más palabras de las que hay.
        let mut t = Vec::new();
        for v in [9, 100, 0, 1] {
            w(&mut t, v);
        }
        assert!(parse(&t).is_err());
    }

    #[test]
    fn tipo_desconocido() {
        let mut d = Vec::new();
        w(&mut d, 0xD);
        assert!(matches!(parse(&d), Err(Error::Bad { offset: 0, .. })));
        assert_eq!(parse(&[]).unwrap(), []);
    }
}
