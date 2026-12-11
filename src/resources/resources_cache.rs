use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::cache_policy::CachePolicy;
use super::error::ResourcesError;
use super::etags;
use super::lookup_order::LookupOrder;
use super::resource_type::ResourceType;
use super::resources_loader::ResourcesLoader;

/// Default total budget (100 MiB) for retained resource bytes.
pub const DEFAULT_MAX_CACHEABLE_SIZE: u64 = 100 * 1024 * 1024;
const MAX_ENTRIES: usize = 1024;
const HIT_TTL: Duration = Duration::from_secs(60);
const MISS_TTL: Duration = Duration::from_secs(5);

/// A loaded resource: its bytes and, for cacheable types, the ETag computed
/// once at load time. The bytes are shared with every caller and must not be
/// modified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub data: Arc<Vec<u8>>,
    /// The quoted ETag value, or `None` for [`ResourceType::Shared`] entries,
    /// which are never cached and never hashed.
    pub etag: Option<String>,
}

/// Cache key that keeps equal relative paths in different roots apart.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    resource_type: ResourceType,
    path: String,
}

#[derive(Debug)]
struct CachedEntry {
    entry: Option<Entry>,
    loaded_at: Instant,
}

impl CachedEntry {
    fn size(&self) -> u64 {
        self.entry
            .as_ref()
            .map_or(0, |entry| entry.data.capacity() as u64)
    }

    fn is_fresh(&self) -> bool {
        self.loaded_at.elapsed()
            < if self.entry.is_some() {
                HIT_TTL
            } else {
                MISS_TTL
            }
    }
}

type InFlight = Arc<OnceLock<Option<Entry>>>;

#[derive(Debug, Default)]
struct CacheState {
    entries: HashMap<Key, CachedEntry>,
    loading: HashMap<Key, InFlight>,
    retained_bytes: u64,
}

impl CacheState {
    fn remove(&mut self, key: &Key) {
        if let Some(entry) = self.entries.remove(key) {
            self.retained_bytes -= entry.size();
        }
    }

    fn insert(&mut self, key: Key, entry: Option<Entry>, budget: u64) {
        let cached = CachedEntry {
            entry,
            loaded_at: Instant::now(),
        };
        let size = cached.size();
        if size > budget {
            return;
        }

        while self.entries.len() >= MAX_ENTRIES || size > budget - self.retained_bytes {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.loaded_at)
                .map(|(key, _)| key.clone())
                .expect("capacity exceeded with entries present");
            self.remove(&oldest);
        }
        self.retained_bytes += size;
        self.entries.insert(key, cached);
    }
}

/// Thread-safe cache layer for resources, keyed by [`ResourceType`] and path.
///
/// The resource type is part of the contract, not just metadata:
///
/// - [`ResourceType::Static`] is read from the static root with the usual
///   embedded fallback and may be cached;
/// - [`ResourceType::Content`] is never served by this class. Content is
///   configuration data owned by its own services, not an HTTP resource;
/// - [`ResourceType::Examples`] is never served either: example files are
///   copied out for the operator by the unpacker;
/// - [`ResourceType::Shared`] is read from the shared root and is **never
///   cached**, even when the caller asks for [`CachePolicy::Cache`]. Shared
///   files are large and are served by nginx, so retaining their bytes would be
///   a bug.
///
/// Only bytes are cached — callers answer with bytes, so keeping a decoded copy
/// would both duplicate memory and re-encode on every response. Text is decoded
/// on demand, always as UTF-8.
///
/// The byte budget and entry limit apply to retained entries. Hits expire after
/// one minute and misses after five seconds. Concurrent cacheable reads of a
/// missing key share a single load.
#[derive(Debug)]
pub struct ResourcesCache {
    loaders: HashMap<ResourceType, ResourcesLoader>,
    max_cacheable_size: u64,
    cache: Mutex<CacheState>,
}

