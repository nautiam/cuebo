//! Priority for a thread that stands in for a device's realtime callback.

/// For a thread woken every `frames` samples at `rate`: Mach's time-constraint policy on
/// macOS, the highest priority the system allows elsewhere. The error says why, if refused.
pub(crate) fn raise_current_thread(frames: u32, rate: u32) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // As cpal raises its device threads. The handle has no Drop on macOS: let go, the
        // thread keeps the policy.
        audio_thread_priority::promote_current_thread_to_real_time(frames, rate)
            .map(|_handle| ())
            .map_err(|why| why.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (frames, rate);
        thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Max)
            .map_err(|why| why.to_string())
    }
}
