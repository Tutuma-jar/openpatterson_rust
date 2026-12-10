//! Los colores animados de la escena (`AnimColor`, `Scene_UpdateAnimColors`): cada uno recorre su lista
//! de colores, cada color durante los pasos que dice su byte alto.

use serde::{Deserialize, Serialize};

/// Plazas de colores animados (`SceneDef.animColorTab`).
pub const PLAZAS: usize = 40;

/// Un color animado.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ColorAnimado {
    /// r, g, b y en el byte alto los pasos que dura. Vacía: no cambia.
    pub colores: Vec<u32>,
    pub indice: u32,
    pub color: u32,
    pub contador: i32,
}

/// Los [`PLAZAS`] colores animados de la escena.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ColoresAnimados {
    pub lista: Vec<ColorAnimado>,
}

impl ColoresAnimados {
    /// Un paso de lógica: cada color con lista avanza al siguiente cuando se le acaba el tiempo.
    pub fn paso(&mut self) {
        for c in &mut self.lista {
            if c.colores.is_empty() {
                continue;
            }
            c.contador -= 1;
            if c.contador <= 0 {
                c.indice += 1;
                if c.indice as usize >= c.colores.len() {
                    c.indice = 0;
                }
                let v = c.colores[c.indice as usize];
                c.contador = (v >> 24) as i32;
                c.color = v;
            }
        }
    }

    /// Los colores en curso (r, g, b).
    pub fn actuales(&self) -> Vec<[u8; 3]> {
        self.lista
            .iter()
            .map(|c| {
                let [r, g, b, _] = c.color.to_le_bytes();
                [r, g, b]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_color_dura_sus_pasos() {
        let mut c = ColoresAnimados {
            lista: vec![
                ColorAnimado {
                    colores: vec![0x0200_0001, 0x0100_0002],
                    indice: 0,
                    color: 0x0200_0001,
                    contador: 2,
                },
                ColorAnimado::default(),
            ],
        };
        let mut r = Vec::new();
        for _ in 0..5 {
            c.paso();
            r.push(c.actuales()[0][0]);
        }
        assert_eq!(r, [1, 2, 1, 1, 2]);
        assert_eq!(c.actuales()[1], [0, 0, 0]);
    }
}
