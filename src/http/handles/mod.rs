use std::fmt::Write;

use crate::http::error::ApiError;
use axum::{
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_TYPE, HeaderName},
    },
    response::{IntoResponse, Response},
};
use std::path::Path;

pub mod api_v0_discord_roles;
pub mod api_v0_health;
pub mod api_v0_shared_instructions;
pub mod api_v0_shared_minecraft_maps;
pub mod api_v0_shared_minecraft_screenshots;
pub mod api_v0_shared_minecraft_servers;
pub mod api_v0_shared_minecraft_worlds;
pub mod api_v0_status;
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

/// Builds an internal redirect for an inline file served by nginx.
pub(crate) fn inline_file_response(
    path: &Path,
    prefix: &str,
    content_type: &'static str,
) -> Response {
    let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
        return ApiError::Internal.into_response();
    };
    let mut uri = prefix.to_owned();
    for byte in filename.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").expect("writing to a String cannot fail");
        }
    }
    match HeaderValue::from_str(&uri) {
        Ok(uri) => (
            StatusCode::OK,
            [
                (HeaderName::from_static("x-accel-redirect"), uri),
                (CONTENT_TYPE, HeaderValue::from_static(content_type)),
            ],
        )
            .into_response(),
        Err(_) => ApiError::Internal.into_response(),
    }
}

/// Builds an internal redirect for an inline WebP preview.
pub(crate) fn preview_response(path: &Path, prefix: &str) -> Response {
    inline_file_response(path, prefix, "image/webp")
}