impl ResourcesCache {
    /// Creates a cache with an explicit root per served resource type.
    ///
    /// A [`ResourceType::Static`] root is required. A [`ResourceType::Shared`]
    /// root is optional: when it is absent, shared lookups fail with a clear
    /// error instead of silently reading from static. `Content` and `Examples`
    /// roots are deliberately not used because those types are not served.
    pub fn new(
        roots: HashMap<ResourceType, PathBuf>,
        max_cacheable_size: u64,
    ) -> Result<Self, ResourcesError> {
        let Some(static_root) = roots.get(&ResourceType::Static) else {
            return Err(ResourcesError::MissingStaticRoot);
        };

        if let Some(shared_root) = roots.get(&ResourceType::Shared)
            && (shared_root == static_root
                || shared_root.starts_with(static_root)
                || static_root.starts_with(shared_root))
        {
            return Err(ResourcesError::NestedRoots);
        }

        let mut loaders = HashMap::new();
        loaders.insert(
            ResourceType::Static,
            ResourcesLoader::with_order(static_root, LookupOrder::DiskFirst),
        );
        if let Some(shared_root) = roots.get(&ResourceType::Shared) {
            loaders.insert(
                ResourceType::Shared,
                ResourcesLoader::with_order(shared_root, LookupOrder::DiskOnly),
            );
        }

        Ok(Self {
            loaders,
            max_cacheable_size,
            cache: Mutex::default(),
        })
    }

    /// Gets a resource entry, honouring the type's cache rules and the given
    /// policy.
    ///
    /// Returns `Ok(None)` when the resource does not exist or the path is
    /// empty, and an error for `Content`/`Examples` and unconfigured roots.
    pub fn get(
        &self,
        resource_type: ResourceType,
        path: &str,
        policy: CachePolicy,
    ) -> Result<Option<Entry>, ResourcesError> {
        if matches!(
            resource_type,
            ResourceType::Content | ResourceType::Examples
        ) {
            return Err(ResourcesError::NotServable(resource_type));
        }
        if path.is_empty() {
            return Ok(None);
        }

        let loader = self.loader(resource_type)?;
        let load = || {
            loader.load_binary(path).map(|data| Entry {
                etag: (resource_type != ResourceType::Shared).then(|| etags::of(&data)),
                data: Arc::new(data),
            })
        };

        if resource_type == ResourceType::Shared || policy != CachePolicy::Cache {
            return Ok(load());
        }

        let key = Key {
            resource_type,
            path: path.to_owned(),
        };
        Ok(self.get_or_load(key, load))
    }

    fn get_or_load(&self, key: Key, load: impl FnOnce() -> Option<Entry>) -> Option<Entry> {
        let flight = {
            let mut cache = self.lock_cache();
            if let Some(cached) = cache.entries.get(&key) {
                if cached.is_fresh() {
                    return cached.entry.clone();
                }
                cache.remove(&key);
            }
            Arc::clone(cache.loading.entry(key.clone()).or_default())
        };

        // Only the readers for this key wait for disk I/O and hashing.
        let entry = flight.get_or_init(load).clone();
        let mut cache = self.lock_cache();
        // A clear may have removed this flight and started a new generation.
        if cache
            .loading
            .get(&key)
            .is_some_and(|active| Arc::ptr_eq(active, &flight))
        {
            cache.loading.remove(&key);
            cache.insert(key, entry.clone(), self.max_cacheable_size);
        }
        entry
    }

    /// Gets binary data, honouring the type's cache rules and the given policy.
    pub fn get_binary(
        &self,
        resource_type: ResourceType,
        path: &str,
        policy: CachePolicy,
    ) -> Result<Option<Arc<Vec<u8>>>, ResourcesError> {
        Ok(self
            .get(resource_type, path, policy)?
            .map(|entry| entry.data))
    }

    /// Gets the resource decoded as UTF-8 text.
    pub fn get_text(
        &self,
        resource_type: ResourceType,
        path: &str,
        policy: CachePolicy,
    ) -> Result<Option<String>, ResourcesError> {
        Ok(self
            .get(resource_type, path, policy)?
            .map(|entry| String::from_utf8_lossy(&entry.data).into_owned()))
    }

    /// Checks current resource availability without populating the cache.
    pub fn exists(&self, resource_type: ResourceType, path: &str) -> Result<bool, ResourcesError> {
        if matches!(
            resource_type,
            ResourceType::Content | ResourceType::Examples
        ) {
            return Err(ResourcesError::NotServable(resource_type));
        }
        if path.is_empty() {
            return Ok(false);
        }
        Ok(self.loader(resource_type)?.exists(path))
    }

    pub(crate) fn open_shared(&self, path: &str) -> Result<Option<File>, ResourcesError> {
        Ok(self.loader(ResourceType::Shared)?.open_disk(path)?)
    }

    /// Returns the resources available under the given directory of a type.
    pub fn list_resources(
        &self,
        resource_type: ResourceType,
        base_path: &str,
    ) -> Result<Vec<String>, ResourcesError> {
        if matches!(
            resource_type,
            ResourceType::Content | ResourceType::Examples
        ) {
            return Err(ResourcesError::NotServable(resource_type));
        }
        Ok(self.loader(resource_type)?.list_resources(base_path))
    }

