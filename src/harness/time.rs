/// Parse an ISO-8601 timestamp into Unix milliseconds. Harness session stores
/// use UTC (`Z`) or an explicit numeric offset; timestamps without a zone are
/// treated as UTC.
pub(crate) fn parse_iso_ms(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (date, rest) = trimmed.split_once(['T', ' '])?;
    let (time, offset_minutes) = if let Some(time) = rest.strip_suffix('Z') {
        (time, 0_i64)
    } else if let Some(position) = rest.rfind(['+', '-']) {
        let sign = if rest.as_bytes().get(position) == Some(&b'+') { 1_i64 } else { -1_i64 };
        let zone = &rest[position + 1..];
        let (hours, minutes) = zone.split_once(':')?;
        let offset = hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?;
        (&rest[..position], sign * offset)
    } else {
        (rest, 0_i64)
    };
    let mut date_parts = date.split('-');
    let year = date_parts.next()?.parse::<i64>().ok()?;
    let month = date_parts.next()?.parse::<i64>().ok()?;
    let day = date_parts.next()?.parse::<i64>().ok()?;
    let mut time_parts = time.split(':');
    let hour = time_parts.next()?.parse::<i64>().ok()?;
    let minute = time_parts.next()?.parse::<i64>().ok()?;
    let seconds_text = time_parts.next()?;
    let (seconds_text, fraction_text) = seconds_text.split_once('.').unwrap_or((seconds_text, ""));
    let second = seconds_text.parse::<i64>().ok()?;
    let mut millis_text = fraction_text.chars().take(3).collect::<String>();
    while millis_text.len() < 3 {
        millis_text.push('0');
    }
    let millis = millis_text.parse::<i64>().ok()?;
    let days = days_from_civil(year, month, day);
    let seconds = days.checked_mul(86_400)? + hour * 3_600 + minute * 60 + second - offset_minutes * 60;
    Some(seconds.checked_mul(1_000)? + millis)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
