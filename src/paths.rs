use std::{env, path::PathBuf};

#[derive(Clone, Debug)]
pub struct Paths {
    pub home: PathBuf,
    pub socket: PathBuf,
    pub chrome_profile: PathBuf,
    pub inbox: PathBuf,
}

impl Paths {
    pub fn new(home: PathBuf) -> Self {
        Self {
            socket: home.join("ainotate.sock"),
            chrome_profile: home.join("chrome-profile"),
            inbox: home.join("inbox"),
            home,
        }
    }

    pub fn from_env() -> Self {
        let home = env::var_os("AINOTATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .expect("Set AINOTATE_HOME when the user has no home directory")
                    .join(".ainotate")
            });
        let mut paths = Self::new(home);
        if let Some(socket) = env::var_os("AINOTATE_SOCKET") {
            paths.socket = socket.into();
        }
        paths
    }
}
