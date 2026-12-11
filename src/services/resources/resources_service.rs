use std::sync::Arc;

use axum::body::Body;
use tokio_util::io::ReaderStream;

use crate::resources::error::ResourcesError;
use crate::resources::resource_type::ResourceType;
use crate::resources::resources_base_path::ResourcesBasePath;
use crate::resources::resources_cache::ResourcesCache;

/// A resource ready to be written to a response.
#[derive(Clone, Debug)]
pub struct ResourceData {
    /// The resource bytes; must not be modified.
    pub data: Arc<Vec<u8>>,
    /// The ETag of these bytes, or `None` for shared resources, which are
    /// never cached or hashed.
    pub etag: Option<String>,
    /// The content type derived from the file extension.
    pub content_type: &'static str,
}

/// Public API for serving static and shared resources.
///
/// The resource type is part of the contract:
///
/// - [`ResourceType::Static`] resources are served and may be cached;
/// - [`ResourceType::Shared`] resources are served but never cached;
/// - [`ResourceType::Content`] is deliberately not served. Content is
///   configuration data read by its own services, not an HTTP resource, so
///   there are no content methods here and every attempt to use a content base
///   path fails fast;
/// - [`ResourceType::Examples`] is not served either: example files are copied
///   out for the operator at startup.
///
/// Every method that takes a caller-supplied name runs it through
/// [`ResourcesBasePath::resolve`], so a name coming from a URL can never address
/// anything outside its own resource directory. Raw-path access is deliberately
/// not part of this API.
pub struct ResourcesService {
    cache: Arc<ResourcesCache>,
}

impl ResourcesService {
    /// Creates a new service backed by the given cache.
    pub fn new(cache: ResourcesCache) -> Self {
        Self {
            cache: Arc::new(cache),
        }
    }

    /// Loads a single file of a resource directory together with its ETag and
    /// content type.
    ///
    /// Returns `Ok(None)` when the name is empty or the file is missing, and an
    /// error when the base path is not servable or the name contains path
    /// traversal characters.
    pub fn get_resource(
        &self,
        base_path: ResourcesBasePath,
        name: &str,
    ) -> Result<Option<ResourceData>, ResourcesError> {
        require_servable(base_path)?;
        if name.is_empty() {
            return Ok(None);
        }

        let path = base_path.resolve(name)?;
        let entry = self
            .cache
            .get(base_path.resource_type(), &path, base_path.cache_policy())?;

        Ok(entry.map(|entry| ResourceData {
            data: entry.data,
            etag: entry.etag,
            content_type: Self::detect_mime_type(name),
        }))
    }

    /// Opens a shared map archive as an HTTP body backed by an open file.
    /// The caller supplies the response headers, including its content type.
    pub async fn stream_archive(&self, name: &str) -> Result<Option<Body>, ResourcesError> {
        if name.is_empty() {
            return Ok(None);
        }

        let path = ResourcesBasePath::MapArchives.resolve(name)?;
        let cache = Arc::clone(&self.cache);
        let file = tokio::task::spawn_blocking(move || cache.open_shared(&path))
            .await
            .map_err(|error| ResourcesError::Io(error.to_string()))??;
        Ok(file.map(|file| Body::from_stream(ReaderStream::new(tokio::fs::File::from_std(file)))))
    }

