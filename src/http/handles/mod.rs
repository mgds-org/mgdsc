use std::fmt::Write;

use axum::http::HeaderValue;

pub mod api_v0_discord_roles;
pub mod api_v0_health;
pub mod api_v0_shared_minecraft_maps;
pub mod api_v0_shared_minecraft_worlds;
pub mod api_v0_status;
pub mod api_v0_status_minecraft_servers;
pub mod api_v0_version;

/// Builds `Content-Disposition: attachment` for a ZIP archive filename.
///
/// Browsers otherwise derive the download name from the URL path (`.../zip`),
/// which makes them save the file as `zip.zip`. Non-ASCII filenames are also
/// sent via RFC 5987 `filename*` with an ASCII fallback.
pub(crate) fn zip_content_disposition(filename: &str) -> Option<HeaderValue> {
    let fallback: String = filename
        .chars()
        .map(|character| {
            if character.is_ascii_graphic() && character != '"' && character != '\\' {
                character
            } else {
                '_'
            }
        })
        .collect();

    let mut value = format!("attachment; filename=\"{fallback}\"");
    if !filename.is_ascii() {
        let mut encoded = String::new();
        for byte in filename.bytes() {
            if byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'&'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
            {
                encoded.push(char::from(byte));
            } else {
                write!(encoded, "%{byte:02X}").expect("writing to a String cannot fail");
            }
        }
        write!(value, "; filename*=UTF-8''{encoded}").expect("writing to a String cannot fail");
    }

    HeaderValue::from_str(&value).ok()
}
