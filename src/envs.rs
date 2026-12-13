use std::env;


pub enum Envs {
    MgdscConfig
}

impl Envs {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MgdscConfig => "MGDSC_CONFIG",
        }
    }

    pub fn get_env_val(self) -> Option<String> {
        match env::var(self.as_str()) {
            Ok(s) => Some(s),
            Err(_) => None,
        }
    }
}
