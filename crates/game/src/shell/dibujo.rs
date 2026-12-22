//! Cómo se dibuja y se recorre una pantalla de la shell (`menu_draw.c`, `screen.c` e `inlines.h` del
//! decomp): el vaivén de color (`ColorPulse_Step`), el fundido (`Fade_Draw`), los estilos de elemento
//! (`MenuItem_DrawStyle1`…`15`) con su orden en la tabla de ordenación, y el cursor (`Next`, `Prev`,
//! `Left`, `Right`).
//!
//! Aquí no se toca la GPU: el dibujo de una pantalla es una lista de [`Pieza`] (imágenes y los triángulos de
//! los actores, [`super::modelo`]) ya en el orden en que se pintan (el primero, debajo), que la aplicación
//! convierte en primitivas con las texturas cargadas.

use super::menus::{Elemento, Imagen, Pantalla};
use super::modelo::{Vista, dibujar_actores};

/// Estado de un vaivén de color entre dos colores (`ColorPulse`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pulso {
    pub actual: [u8; 3],
    valor: [i32; 3],
    paso: [i32; 3],
    pos: i32,
    vuelta: bool,
}

impl Pulso {
    /// Un vaivén a medias: el color, el valor (16.16) y el paso de cada componente, el paso del tramo y si
    /// el siguiente tramo va de vuelta (`ColorPulse`: `cur`, `val`, `step`, `pos`, `flip`).
    pub fn con_estado(
        actual: [u8; 3],
        valor: [i32; 3],
        paso: [i32; 3],
        pos: i32,
        vuelta: bool,
    ) -> Self {
        Self {
            actual,
            valor,
            paso,
            pos,
            vuelta,
        }
    }

    /// El estado como [`Pulso::con_estado`] lo recibe (sin el color).
    pub fn estado(&self) -> ([i32; 3], [i32; 3], i32, bool) {
        (self.valor, self.paso, self.pos, self.vuelta)
    }

    /// Un paso (`ColorPulse_Step`): un vaivén triangular de `2 · periodo` pasos; sin periodo, `desde`.
    pub fn paso(&mut self, desde: [u8; 3], hasta: [u8; 3], periodo: i32) -> [u8; 3] {
        if periodo <= 0 {
            self.actual = desde;
            return desde;
        }
        if self.pos == 0 {
            let (a, b) = if self.vuelta {
                (hasta, desde)
            } else {
                (desde, hasta)
            };
            for c in 0..3 {
                self.valor[c] = i32::from(a[c]) << 16;
                let d = (i32::from(b[c]) << 16) - (i32::from(a[c]) << 16);
                self.paso[c] = (d as f32 / periodo as f32) as i32;
            }
            self.vuelta = !self.vuelta;
        }
        for c in 0..3 {
            self.actual[c] = (self.valor[c] >> 16) as u8;
            self.valor[c] += self.paso[c];
        }
        self.pos += 1;
        if self.pos == periodo {
            self.pos = 0;
        }
        self.actual
    }
}

/// Pasos de un fundido (`g_FadeFrames`).
pub const PASOS_FUNDIDO: i32 = 6;

/// Hacia dónde va un fundido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sentido {
    Entrada,
    Salida,
}

/// El fundido a negro de la shell (`g_Fade`): un cuadro a pantalla completa que resta su color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fundido {
    pub sentido: Sentido,
    pub hecho: bool,
    pulso: Pulso,
}

impl Fundido {
    /// `Fade_StartIn` / `Fade_StartOut`.
    pub fn new(sentido: Sentido) -> Self {
        Self {
            sentido,
            hecho: false,
            pulso: Pulso::default(),
        }
    }

    fn extremos(&self) -> ([u8; 3], [u8; 3]) {
        match self.sentido {
            Sentido::Entrada => ([0xFF; 3], [0; 3]),
            Sentido::Salida => ([0; 3], [0xFF; 3]),
        }
    }

    /// Un paso de dibujo (`Fade_Draw`): lo que se resta este paso. Acaba (`hecho`) cuando el vaivén da
    /// la vuelta, al séptimo paso.
    pub fn paso(&mut self) -> u8 {
        let primero = self.pulso.pos == 0 && !self.pulso.vuelta;
        let antes = self.pulso.vuelta;
        let (a, b) = self.extremos();
        let c = self.pulso.paso(a, b, PASOS_FUNDIDO);
        if self.pulso.vuelta != antes && !primero {
            self.hecho = true;
        }
        c[0]
    }
}

/// Una imagen por pintar: la textura (por nombre), dónde, el color con que se modula y la
/// profundidad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dibujo {
    pub nombre: String,
    pub alt: bool,
    pub x: i32,
    pub y: i32,
    /// Tamaño pedido (`sized`); si no, el de la textura.
    pub tam: Option<[i32; 2]>,
    pub girada: bool,
    pub color: [u8; 3],
    pub profundidad: i32,
    /// Semitransparente, con la mezcla media ([`super::Imagen::semi`]).
    pub semi: bool,
}

