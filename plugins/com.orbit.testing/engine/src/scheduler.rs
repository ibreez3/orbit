use anyhow::{bail, Result};
use chrono::{DateTime, Datelike, Local, SecondsFormat, TimeZone, Timelike, Utc};

const MAX_SEARCH_MINUTES: usize = 366 * 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronExpr {
    minutes: u64,
    hours: u64,
    days_of_month: u64,
    months: u64,
    days_of_week: u64,
    dom_any: bool,
    dow_any: bool,
}

impl CronExpr {
    pub fn parse(expr: &str) -> Result<Self> {
        let fields: Vec<&str> = expr.split_whitespace().collect();
        if fields.len() != 5 {
            bail!(
                "invalid cron expression '{}': expected 5 fields, got {}",
                expr,
                fields.len()
            );
        }

        let (minutes, _) = parse_field(fields[0], 0, 59, false, "minute")?;
        let (hours, _) = parse_field(fields[1], 0, 23, false, "hour")?;
        let (days_of_month, dom_any) = parse_field(fields[2], 1, 31, false, "day-of-month")?;
        let (months, _) = parse_field(fields[3], 1, 12, false, "month")?;
        let (days_of_week, dow_any) = parse_field(fields[4], 0, 7, true, "day-of-week")?;

        Ok(Self {
            minutes,
            hours,
            days_of_month,
            months,
            days_of_week,
            dom_any,
            dow_any,
        })
    }

    pub fn matches_local(&self, dt: &DateTime<Local>) -> bool {
        let min_ok = (self.minutes & (1u64 << dt.minute())) != 0;
        let hour_ok = (self.hours & (1u64 << dt.hour())) != 0;
        let mon_ok = (self.months & (1u64 << dt.month())) != 0;
        if !(min_ok && hour_ok && mon_ok) {
            return false;
        }

        let dom_ok = (self.days_of_month & (1u64 << dt.day())) != 0;
        let dow = dt.weekday().num_days_from_sunday();
        let dow_ok = (self.days_of_week & (1u64 << dow)) != 0;

        if !self.dom_any && !self.dow_any {
            dom_ok || dow_ok
        } else {
            dom_ok && dow_ok
        }
    }

    pub fn next_runs(&self, from: DateTime<Local>, count: usize) -> Vec<DateTime<Local>> {
        if count == 0 {
            return Vec::new();
        }

        let mut results = Vec::with_capacity(count);
        let mut ts = (from.timestamp().div_euclid(60) + 1) * 60;

        for _ in 0..MAX_SEARCH_MINUTES {
            if let Some(utc_dt) = Utc.timestamp_opt(ts, 0).single() {
                let local_dt = utc_dt.with_timezone(&Local);
                if self.matches_local(&local_dt) {
                    results.push(local_dt);
                    if results.len() >= count {
                        break;
                    }
                }
            }
            ts += 60;
        }

        results
    }
}

pub fn preview_next_runs(expr: &str, count: usize) -> Result<Vec<String>> {
    let cron = CronExpr::parse(expr)?;
    let runs = cron.next_runs(Local::now(), count);
    Ok(runs
        .into_iter()
        .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Secs, false))
        .collect())
}

pub fn minute_key(dt: &DateTime<Local>) -> String {
    dt.format("%Y-%m-%dT%H:%M").to_string()
}

fn parse_field(
    raw: &str,
    min: u32,
    max: u32,
    is_dow: bool,
    name: &str,
) -> Result<(u64, bool)> {
    if raw.is_empty() {
        bail!("empty cron {} field", name);
    }

    let is_any = raw == "*";
    let mut mask = 0u64;

    for part in raw.split(',') {
        if part.is_empty() {
            bail!("invalid empty item in cron {} field '{}'", name, raw);
        }

        let (base, step) = match part.split_once('/') {
            Some((b, s)) => {
                if s.contains('/') {
                    bail!("invalid step syntax '{}' in cron {} field", part, name);
                }
                let step_val: u32 = s
                    .parse()
                    .map_err(|_| anyhow::anyhow!("invalid step '{}' in cron {} field", s, name))?;
                if step_val == 0 {
                    bail!("step cannot be zero in cron {} field '{}'", name, part);
                }
                (b, Some(step_val))
            }
            None => (part, None),
        };

        let (start, end) = if base == "*" {
            let wildcard_end = if is_dow { 6 } else { max };
            (min, wildcard_end)
        } else if let Some((a, b)) = base.split_once('-') {
            if b.contains('-') {
                bail!("invalid range syntax '{}' in cron {} field", part, name);
            }
            let start_val = parse_value(a, min, max, name)?;
            let end_val = parse_value(b, min, max, name)?;
            if start_val > end_val {
                bail!(
                    "range start exceeds end in cron {} field '{}'",
                    name,
                    part
                );
            }
            (start_val, end_val)
        } else {
            if step.is_some() {
                bail!(
                    "unsupported step base '{}' in cron {} field '{}'",
                    base,
                    name,
                    part
                );
            }
            let single = parse_value(base, min, max, name)?;
            (single, single)
        };

        let step_by = step.unwrap_or(1) as usize;
        for value in (start..=end).step_by(step_by) {
            let normalized = if is_dow && value == 7 { 0 } else { value };
            mask |= 1u64 << normalized;
        }
    }

    if mask == 0 {
        bail!("cron {} field '{}' matched no values", name, raw);
    }

    Ok((mask, is_any))
}

