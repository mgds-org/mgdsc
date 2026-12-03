use serde::Serialize;

#[derive(Serialize)]
pub struct ApiV0StatusRes {
    pub status: String,
}