/// Un triángulo de un modelo ya proyectado (el `POLY_GT3` de `Model_Draw`, model.c:1003-1046): sus tres
/// puntos de pantalla, sus coordenadas de textura, el color de cada vértice, la página y la paleta del archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Triangulo {
    pub xy: [[i16; 2]; 3],
    pub uv: [[u8; 2]; 3],
    pub colores: [[u8; 3]; 3],
    pub tpage: u16,
    pub clut: u16,
    /// `MODEL_SEMITRANS` (`SetSemiTrans`).
    pub semi: bool,
}

/// Lo que va a la tabla de ordenación: una imagen o un triángulo, con su entrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pieza {
    Imagen(Dibujo),
    Triangulo(Triangulo, i32),
}

impl Pieza {
    /// La entrada de la tabla.
    pub fn profundidad(&self) -> i32 {
        match self {
            Pieza::Imagen(d) => d.profundidad,
            Pieza::Triangulo(_, p) => *p,
        }
    }
}

/// Cómo se colorea una imagen (`MenuImage_Draw`): 0, `desde`; 1, el vaivén (que avanza); 2, `hasta`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Modo {
    Desde,
    Pulso,
    Hasta,
}

fn modo(sel: bool) -> Modo {
    if sel { Modo::Pulso } else { Modo::Desde }
}

/// Lo pedido en el orden de envío; [`ordenar`] lo pasa al orden de dibujo.
#[derive(Default)]
pub struct Lista {
    pub dibujos: Vec<Pieza>,
}

impl Lista {
    pub fn imagen(&mut self, img: &mut Imagen, m: Modo2) {
        self.poner(img, m.0);
    }

    fn poner(&mut self, img: &mut Imagen, m: Modo) {
        if img.oculta || img.vacia() {
            return;
        }
        let color = match m {
            Modo::Desde => img.desde,
            Modo::Hasta => img.hasta,
            Modo::Pulso => img.pulso.paso(img.desde, img.hasta, img.periodo),
        };
        self.dibujos.push(Pieza::Imagen(Dibujo {
            nombre: img.nombre.clone(),
            alt: img.alt,
            x: img.x,
            y: img.y,
            tam: img.ajustada.then_some([img.w, img.h]),
            girada: img.girada,
            color,
            profundidad: img.profundidad.clamp(0, 0x5FF),
            semi: img.semi,
        }));
    }

    /// Un triángulo de un modelo en la entrada `profundidad` de la tabla.
    pub fn triangulo(&mut self, t: Triangulo, profundidad: i32) {
        self.dibujos.push(Pieza::Triangulo(t, profundidad));
    }

    fn opcion(&mut self, e: &mut Elemento, m: Modo) {
        let i = e.opcion;
        if let Some(o) = e.opciones.get_mut(i) {
            self.poner(o, m);
        }
    }

    fn rotulo(&mut self, e: &mut Elemento, m: Modo) {
        if let Some(r) = &mut e.rotulo {
            self.poner(r, m);
        }
    }

    fn todas(&mut self, e: &mut Elemento, actual: Modo, otras: Modo) {
        let i = e.opcion;
        for (k, o) in e.opciones.iter_mut().enumerate() {
            self.poner(o, if k == i { actual } else { otras });
        }
    }

    /// Un elemento con su estilo (`MenuItem_DrawStyleN`); `false` con el estilo 0, que corta el
    /// dibujo de los que siguen (`Menu_DrawItems` devuelve -10).
    pub fn elemento(&mut self, e: &mut Elemento, cursor: bool) -> bool {
        use Modo::*;
        match e.estilo {
            1 | 4 => {
                self.rotulo(e, modo(cursor));
                self.opcion(e, modo(cursor));
            }
            7 => {
                self.rotulo(e, Pulso);
                self.opcion(e, Pulso);
            }
            2 => {
                self.rotulo(e, modo(cursor));
                if cursor {
                    self.opcion(e, Pulso);
                }
            }
            3 => {
                if cursor {
                    self.opcion(e, Pulso);
                } else {
                    self.rotulo(e, Desde);
                }
            }
            5 => {
                self.rotulo(e, modo(cursor));
                self.todas(e, Pulso, Desde);
            }
            6 => self.todas(e, modo(cursor), Desde),
            8 => {
                if cursor {
                    self.rotulo(e, Pulso);
                    self.opcion(e, Pulso);
                }
            }
            9 => {
                let m = if cursor { Hasta } else { Desde };
                self.rotulo(e, m);
                self.opcion(e, m);
            }
            10 => {
                self.rotulo(e, Pulso);
                self.todas(e, Pulso, Pulso);
            }
            11 | 13 => {
                if cursor {
                    self.rotulo(e, Pulso);
                }
                self.opcion(e, Pulso);
            }
            12 => {
                if cursor {
                    self.rotulo(e, Pulso);
                    self.todas(e, Pulso, Pulso);
                }
            }
            14 => {
                self.rotulo(e, Pulso);
                if cursor {
                    self.todas(e, Pulso, Pulso);
                }
            }
            15 => {
                self.rotulo(e, Pulso);
                self.opcion(e, modo(cursor));
            }
            _ => return false,
        }
        true
    }

