//! Choosing a device from the `devices` listing by number or by part of its name.

/// Returns the position in `names` of the device `query` means: its number in the listing
/// (from 0), or else the first device whose name contains `query`, whatever the case.
/// `kind` ("output" or "input") only words the error.
pub fn pick_by_query(names: &[String], query: &str, kind: &str) -> Result<usize, String> {
    if names.is_empty() {
        return Err(format!("no {kind} devices found"));
    }
    let query = query.trim();
    if let Ok(index) = query.parse::<usize>() {
        if index < names.len() {
            return Ok(index);
        }
        return Err(format!(
            "{kind} device {index} does not exist: there are {} (numbered from 0)",
            names.len()
        ));
    }
    let wanted = query.to_lowercase();
    names
        .iter()
        .position(|name| name.to_lowercase().contains(&wanted))
        .ok_or_else(|| format!("no {kind} device has '{query}' in its name"))
}

/// Picks among stream formats that all fit, given as (channels, sample format rank): the fewest
/// channels, and among those the highest rank. Returns the position of the winner.
pub fn best_format(candidates: &[(u16, u8)]) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .min_by_key(|(_, (channels, rank))| (*channels, std::cmp::Reverse(*rank)))
        .map(|(position, _)| position)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["Built-in Output", "Scarlett 18i20 USB", "HDMI"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn a_number_picks_the_device_at_that_position() {
        assert_eq!(pick_by_query(&names(), "1", "output"), Ok(1));
        assert_eq!(pick_by_query(&names(), " 0 ", "output"), Ok(0));
    }

    #[test]
    fn a_number_past_the_end_says_how_many_devices_there_are() {
        let error = pick_by_query(&names(), "3", "output").unwrap_err();
        assert!(error.contains("output device 3"), "{error}");
        assert!(error.contains("there are 3"), "{error}");
    }

    #[test]
    fn part_of_a_name_matches_whatever_the_case() {
        assert_eq!(pick_by_query(&names(), "scarlett", "output"), Ok(1));
        assert_eq!(pick_by_query(&names(), "hdmi", "input"), Ok(2));
    }

    #[test]
    fn the_first_matching_name_wins() {
        let names = vec!["USB Audio A".to_string(), "USB Audio B".to_string()];
        assert_eq!(pick_by_query(&names, "usb audio", "output"), Ok(0));
    }

    #[test]
    fn an_unknown_name_is_an_error_that_repeats_the_query() {
        let error = pick_by_query(&names(), "Dante", "input").unwrap_err();
        assert!(error.contains("input device"), "{error}");
        assert!(error.contains("Dante"), "{error}");
    }

    #[test]
    fn an_empty_list_reports_no_devices() {
        assert_eq!(
            pick_by_query(&[], "0", "output"),
            Err("no output devices found".to_string())
        );
    }

    #[test]
    fn the_format_with_the_fewest_channels_wins_then_the_best_sample_format() {
        // (channels, rank): higher rank is a better sample format.
        assert_eq!(best_format(&[(8, 9), (4, 1), (4, 7), (6, 8)]), Some(2));
    }

    #[test]
    fn equal_formats_keep_the_first() {
        assert_eq!(best_format(&[(2, 5), (2, 5)]), Some(0));
    }

    #[test]
    fn no_candidates_means_no_format() {
        assert_eq!(best_format(&[]), None);
    }
}