    /// Checks if a resource lookup is cached, including a cached miss.
    pub fn is_cached(&self, resource_type: ResourceType, path: &str) -> bool {
        if matches!(
            resource_type,
            ResourceType::Content | ResourceType::Examples
        ) || path.is_empty()
        {
            return false;
        }
        let key = Key {
            resource_type,
            path: path.to_owned(),
        };
        let mut cache = self.lock_cache();
        if cache.entries.get(&key).is_some_and(CachedEntry::is_fresh) {
            return true;
        }
        cache.remove(&key);
        false
    }

    // region static shortcuts

    /// Gets a [`ResourceType::Static`] entry, cached subject to the default policy.
    pub fn get_static(&self, path: &str) -> Result<Option<Entry>, ResourcesError> {
        self.get(ResourceType::Static, path, CachePolicy::Cache)
    }

    /// Gets a [`ResourceType::Static`] entry, honouring the given policy.
    pub fn get_static_with(
        &self,
        path: &str,
        policy: CachePolicy,
    ) -> Result<Option<Entry>, ResourcesError> {
        self.get(ResourceType::Static, path, policy)
    }

    /// Gets [`ResourceType::Static`] binary data with the default policy.
    pub fn get_static_binary(&self, path: &str) -> Result<Option<Arc<Vec<u8>>>, ResourcesError> {
        self.get_binary(ResourceType::Static, path, CachePolicy::Cache)
    }

    /// Gets a [`ResourceType::Static`] resource as UTF-8 text.
    pub fn get_static_text(&self, path: &str) -> Result<Option<String>, ResourcesError> {
        self.get_text(ResourceType::Static, path, CachePolicy::Cache)
    }

    /// Checks whether a [`ResourceType::Static`] resource exists.
    pub fn exists_static(&self, path: &str) -> Result<bool, ResourcesError> {
        self.exists(ResourceType::Static, path)
    }

    /// Checks whether a [`ResourceType::Static`] lookup is cached.
    pub fn is_static_cached(&self, path: &str) -> bool {
        self.is_cached(ResourceType::Static, path)
    }

    /// Lists [`ResourceType::Static`] resources under the given directory.
    pub fn list_static_resources(&self, base_path: &str) -> Result<Vec<String>, ResourcesError> {
        self.list_resources(ResourceType::Static, base_path)
    }

    // endregion

    /// The total budget for retained resource bytes.
    pub fn max_cacheable_size(&self) -> u64 {
        self.max_cacheable_size
    }

    /// Clears all cached resources.
    pub fn clear(&self) {
        let previous = std::mem::take(&mut *self.lock_cache());
        drop(previous);
    }

    fn loader(&self, resource_type: ResourceType) -> Result<&ResourcesLoader, ResourcesError> {
        self.loaders
            .get(&resource_type)
            .ok_or(ResourcesError::NoRootForType(resource_type))
    }

    fn lock_cache(&self) -> MutexGuard<'_, CacheState> {
        self.cache.lock().unwrap_or_else(|error| error.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::{DEFAULT_MAX_CACHEABLE_SIZE, ResourcesCache};
    use crate::resources::cache_policy::CachePolicy;
    use crate::resources::error::ResourcesError;
    use crate::resources::resource_type::ResourceType;

    fn cache() -> ResourcesCache {
        let mut roots = HashMap::new();
        roots.insert(
            ResourceType::Static,
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-static"),
        );
        roots.insert(
            ResourceType::Shared,
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-shared"),
        );
        ResourcesCache::new(roots, DEFAULT_MAX_CACHEABLE_SIZE).unwrap()
    }

    #[test]
    fn requires_a_static_root() {
        let error = ResourcesCache::new(HashMap::new(), 0).unwrap_err();
        assert_eq!(error, ResourcesError::MissingStaticRoot);
    }

    #[test]
    fn rejects_nested_shared_root() {
        let root = PathBuf::from("/tmp/root");
        let mut roots = HashMap::new();
        roots.insert(ResourceType::Static, root.clone());
        roots.insert(ResourceType::Shared, root.join("shared"));
        let error = ResourcesCache::new(roots, 0).unwrap_err();
        assert_eq!(error, ResourcesError::NestedRoots);
    }

    #[test]
    fn content_is_not_servable() {
        let cache = cache();
        assert_eq!(
            cache.get(ResourceType::Content, "x", CachePolicy::Cache),
            Err(ResourcesError::NotServable(ResourceType::Content))
        );
    }

    #[test]
    fn missing_static_file_returns_none_and_is_cached_as_miss() {
        let cache = cache();
        assert!(cache.get_static("does/not/exist").unwrap().is_none());
        assert!(cache.is_static_cached("does/not/exist"));
    }
    #[test]
    fn existence_is_checked_without_caching_and_binary_reads_share_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ResourcesCache::new(
            HashMap::from([(ResourceType::Static, dir.path().to_owned())]),
            DEFAULT_MAX_CACHEABLE_SIZE,
        )
        .unwrap();
        let path = dir.path().join("text.txt");
        std::fs::write(&path, b"hello \xff").unwrap();
        assert!(cache.exists_static("text.txt").unwrap());
        assert!(!cache.is_static_cached("text.txt"));

        let bytes = cache.get_static_binary("text.txt").unwrap().unwrap();
        let entry = cache.get_static("text.txt").unwrap().unwrap();
        assert!(std::sync::Arc::ptr_eq(&bytes, &entry.data));
        assert_eq!(
            cache.get_static_text("text.txt").unwrap().unwrap(),
            "hello �"
        );

        std::fs::remove_file(path).unwrap();
        assert!(!cache.exists_static("text.txt").unwrap());
    }

