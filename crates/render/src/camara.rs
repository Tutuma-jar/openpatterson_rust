//! Cámara del dibujo: posición y orientación en coordenadas del mundo de la PlayStation (enteros, +Y
//! hacia abajo) y su proyección.

use glam::{Mat4, Vec3, Vec4};

/// Tangente de la mitad del campo de visión vertical del original: la pantalla mide 240 líneas, la
/// distancia de proyección es 0x190 y la fila «arriba» de la matriz de la cámara va × 5/8
/// (decomp: InitDisplay, Camera_BuildMatrix): 120 / (400 · 5/8) = 0,48. En horizontal sale
/// 256 / 400 = 0,64, una relación 4:3; en pantallas más anchas se ve más a los lados.
pub const TAN_HALF_FOV_Y: f32 = 0.48;

/// Lo menos que se deja encoger la vista: con el punto de al lado en la línea de la mirada, el original no tiene
/// derecha ni vertical y lo pone todo en el centro de la pantalla.
const ESCALA_MIN: f32 = 1.0 / 4096.0;

/// Plano cercano, en unidades del mundo.
const NEAR: f32 = 8.0;

/// Paso de las coordenadas del mundo de la PS1 (+Y abajo) a un espacio con +Y arriba (de mano izquierda:
/// X a la derecha, Z adelante).
const FLIP: Mat4 = Mat4::from_cols(Vec4::X, Vec4::NEG_Y, Vec4::Z, Vec4::W);

/// Cámara libre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Posición del ojo, en unidades del mundo de la PS1.
    pub pos: Vec3,
    /// Giro a la derecha alrededor del eje vertical, en radianes (0: mirando hacia +Z).
    pub yaw: f32,
    /// Cabeceo hacia arriba, en radianes.
    pub pitch: f32,
    /// Alabeo alrededor de la mirada, en radianes: lo que gira la vertical de la pantalla desde la de
    /// la guiñada y el cabeceo (la cámara de la muerte, con su punto lateral, `Camera_BuildMatrix`).
    pub roll: f32,
    /// Tangente de la mitad del campo de visión vertical: la de la distancia de proyección (el zum).
    pub tan_half_fov_y: f32,
    /// Lo que encogen la derecha y la vertical de la matriz de la vista del original (`Camera_BuildMatrix` no las
    /// normaliza): 1 en primera persona; en la cámara de la muerte, menos si el punto de al lado no queda
    /// perpendicular a la mirada. Todo sale en la pantalla más pequeño, hacia el centro, como con un campo de visión
    /// mayor ([`Camera::tan_pantalla`]).
    pub escala: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pos: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            tan_half_fov_y: TAN_HALF_FOV_Y,
            escala: 1.0,
        }
    }
}