fn parse_value(raw: &str, min: u32, max: u32, name: &str) -> Result<u32> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        bail!("invalid value '{}' in cron {} field", raw, name);
    }
    let val: u32 = raw
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid value '{}' in cron {} field", raw, name))?;
    if val < min || val > max {
        bail!(
            "value {} out of range [{}..={}] in cron {} field",
            val,
            min,
            max,
            name
        );
    }
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_dt(year: i32, month: u32, day: u32, hour: u32, min: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, hour, min, 0)
            .single()
            .expect("valid local datetime")
    }

    #[test]
    fn parses_every_15_minutes() {
        let cron = CronExpr::parse("*/15 * * * *").unwrap();
        assert!(cron.matches_local(&local_dt(2026, 6, 1, 10, 0)));
        assert!(cron.matches_local(&local_dt(2026, 6, 1, 10, 15)));
        assert!(cron.matches_local(&local_dt(2026, 6, 1, 10, 30)));
        assert!(cron.matches_local(&local_dt(2026, 6, 1, 10, 45)));
        assert!(!cron.matches_local(&local_dt(2026, 6, 1, 10, 10)));

        let runs = cron.next_runs(local_dt(2026, 6, 1, 10, 1), 3);
        assert_eq!(runs.len(), 3);
        assert_eq!(minute_key(&runs[0]), "2026-06-01T10:15");
        assert_eq!(minute_key(&runs[1]), "2026-06-01T10:30");
        assert_eq!(minute_key(&runs[2]), "2026-06-01T10:45");
    }

    #[test]
    fn parses_daily_at_2am() {
        let cron = CronExpr::parse("0 2 * * *").unwrap();
        assert!(cron.matches_local(&local_dt(2026, 6, 1, 2, 0)));
        assert!(!cron.matches_local(&local_dt(2026, 6, 1, 2, 1)));
        assert!(!cron.matches_local(&local_dt(2026, 6, 1, 14, 0)));

        let runs = cron.next_runs(local_dt(2026, 6, 1, 3, 0), 2);
        assert_eq!(minute_key(&runs[0]), "2026-06-02T02:00");
        assert_eq!(minute_key(&runs[1]), "2026-06-03T02:00");
    }

    #[test]
    fn parses_weekdays_at_930() {
        let cron = CronExpr::parse("30 9 * * 1-5").unwrap();
        assert!(cron.matches_local(&local_dt(2026, 6, 5, 9, 30)));
        assert!(!cron.matches_local(&local_dt(2026, 6, 6, 9, 30)));
        assert!(!cron.matches_local(&local_dt(2026, 6, 7, 9, 30)));
        assert!(cron.matches_local(&local_dt(2026, 6, 8, 9, 30)));

        let runs = cron.next_runs(local_dt(2026, 6, 5, 9, 30), 2);
        assert_eq!(minute_key(&runs[0]), "2026-06-08T09:30");
        assert_eq!(minute_key(&runs[1]), "2026-06-09T09:30");
    }

    #[test]
    fn parses_monthly_first_day() {
        let cron = CronExpr::parse("0 0 1 * *").unwrap();
        assert!(cron.matches_local(&local_dt(2026, 7, 1, 0, 0)));
        assert!(!cron.matches_local(&local_dt(2026, 7, 2, 0, 0)));

        let runs = cron.next_runs(local_dt(2026, 6, 15, 12, 0), 2);
        assert_eq!(minute_key(&runs[0]), "2026-07-01T00:00");
        assert_eq!(minute_key(&runs[1]), "2026-08-01T00:00");
    }

    #[test]
    fn supports_sunday_7_and_step_ranges_and_lists() {
        let sunday = CronExpr::parse("0 12 * * 7").unwrap();
        assert!(sunday.matches_local(&local_dt(2026, 6, 7, 12, 0)));
        assert!(!sunday.matches_local(&local_dt(2026, 6, 6, 12, 0)));

        let complex = CronExpr::parse("10-20/5,45 8,12 * * 5-7").unwrap();
        assert!(complex.matches_local(&local_dt(2026, 6, 7, 8, 10)));
        assert!(complex.matches_local(&local_dt(2026, 6, 7, 8, 15)));
        assert!(complex.matches_local(&local_dt(2026, 6, 7, 8, 20)));
        assert!(complex.matches_local(&local_dt(2026, 6, 5, 12, 45)));
        assert!(!complex.matches_local(&local_dt(2026, 6, 7, 8, 12)));
        assert!(!complex.matches_local(&local_dt(2026, 6, 4, 8, 10)));
    }

    #[test]
    fn dom_and_dow_both_restricted_use_or_semantics() {
        let cron = CronExpr::parse("0 12 1 * 1").unwrap();
        assert!(cron.matches_local(&local_dt(2026, 6, 1, 12, 0)));
        assert!(cron.matches_local(&local_dt(2026, 6, 8, 12, 0)));
        assert!(cron.matches_local(&local_dt(2026, 7, 1, 12, 0)));
        assert!(!cron.matches_local(&local_dt(2026, 6, 9, 12, 0)));
    }

    #[test]
    fn rejects_invalid_expressions() {
        for bad in [
            "",
            "* * * *",
            "* * * * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * 32 * *",
            "* * * 0 *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "10-5 * * * *",
            "1,,2 * * * *",
            "1/2 * * * *",
            "1-5/2/3 * * * *",
            "abc * * * *",
        ] {
            assert!(CronExpr::parse(bad).is_err(), "expected error for '{}'", bad);
        }
    }

    #[test]
    fn preview_next_runs_returns_three_monotonic_future_timestamps() {
        let now = Local::now();
        let previews = preview_next_runs("*/15 * * * *", 3).unwrap();
        assert_eq!(previews.len(), 3);

        let parsed: Vec<DateTime<Local>> = previews
            .iter()
            .map(|s| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Local))
            .collect();

        assert!(parsed[0] > now);
        assert!(parsed[1] > parsed[0]);
        assert!(parsed[2] > parsed[1]);
    }
}
