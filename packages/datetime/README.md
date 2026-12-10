# `datetime`

Calendar dates, wall-clock times, durations, and IANA time zones on top of `std.time` (issue #566).

## Usage

```burdin
use datetime.{CalendarDuration, DateTime, Disambiguation, TimeZone, check_format}

const LOG_FMT: str = check_format("%Y-%m-%d %H:%M:%S %z (%Z)")

fn main() {
    let ny = TimeZone.get("America/New_York").unwrap()
    let dt = DateTime.from_ymd_hms(2026, 3, 8, 2, 30, 0).unwrap()
    let zdt = dt.in_tz(ny, Disambiguation.Compatible).unwrap()
    println(zdt.format_with(LOG_FMT).unwrap())
}
```

## Features

- **Civil & zoned types**: `Date`, `Time`, `DateTime`, `UtcOffset`, `OffsetDateTime`, `ZonedDateTime`, `Weekday`, `Month`.
- **Durations**: signed exact `TimeDelta` (nanosecond precision) and `CalendarDuration` (years, months, weeks, days, and exact time units).
- **IANA time zones**: full TZif (RFC 8536 v1/v2/v3) parser and POSIX TZ string evaluator; loads from system zoneinfo on Unix, maps Windows timezone names (`windows_to_iana` / `iana_to_windows`), and falls back to a bundled `embed("tzdata/tzdb.bin")` database of 57 major IANA zones.
- **Explicit DST disambiguation**: `Disambiguation.Compatible`, `Earlier`, `Later`, and `Reject` for gaps and folds, plus exact vs. calendar arithmetic across DST transitions.
- **Parsing & formatting**: RFC 3339, ISO 8601 (extended/basic/ordinal/week dates, times, IXDTF zoned date-times, ISO 8601 durations), RFC 2822, and compile-time-checked `strftime`/`strptime` (`check_format`, `validate_format`).
- **Serialization**: `Serialize` and `Deserialize` implementations for `Date`, `Time`, `DateTime`, `OffsetDateTime`, `ZonedDateTime`, and `CalendarDuration`.
