use std::process::Command as StdCommand;
use tokio::process::Command as TokioCommand;

pub const PYTHON_ENVS_TO_REMOVE: [&str; 13] = [
    "PYTHONHOME",
    "PYTHONSTARTUP",
    "VIRTUAL_ENV",
    "PYTHONPATH",
    "PYTHONUSERBASE",
    "PYTHONCASEOK",
    "PYTHONHASHSEED",
    "PYTHONOPTIMIZE",
    "PYTHONVERBOSE",
    "PYTHONDEBUG",
    "PYTHONWARNINGS",
    "PYTHONIOENCODING",
    "PYTHONINSPECT",
];
pub trait RemovePythonEnvsExt {
    fn clear_python_envs(&mut self) -> &mut Self;
}
impl RemovePythonEnvsExt for StdCommand {
    fn clear_python_envs(&mut self) -> &mut Self {
        for env in PYTHON_ENVS_TO_REMOVE {
            self.env_remove(env);
        }
        #[cfg(windows)]
        crate::platform::configure_env(self);
        self.env("PYTHONNOUSERSITE", "1");
        self
    }
}
impl RemovePythonEnvsExt for TokioCommand {
    fn clear_python_envs(&mut self) -> &mut Self {
        self.as_std_mut().clear_python_envs();
        self
    }
}
