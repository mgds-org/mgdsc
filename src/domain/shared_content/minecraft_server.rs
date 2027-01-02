use super::content_item::{ContentItem, parse_yaml};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MinecraftServer {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub host: String,
    pub port: u16,
    #[serde(skip_serializing)]
    pub published: bool,
    #[serde(skip_serializing)]
    pub must_work: bool,
}
impl ContentItem for MinecraftServer {
    fn parse(bytes: &[u8], slug: &str) -> io::Result<Self> {
        let server: Self = parse_yaml(bytes, slug, |s: &Self| &s.slug)?;
        let slug = &server.slug;
        let problem = if slug.is_empty()
            || matches!(slug.as_str(), "." | "..")
            || slug.chars().any(|c| {
                c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | '%' | '?' | '#')
            }) {
            "slug must be a nonempty URL path segment"
        } else if server.host.is_empty()
            || server
                .host
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | '?' | '#'))
        {
            "host must be a hostname or IP address without whitespace"
        } else if server.port == 0 {
            "port must be in 1..=65535"
        } else {
            return Ok(server);
        };
        Err(io::Error::new(io::ErrorKind::InvalidData, problem))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_server_metadata() {
        let yaml = include_str!(
            "../../resources_data/examples/minecraft_servers/minecraft_server.example.yaml"
        );
        assert!(MinecraftServer::parse(yaml.as_bytes(), "survival").is_ok());
        assert!(MinecraftServer::parse(yaml.as_bytes(), "other").is_err());
        for (old, new) in [
            ("25565", "0"),
            ("mc.example.com", "bad host"),
            ("published", "extra"),
            ("mustWork", "missing"),
        ] {
            assert!(MinecraftServer::parse(yaml.replace(old, new).as_bytes(), "survival").is_err());
        }
        for slug in ["..", "a/b", "bad slug", "a%20b"] {
            assert!(
                MinecraftServer::parse(yaml.replace("survival", slug).as_bytes(), slug).is_err()
            );
        }
    }
}
