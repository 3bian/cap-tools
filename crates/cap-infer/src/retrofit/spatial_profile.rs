// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Versioned `-fspatial-safety=N` / `-Wunsafe-buffer-usage` diagnostic profile (`RETRO-005`).
pub struct SpatialProfile {
    pub level: u8,
    pub warn_unsafe_buffer_usage: bool,
}

impl SpatialProfile {
    pub fn new(level: u8, warn_unsafe_buffer_usage: bool) -> SpatialProfile {
        SpatialProfile {
            level,
            warn_unsafe_buffer_usage,
        }
    }

    /// Returns `true` if the site should be diagnosed, explicitly excluding:
    /// - `argv` indexing inside `main`
    /// - non-dereferenced one-past-the-end pointer formation (e.g. `std::accumulate(a, a + N, 0)`)
    pub fn should_warn(
        &self,
        in_main: bool,
        var_name: &[u8],
        is_dereferenced: bool,
        is_one_past_end: bool,
    ) -> bool {
        if self.level == 0 && !self.warn_unsafe_buffer_usage {
            return false;
        }
        if in_main && var_name == b"argv" {
            return false;
        }
        if is_one_past_end && !is_dereferenced {
            return false;
        }
        true
    }
}
