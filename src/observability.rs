//! Bounded daily aggregates for the Home dashboard.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunEvent {
    pub unix_day: i32,
    pub tokens: Option<Tokens>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DailyUsage {
    pub runs: u64,
    pub reported_runs: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum UsageError {
    InvalidRange,
    Overflow,
}

/// Roll up source events into a dense calendar for an inclusive UTC-day range.
/// The caller supplies distinct runs filtered to the selected project and provider.
pub fn aggregate_days(
    from: i32,
    through: i32,
    events: impl IntoIterator<Item = RunEvent>,
) -> Result<Vec<DailyUsage>, UsageError> {
    let length = i64::from(through) - i64::from(from) + 1;
    if !(1..=366).contains(&length) {
        return Err(UsageError::InvalidRange);
    }
    let mut days = vec![DailyUsage::default(); length as usize];
    for event in events {
        if !(from..=through).contains(&event.unix_day) {
            continue;
        }
        let day = &mut days[(event.unix_day - from) as usize];
        day.runs = add(day.runs, 1)?;
        if let Some(tokens) = event.tokens {
            day.reported_runs = add(day.reported_runs, 1)?;
            day.input_tokens = add(day.input_tokens, tokens.input)?;
            day.output_tokens = add(day.output_tokens, tokens.output)?;
        }
    }
    Ok(days)
}

fn add(value: u64, increment: u64) -> Result<u64, UsageError> {
    value.checked_add(increment).ok_or(UsageError::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_missing_usage_distinct_from_reported_zero() {
        let days = aggregate_days(
            10,
            12,
            [
                RunEvent {
                    unix_day: 10,
                    tokens: None,
                },
                RunEvent {
                    unix_day: 10,
                    tokens: Some(Tokens {
                        input: 0,
                        output: 0,
                    }),
                },
                RunEvent {
                    unix_day: 12,
                    tokens: Some(Tokens {
                        input: 42,
                        output: 3,
                    }),
                },
                RunEvent {
                    unix_day: 13,
                    tokens: Some(Tokens {
                        input: 9,
                        output: 1,
                    }),
                },
            ],
        )
        .unwrap();
        assert_eq!(days[0].runs, 2);
        assert_eq!(days[0].reported_runs, 1);
        assert_eq!(days[1], DailyUsage::default());
        assert_eq!(days[2].input_tokens, 42);
        assert_eq!(days[2].output_tokens, 3);
    }

    #[test]
    fn bounds_calendar_size_even_for_extreme_dates() {
        assert_eq!(
            aggregate_days(i32::MIN, i32::MAX, []),
            Err(UsageError::InvalidRange)
        );
        assert_eq!(aggregate_days(4, 3, []), Err(UsageError::InvalidRange));
        assert_eq!(
            aggregate_days(i32::MIN, i32::MIN + 365, []).unwrap().len(),
            366
        );
    }

    #[test]
    fn rejects_overflow() {
        let event = RunEvent {
            unix_day: 0,
            tokens: Some(Tokens {
                input: u64::MAX,
                output: 0,
            }),
        };
        assert_eq!(
            aggregate_days(0, 0, [event, event]),
            Err(UsageError::Overflow)
        );
    }
}
