//! Correr una grabación en los dos lados: el port (estados por paso con [`crate::volcado`]) y el
//! nativo (con su entrada, en segundo plano y sin ventana).

use std::path::{Path, PathBuf};

use sim::Grabacion;

use crate::entrada::{self, Entrada};
use crate::volcado::{self, EstadoPort};

/// Los estados del port al reproducir `g` desde su arranque: el de antes del primer paso y uno tras
/// cada paso, como `game::partida::reproducir` (al ganar un nivel sigue en el siguiente).
pub fn port<R: std::io::Read + std::io::Seek>(
    disco: &mut disc::Disc<R>,
    g: &Grabacion,
) -> Result<Vec<EstadoPort>, String> {
    let o = &g.arranque.partida;
    let mut nivel = game::nivel::cargar_con(disco, &g.arranque.nivel, o.armas, o.personajes)?;
    let mut mundo = game::partida::crear(&nivel, &g.arranque);
    let mut esc = game::escenario::escenario(&nivel);
    let mut v = vec![volcado::estado_con(&mundo, Some(&esc))];
    for c in &g.comandos {
        mundo.paso(&esc, c);
        v.push(volcado::estado_con(&mundo, Some(&esc)));
        game::partida::seguir(disco, &g.arranque, &mut nivel, &mut esc, &mut mundo)?;
    }
    Ok(v)
}

/// Los archivos que deja una corrida del nativo.
#[derive(Debug, Clone)]
pub struct Salidas {
    pub entrada: PathBuf,
    pub traza: PathBuf,
    pub llamadas: PathBuf,
    pub cobertura: PathBuf,
    /// La línea final del nativo (`nativo: pasos hechos; …`).
    pub resumen: String,
    /// Los pasos de la grabación que fueron con un mando aproximado.
    pub aproximados: usize,
}

/// Corre el nativo `exe` con la grabación `g` (jugador 0) y deja sus salidas en `dir` con el
/// prefijo `nombre`. `extra` va tal cual a su línea de órdenes (p. ej. `--vectores`).
pub fn nativo(
    exe: &Path,
    disco: &Path,
    g: &Grabacion,
    dir: &Path,
    nombre: &str,
    extra: &[String],
) -> Result<Salidas, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // La partida a dos va a `nativo_level2p`, junto a `exe`, con los dos mandos.
    let dos = crate::nivel::escenario_2p(&g.arranque.nivel).is_some();
    let exe2 = exe.with_file_name(format!(
        "nativo_level2p{}",
        exe.extension()
            .map_or(String::new(), |x| format!(".{}", x.to_string_lossy()))
    ));
    let exe = if dos { exe2.as_path() } else { exe };
    let e = Entrada::de_grabacion(g, 0)?;
    let e2 = if dos {
        Some(Entrada::de_grabacion(g, 1)?)
    } else {
        None
    };
    let ruta = |sufijo: &str| dir.join(format!("{nombre}.{sufijo}.txt"));
    let s = Salidas {
        entrada: ruta("entrada"),
        traza: ruta("traza"),
        llamadas: ruta("llamadas"),
        cobertura: ruta("cobertura"),
        resumen: String::new(),
        aproximados: e.aproximados.len() + e2.as_ref().map_or(0, |e| e.aproximados.len()),
    };
    let cabecera = format!(
        "{nombre}: nivel {}, semilla {}, {} pasos; {} con mando aproximado",
        g.arranque.nivel,
        g.arranque.semilla,
        e.pasos.len(),
        e.aproximados.len()
    );
    let texto_entrada = match &e2 {
        Some(e2) => e.texto_dos(e2, &cabecera),
        None => e.texto(&cabecera),
    };
    std::fs::write(&s.entrada, texto_entrada)
        .map_err(|x| format!("{}: {x}", s.entrada.display()))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--disco")
        .arg(disco)
        .args(entrada::opciones_nativo(g)?)
        .arg("--pasos")
        .arg(g.comandos.len().to_string())
        .arg("--entrada")
        .arg(&s.entrada)
        .arg("--traza")
        .arg(&s.traza)
        // La traza tras el trabajo de fondo de `Frame_Sync` (mensajes de guion y cola de aparición), como el port,
        // que lo hace dentro del paso (`tools/nativo/FORMATO.md`).
        .arg("--traza-tras-espera")
        .arg("--llamadas")
        .arg(&s.llamadas)
        .arg("--cobertura")
        .arg(&s.cobertura)
        .args(extra);
    sin_ventana(&mut cmd);
    let out = cmd
        .output()
        .map_err(|x| format!("{}: {x}", exe.display()))?;
    let texto = String::from_utf8_lossy(&out.stdout);
    let resumen = texto
        .lines()
        .rfind(|l| l.starts_with("nativo:"))
        .unwrap_or("")
        .to_string();
    match out.status.code() {
        // 0: pasos hechos; 2: el nivel acabó antes (`level_entry` volvió) o no llegó a los pasos.
        Some(0 | 2) => Ok(Salidas { resumen, ..s }),
        c => Err(format!(
            "el nativo salió con {c:?}: {resumen}\n{}",
            String::from_utf8_lossy(&out.stderr)
        )),
    }
}

/// Sin consola propia: las pruebas no abren ventanas ni roban el foco.
fn sin_ventana(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`.
        const SIN_VENTANA: u32 = 0x0800_0000;
        cmd.creation_flags(SIN_VENTANA);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}
