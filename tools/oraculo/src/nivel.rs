//! El nivel del port (`M_L`: la carpeta `DATA\MSN<M>\LVL<L>` del disco) como `--mision` y `--nivel`
//! del nativo.
//!
//! El nativo pone `g_GameOpts.mission` como `Game_SetLaunch`: la ranura de la misión `m` (desde 0)
//! es `m` en las cinco primeras y `m + 1` en las demás (`tools/nativo/c/arranque.c`), y LEVEL carga la
//! carpeta `MSN<ranura + 1>`. Así `--mision 6` es `MSN7` y `--mision 8` es `MSN9`; `MSN6` no tiene
//! misión de un jugador.
//!
//! Los mapas de la partida a dos (`12_L`, `LEVEL2P`) van a `nativo_level2p` con `--escenario`.

/// El nivel de LEVEL2P que carga cada escenario de la partida a dos (`g_MultStage`, la tabla de `main`;
/// `tools/nativo/README.md`).
const NIVEL_DE_ESCENARIO: [u32; 7] = [3, 1, 2, 5, 4, 0, 6];

/// `--escenario` de `nativo_level2p` para el nivel `12_L` del port (el `L`-ésimo de LEVEL2P).
pub fn escenario_2p(id: &str) -> Option<u32> {
    let l: u32 = id.strip_prefix("12_")?.parse().ok()?;
    let nivel = l.checked_sub(1)?;
    NIVEL_DE_ESCENARIO
        .iter()
        .position(|&n| n == nivel)
        .map(|e| e as u32)
}

/// `--mision` y `--nivel` del nativo para el nivel `id` del port, si es de un jugador.
pub fn nativo(id: &str) -> Option<(u32, u32)> {
    let (m, l) = id.split_once('_')?;
    let (m, l): (u32, u32) = (m.parse().ok()?, l.parse().ok()?);
    let mision = match m {
        1..=5 => m,
        7..=9 => m - 1,
        _ => return None,
    };
    (1..=4).contains(&l).then_some((mision, l))
}

#[cfg(test)]
mod tests {
    #[test]
    fn carpetas() {
        assert_eq!(super::nativo("1_1"), Some((1, 1)));
        assert_eq!(super::nativo("5_4"), Some((5, 4)));
        assert_eq!(super::nativo("7_2"), Some((6, 2)));
        assert_eq!(super::nativo("9_4"), Some((8, 4)));
        assert_eq!(super::nativo("6_1"), None);
        assert_eq!(super::nativo("12_1"), None);
    }

    #[test]
    fn escenarios_de_la_partida_a_dos() {
        assert_eq!(super::escenario_2p("12_1"), Some(5));
        assert_eq!(super::escenario_2p("12_2"), Some(1));
        assert_eq!(super::escenario_2p("12_4"), Some(0));
        assert_eq!(super::escenario_2p("12_7"), Some(6));
        assert_eq!(super::escenario_2p("12_8"), None);
        assert_eq!(super::escenario_2p("1_1"), None);
    }
}