    /// Lo suelto (fondo o primer plano): todas sus imágenes con el vaivén.
    pub fn suelto(&mut self, e: &mut Elemento) {
        for o in &mut e.opciones {
            self.poner(o, Modo::Pulso);
        }
    }

    /// Una pantalla entera como `Screen_Draw` (screen.c): primer plano, fondo, elementos y actores
    /// (`Menu_DrawActors`, con la vista de los modelos).
    pub fn pantalla(&mut self, p: &mut Pantalla, vista: &Vista) {
        if let Some(e) = &mut p.primer_plano {
            self.suelto(e);
        }
        if let Some(e) = &mut p.fondo {
            self.suelto(e);
        }
        let cursor = p.cursor;
        for (i, e) in p.elementos.iter_mut().enumerate() {
            if e.oculto {
                continue;
            }
            let elegido = i == cursor || e.encendido;
            if !self.elemento(e, elegido) {
                break;
            }
        }
        dibujar_actores(&mut p.actores, vista, self);
    }

    /// Una imagen suelta, con su color `desde` (los números de la evaluación).
    pub fn fija(&mut self, img: &mut Imagen) {
        self.poner(img, Modo::Desde);
    }

    /// En el orden en que se pintan (`DrawOTag` desde la entrada 0x5FF): primero lo más profundo y,
    /// a igual profundidad, lo último que se envió (cada `addPrim` va a la cabeza de su entrada).
    pub fn ordenar(mut self) -> Vec<Pieza> {
        let mut idx: Vec<usize> = (0..self.dibujos.len()).collect();
        idx.sort_by_key(|&i| {
            (
                std::cmp::Reverse(self.dibujos[i].profundidad()),
                std::cmp::Reverse(i),
            )
        });
        let mut d: Vec<Option<Pieza>> = self.dibujos.drain(..).map(Some).collect();
        idx.into_iter().filter_map(|i| d[i].take()).collect()
    }
}

/// Envoltorio público del modo, para quien dibuje imágenes sueltas con el vaivén.
#[derive(Clone, Copy)]
pub struct Modo2(Modo);

impl Modo2 {
    pub const DESDE: Modo2 = Modo2(Modo::Desde);
    pub const PULSO: Modo2 = Modo2(Modo::Pulso);
    pub const HASTA: Modo2 = Modo2(Modo::Hasta);
}

/// El siguiente elemento habilitado, dando la vuelta (`Next`); sin otro, se queda.
pub fn siguiente(p: &mut Pantalla) {
    let n = p.elementos.len();
    for k in 1..=n {
        let i = (p.cursor + k) % n;
        if !p.elementos[i].deshabilitado {
            p.cursor = i;
            return;
        }
    }
}

/// El anterior habilitado (`Prev`).
pub fn anterior(p: &mut Pantalla) {
    let n = p.elementos.len();
    for k in 1..=n {
        let i = (p.cursor + n * 2 - k) % n;
        if !p.elementos[i].deshabilitado {
            p.cursor = i;
            return;
        }
    }
}

/// La opción siguiente habilitada del elemento (`Right`).
pub fn derecha(e: &mut Elemento) {
    let n = e.opciones.len();
    for k in 1..=n {
        let i = (e.opcion + k) % n;
        if !e.opciones[i].deshabilitada {
            e.opcion = i;
            return;
        }
    }
}

/// La anterior (`Left`).
pub fn izquierda(e: &mut Elemento) {
    let n = e.opciones.len();
    for k in 1..=n {
        let i = (e.opcion + n * 2 - k) % n;
        if !e.opciones[i].deshabilitada {
            e.opcion = i;
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vaiven_triangular() {
        let mut p = Pulso::default();
        let v: Vec<u8> = (0..10).map(|_| p.paso([100; 3], [164; 3], 4)[0]).collect();
        assert_eq!(v, [100, 116, 132, 148, 164, 148, 132, 116, 100, 116]);
    }

    #[test]
    fn fundidos_de_siete_pasos() {
        let mut f = Fundido::new(Sentido::Entrada);
        let mut v = Vec::new();
        while !f.hecho {
            v.push(f.paso());
        }
        assert_eq!(v, [255, 212, 170, 127, 85, 42, 0]);
        let mut f = Fundido::new(Sentido::Salida);
        let mut v = Vec::new();
        while !f.hecho {
            v.push(f.paso());
        }
        assert_eq!(v, [0, 42, 85, 127, 170, 212, 255]);
    }
}
