//! The typed errors say what the untyped ones said, so logs and tooltips read as before.

use cuebo_media::{CacheFault, MediaError};

#[test]
fn each_error_says_what_it_said_before() {
    let cases = [
        (MediaError::TooLong { limit_seconds: 14_400 }, "longer than 4 hours"),
        (MediaError::TooLong { limit_seconds: 5_400 }, "longer than 90 minutes"),
        (MediaError::TooLong { limit_seconds: 3_600 }, "longer than 1 hour"),
        (MediaError::TooLong { limit_seconds: 60 }, "longer than 1 minute"),
        (MediaError::TooLong { limit_seconds: 20 }, "longer than 20 seconds"),
        (
            MediaError::NoLength { limit_seconds: 5_400 },
            "the file does not give its length and is longer than 90 minutes: save it again as FLAC",
        ),
        (
            MediaError::NoLength { limit_seconds: 1 },
            "the file does not give its length and is longer than 1 second: save it again as FLAC",
        ),
        (
            MediaError::Cache(CacheFault::Read, "the cache just made does not read back".into()),
            "the cache just made does not read back",
        ),
        (
            MediaError::Cache(
                CacheFault::TooLarge,
                "the cache file is too large for the disk it is on".into(),
            ),
            "the cache file is too large for the disk it is on",
        ),
        (
            MediaError::Cache(CacheFault::Write, "there is no cache folder".into()),
            "there is no cache folder",
        ),
        (MediaError::CacheDiskFull, "not enough disk space for the cache"),
    ];
    for (error, said) in cases {
        assert_eq!(error.to_string(), said, "{error:?}");
    }
}