    #[test]
    fn evicts_by_byte_budget_and_entry_limit() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ResourcesCache::new(
            HashMap::from([(ResourceType::Static, dir.path().to_owned())]),
            6,
        )
        .unwrap();
        for name in ["first", "second"] {
            std::fs::write(dir.path().join(name), b"four").unwrap();
            assert!(cache.get_static(name).unwrap().is_some());
        }
        assert!(!cache.is_static_cached("first"));
        assert!(cache.is_static_cached("second"));

        for i in 0..super::MAX_ENTRIES {
            assert!(cache.get_static(&format!("missing-{i}")).unwrap().is_none());
        }
        assert!(!cache.is_static_cached("second"));
        assert_eq!(cache.lock_cache().entries.len(), super::MAX_ENTRIES);
        assert_eq!(cache.lock_cache().retained_bytes, 0);
    }

    #[test]
    fn a_miss_expires_and_clear_invalidates_loaded_entries() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ResourcesCache::new(
            HashMap::from([(ResourceType::Static, dir.path().to_owned())]),
            DEFAULT_MAX_CACHEABLE_SIZE,
        )
        .unwrap();
        let path = dir.path().join("appears");
        assert!(cache.get_static("appears").unwrap().is_none());
        std::fs::write(&path, b"new").unwrap();
        assert!(cache.get_static("appears").unwrap().is_none());
        cache
            .lock_cache()
            .entries
            .values_mut()
            .next()
            .unwrap()
            .loaded_at -= super::MISS_TTL;
        assert!(!cache.is_static_cached("appears"));
        assert_eq!(&*cache.get_static("appears").unwrap().unwrap().data, b"new");

        std::fs::write(path, b"updated").unwrap();
        cache.clear();
        assert_eq!(
            &*cache.get_static("appears").unwrap().unwrap().data,
            b"updated"
        );
    }

    #[test]
    fn concurrent_readers_share_a_load_even_when_the_result_exceeds_the_budget() {
        use std::sync::{Arc, mpsc};
        use std::time::{Duration, Instant};

        let dir = tempfile::tempdir().unwrap();
        let cache = ResourcesCache::new(
            HashMap::from([(ResourceType::Static, dir.path().to_owned())]),
            1,
        )
        .unwrap();
        let key = super::Key {
            resource_type: ResourceType::Static,
            path: "large".into(),
        };
        let (started, loading) = mpsc::channel();
        let (release, proceed) = mpsc::channel();

        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                cache.get_or_load(key.clone(), move || {
                    started.send(()).unwrap();
                    proceed.recv_timeout(Duration::from_secs(5)).unwrap();
                    Some(super::Entry {
                        data: Arc::new(vec![1, 2]),
                        etag: None,
                    })
                })
            });
            loading.recv_timeout(Duration::from_secs(5)).unwrap();
            let second =
                scope.spawn(|| cache.get_or_load(key.clone(), || panic!("unexpected second load")));

            let start = Instant::now();
            while cache
                .lock_cache()
                .loading
                .get(&key)
                .is_some_and(|flight| Arc::strong_count(flight) < 3)
                && start.elapsed() < Duration::from_secs(2)
            {
                std::thread::yield_now();
            }
            release.send(()).unwrap();
            assert!(Arc::ptr_eq(
                &first.join().unwrap().unwrap().data,
                &second.join().unwrap().unwrap().data
            ));
        });
        assert!(!cache.is_static_cached("large"));
    }
}
