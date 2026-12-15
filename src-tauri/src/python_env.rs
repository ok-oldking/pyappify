use crate::{config_manager::GLOBAL_CONFIG_STATE, utils::error::Error};
pub use pyappify_builder::{get_supported_python_versions, setup_python_env};
pub use pyappify_core::pip::PIP_UPDATE_NEEDED_MARKER;
use std::path::Path;

pub async fn install_requirements(
    app_name: &str,
    requirements: &str,
    project_dir: &Path,
    pip_args: &str,
) -> Result<(), Error> {
    let config_state = GLOBAL_CONFIG_STATE.get().ok_or_else(|| {
        anyhow::anyhow!("GLOBAL_CONFIG_STATE not initialized. Call init_config_manager first.")
    })?;
    let (pip_cache_dir, pip_index_url) = {
        let config = config_state.lock().unwrap();
        let cache_dir = config.get_effective_pip_cache_dir();
        let index_url = config.get_effective_pip_index_url();
        (cache_dir, index_url)
    };
    let options = pyappify_core::pip::PipOptions {
        cache_dir: pip_cache_dir,
        index_url: pip_index_url,
    };
    pyappify_core::pip::install_requirements(
        app_name,
        requirements,
        project_dir,
        pip_args,
        options,
    )
    .await?;
    Ok(())
}
