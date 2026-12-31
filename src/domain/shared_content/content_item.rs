use serde::de::DeserializeOwned;
use std::io;
pub trait ContentItem: Sized {
    fn parse(bytes: &[u8], slug: &str) -> io::Result<Self>;
}

/// for markdown.
impl ContentItem for String {
    fn parse(bytes: &[u8], _slug: &str) -> io::Result<Self> {
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "markdown must be valid UTF-8"))
    }
}

pub(super) fn parse_yaml<T: DeserializeOwned>(
    bytes: &[u8],
    slug: &str,
    get_slug: fn(&T) -> &str,
) -> io::Result<T> {
    let item = serde_yaml::from_slice(bytes)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("invalid YAML: {e}")))?;
    let actual = get_slug(&item);
    if actual != slug {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("slug {actual:?} must match filename slug {slug:?}"),
        ));
    }
    Ok(item)
}

pub(super) fn validate_checksum(checksum: &str) -> io::Result<()> {
    if checksum.len() != 64 || !checksum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "zipSha256 must contain exactly 64 hexadecimal characters",
        ));
    }
    Ok(())
}