    /// Detects the MIME type from a file extension.
    pub fn detect_mime_type(filename: &str) -> &'static str {
        match file_extension(filename).as_str() {
            "html" | "htm" => "text/html; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "js" => "application/javascript; charset=utf-8",
            "json" => "application/json; charset=utf-8",
            "xml" => "application/xml; charset=utf-8",
            "txt" => "text/plain; charset=utf-8",
            "svg" => "image/svg+xml; charset=utf-8",
            "webmanifest" => "application/manifest+json; charset=utf-8",
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            "webp" => "image/webp",
            "avif" => "image/avif",
            "ico" => "image/x-icon",
            "woff" => "font/woff",
            "woff2" => "font/woff2",
            "ttf" => "font/ttf",
            "pdf" => "application/pdf",
            "zip" => "application/zip",
            _ => "application/octet-stream",
        }
    }

    /// Clears all cached resources.
    pub fn clear_cache(&self) {
        self.cache.clear();
    }

    /// Returns the files available in a resource directory.
    pub fn list_resources(
        &self,
        base_path: ResourcesBasePath,
    ) -> Result<Vec<String>, ResourcesError> {
        require_servable(base_path)?;
        self.cache
            .list_resources(base_path.resource_type(), base_path.base_path())
    }

    /// Returns a JSON array of the file names under `base_path`, with the base
    /// path stripped from each entry.
    ///
    /// Returns `Ok(None)` if serialization fails.
    pub fn list_as_json(
        &self,
        base_path: ResourcesBasePath,
    ) -> Result<Option<String>, ResourcesError> {
        let prefix = base_path.base_path();
        let resources = self.list_resources(base_path)?;
        let files: Vec<&str> = resources
            .iter()
            .map(|file| file.strip_prefix(prefix).unwrap_or(file))
            .collect();
        Ok(serde_json::to_string(&files).ok())
    }

    /// Reads a named file of a resource directory as UTF-8 text.
    fn get_text(
        &self,
        base_path: ResourcesBasePath,
        name: &str,
    ) -> Result<Option<String>, ResourcesError> {
        require_servable(base_path)?;
        if name.is_empty() {
            return Ok(None);
        }
        self.cache.get_text(
            base_path.resource_type(),
            &base_path.resolve(name)?,
            base_path.cache_policy(),
        )
    }

    /// Reads a named file of a resource directory as bytes.
    fn get_bytes(
        &self,
        base_path: ResourcesBasePath,
        name: &str,
    ) -> Result<Option<Arc<Vec<u8>>>, ResourcesError> {
        require_servable(base_path)?;
        if name.is_empty() {
            return Ok(None);
        }
        self.cache.get_binary(
            base_path.resource_type(),
            &base_path.resolve(name)?,
            base_path.cache_policy(),
        )
    }
}

/// Rejects content and examples before any lookup happens: content is not an
/// HTTP resource and must be read by its own service, while examples are copied
/// out by the unpacker and never served.
fn require_servable(base_path: ResourcesBasePath) -> Result<(), ResourcesError> {
    match base_path.resource_type() {
        ResourceType::Content | ResourceType::Examples => {
            Err(ResourcesError::NotServable(base_path.resource_type()))
        }
        ResourceType::Static | ResourceType::Shared => Ok(()),
    }
}

fn file_extension(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((_, extension)) if !extension.is_empty() => extension.to_ascii_lowercase(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::ResourcesService;

    #[tokio::test]
    async fn streams_archive_in_chunks_with_matching_contents() {
        use futures_util::StreamExt;
        use std::collections::HashMap;

        use super::{ResourceType, ResourcesBasePath, ResourcesCache, ResourcesError};

        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        let archives = shared.join("minecraft_maps_zips");
        std::fs::create_dir_all(&archives).unwrap();
        let contents = b"archive bytes".repeat(10_000);
        std::fs::write(archives.join("map.zip"), contents).unwrap();
        let service = ResourcesService::new(
            ResourcesCache::new(
                HashMap::from([
                    (ResourceType::Static, root.path().join("static")),
                    (ResourceType::Shared, shared),
                ]),
                1024,
            )
            .unwrap(),
        );

        let buffered = service
            .get_resource(ResourcesBasePath::MapArchives, "map.zip")
            .unwrap()
            .unwrap();
        let mut stream = service
            .stream_archive("map.zip")
            .await
            .unwrap()
            .unwrap()
            .into_data_stream();
        let mut offset = 0;
        let mut chunks = 0;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.unwrap();
            assert_eq!(&chunk[..], &buffered.data[offset..offset + chunk.len()]);
            offset += chunk.len();
            chunks += 1;
        }
        assert!(chunks > 1);
        assert_eq!(offset, buffered.data.len());
        assert!(
            service
                .stream_archive("missing.zip")
                .await
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            service.stream_archive("../map.zip").await,
            Err(ResourcesError::InvalidResourceName)
        ));
    }

    #[test]
    fn detects_common_mime_types() {
        assert_eq!(
            ResourcesService::detect_mime_type("index.html"),
            "text/html; charset=utf-8"
        );
        assert_eq!(ResourcesService::detect_mime_type("logo.PNG"), "image/png");
        assert_eq!(
            ResourcesService::detect_mime_type("archive.zip"),
            "application/zip"
        );
        assert_eq!(
            ResourcesService::detect_mime_type("unknown.bin"),
            "application/octet-stream"
        );
        assert_eq!(
            ResourcesService::detect_mime_type("no-extension"),
            "application/octet-stream"
        );
    }
}
