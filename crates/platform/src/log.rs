//! Registro: `env_logger` en escritorio, consola del navegador en web.

/// Inicia el registro. Se puede llamar más de una vez: las siguientes no hacen nada.
pub fn init() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let env = env_logger::Env::default()
            .default_filter_or("info,wgpu_core=warn,wgpu_hal=error,naga=warn");
        let _ = env_logger::Builder::from_env(env).try_init();
    }

    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
        let _ = console_log::init_with_level(log::Level::Info);
    }
}