impl Camera {
    /// Hacia dónde mira, en coordenadas de la PS1.
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(sy * cp, -sp, cy * cp)
    }

    /// Derecha en el plano horizontal, en coordenadas de la PS1.
    pub fn right(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(cy, 0.0, -sy)
    }

    /// Hacia abajo en la pantalla, en coordenadas de la PS1: sin alabeo, la mirada × la derecha.
    pub fn down(&self) -> Vec3 {
        let f = self.forward();
        let d0 = f.cross(self.right()).normalize_or_zero();
        let (s, c) = self.roll.sin_cos();
        d0 * c + f.cross(d0) * s
    }

    /// El alabeo que pone abajo en la pantalla la dirección `down` (coordenadas de la PS1), con la guiñada y
    /// el cabeceo de `self`.
    pub fn roll_to(&self, down: Vec3) -> f32 {
        let f = self.forward();
        let d0 = f.cross(self.right()).normalize_or_zero();
        d0.cross(down).dot(f).atan2(d0.dot(down))
    }

    /// Matriz de vista: del mundo de la PS1 al espacio de la cámara (X derecha, Y arriba, Z adelante).
    pub fn view(&self) -> Mat4 {
        let eye = FLIP.transform_point3(self.pos);
        let dir = FLIP.transform_vector3(self.forward());
        let up = if self.roll == 0.0 {
            Vec3::Y
        } else {
            FLIP.transform_vector3(-self.down())
        };
        glam::camera::lh::view::look_to_mat4(eye, dir, up) * FLIP
    }

    /// La tangente de la mitad del campo de visión vertical con que se ve la pantalla: la del zum, abierta por lo
    /// que encoge la matriz de la vista ([`Camera::escala`]).
    pub fn tan_pantalla(&self) -> f32 {
        self.tan_half_fov_y / self.escala.max(ESCALA_MIN)
    }

    /// Proyección con Z invertida (1 cerca, 0 en el infinito) para una relación de aspecto ancho / alto.
    pub fn projection(&self, aspect: f32) -> Mat4 {
        let fov_y = 2.0 * self.tan_pantalla().atan();
        glam::camera::lh::proj::directx::perspective_infinite_reverse(fov_y, aspect, NEAR)
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.projection(aspect) * self.view()
    }

    /// Fila que da la profundidad SZ del GTE desde un punto del mundo: la distancia a lo largo de la
    /// mirada × 2, porque las filas de la matriz de la cámara original van × 2 (decomp:
    /// Camera_BuildMatrix). La usa la niebla.
    pub fn sz_row(&self) -> Vec4 {
        self.view().row(2) * 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn mira_hacia_z_con_y_hacia_abajo() {
        let cam = Camera {
            pos: Vec3::new(10.0, -20.0, 30.0),
            ..Default::default()
        };
        let v = cam.view();
        // Un punto delante queda en +Z de la vista; uno por encima (Y menor en la PS1), en +Y.
        assert!(close(
            v.transform_point3(Vec3::new(10.0, -20.0, 130.0)),
            Vec3::new(0.0, 0.0, 100.0)
        ));
        assert!(close(
            v.transform_point3(Vec3::new(10.0, -70.0, 30.0)),
            Vec3::new(0.0, 50.0, 0.0)
        ));
        // Y la derecha de la PS1 (+X), a la derecha.
        assert!(close(
            v.transform_point3(Vec3::new(15.0, -20.0, 30.0)),
            Vec3::new(5.0, 0.0, 0.0)
        ));
        assert_eq!(cam.sz_row().dot(Vec4::new(10.0, -20.0, 130.0, 1.0)), 200.0);
    }

    #[test]
    fn guinada_y_cabeceo() {
        let cam = Camera {
            yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        assert!(close(cam.forward(), Vec3::X));
        assert!(close(cam.right(), Vec3::NEG_Z));
        let cam = Camera {
            pitch: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        assert!(close(cam.forward(), Vec3::NEG_Y), "mirar arriba es −Y");
    }

    #[test]
    fn alabeo() {
        let cam = Camera::default();
        assert!(close(cam.down(), Vec3::Y));
        // Con la derecha hacia abajo (+Y), la vertical de la pantalla se tumba un cuarto de vuelta.
        let r = cam.roll_to(Vec3::NEG_X);
        let cam = Camera { roll: r, ..cam };
        assert!(close(cam.down(), Vec3::NEG_X));
        let v = cam.view();
        // Lo que está a la derecha en el mundo sale arriba en la vista.
        let p = v.transform_point3(Vec3::new(10.0, 0.0, 100.0));
        assert!(p.y.abs() > 9.0 && p.x.abs() < 1e-3, "{p}");
    }

    #[test]
    fn campo_de_vision_del_original() {
        let cam = Camera::default();
        let vp = cam.view_proj(4.0 / 3.0);
        // Un punto a z = 400 y 192 unidades arriba (0,48 · 400) cae en el borde superior; a 256 a la
        // derecha (0,64 · 400), en el derecho.
        let p = vp.project_point3(Vec3::new(0.0, -192.0, 400.0));
        assert!((p.y - 1.0).abs() < 1e-4, "{p}");
        let p = vp.project_point3(Vec3::new(256.0, 0.0, 400.0));
        assert!((p.x - 1.0).abs() < 1e-4, "{p}");
    }
}
