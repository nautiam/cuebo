//! How the engine plays a track too long to hold in memory.

use std::path::PathBuf;

use crate::media::{MAX_TRACK_SECONDS, MEMORY_TRACK_SECONDS};

#[derive(Clone, Debug, PartialEq)]
pub struct StreamConfig {
    /// Longer tracks play from a cache file on disk.
    pub in_memory_max_seconds: f64,
    /// Longer tracks are refused.
    pub max_track_seconds: f64,
    pub block_frames: usize,
    /// The core turns seconds into blocks when the device opens.
    pub ahead_seconds: f64,
    pub ahead_seconds_while_caching: f64,
    pub behind_seconds: f64,
    pub cache_dir: PathBuf,
    pub cache_cap_bytes: u64,
    /// While something plays, so that the disk still serves the music.
    pub write_bytes_per_second: u64,
}

impl StreamConfig {
    pub fn new(cache_dir: PathBuf) -> StreamConfig {
        StreamConfig {
            in_memory_max_seconds: MEMORY_TRACK_SECONDS as f64,
            max_track_seconds: MAX_TRACK_SECONDS as f64,
            block_frames: 32_768,
            ahead_seconds: 6.0,
            ahead_seconds_while_caching: 10.0,
            behind_seconds: 2.0,
            cache_dir,
            cache_cap_bytes: 20 << 30,
            write_bytes_per_second: 50_000_000,
        }
    }

    /// False for `in_memory_only`, which never touches a cache.
    pub fn has_cache(&self) -> bool {
        !self.cache_dir.as_os_str().is_empty()
    }

    /// Every track in memory, as before there was a cache: for an engine without a cache folder.
    pub fn in_memory_only() -> StreamConfig {
        StreamConfig {
            in_memory_max_seconds: MEMORY_TRACK_SECONDS as f64,
            max_track_seconds: MEMORY_TRACK_SECONDS as f64,
            ..StreamConfig::new(PathBuf::new())
        }
    }
}

/// A track whose cache is being made.
#[derive(Clone, Debug, PartialEq)]
pub struct Preparing {
    pub track_id: String,
    /// 0.0 to 1.0.
    pub progress: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_plans() {
        let config = StreamConfig::new(PathBuf::from("/cache"));
        assert_eq!(config.in_memory_max_seconds, 5400.0);
        assert_eq!(config.max_track_seconds, 14_400.0);
        assert_eq!(config.block_frames, 32_768);
        assert_eq!(
            (
                config.ahead_seconds,
                config.ahead_seconds_while_caching,
                config.behind_seconds
            ),
            (6.0, 10.0, 2.0)
        );
        assert_eq!(config.cache_cap_bytes, 20 * 1024 * 1024 * 1024);
        assert_eq!(config.write_bytes_per_second, 50_000_000);
        assert_eq!(config.cache_dir, PathBuf::from("/cache"));
    }

    #[test]
    fn in_memory_only_keeps_every_track_in_memory_up_to_todays_limit() {
        let config = StreamConfig::in_memory_only();
        assert_eq!(config.in_memory_max_seconds, 5400.0);
        assert_eq!(config.max_track_seconds, 5400.0);
    }
}
