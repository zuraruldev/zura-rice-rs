use chrono::{Datelike, Duration, NaiveDate};

pub const WEEKDAY_HEADERS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const MIN_YEAR: i32 = 1;
const MAX_YEAR: i32 = 9999;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarDay {
    pub day: u32,
    pub in_month: bool,
    pub is_today: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarMonth {
    pub year: i32,
    pub month: u32,
}

impl CalendarMonth {
    pub fn from_date(date: NaiveDate) -> Self {
        Self {
            year: date.year().clamp(MIN_YEAR, MAX_YEAR),
            month: date.month().clamp(1, 12),
        }
    }

    pub fn prev(self) -> Self {
        let month = self.month.clamp(1, 12);
        let year = self.year.clamp(MIN_YEAR, MAX_YEAR);
        if month <= 1 {
            if year <= MIN_YEAR {
                Self {
                    year: MIN_YEAR,
                    month: 1,
                }
            } else {
                Self {
                    year: year - 1,
                    month: 12,
                }
            }
        } else {
            Self {
                year,
                month: month - 1,
            }
        }
    }

    pub fn next(self) -> Self {
        let month = self.month.clamp(1, 12);
        let year = self.year.clamp(MIN_YEAR, MAX_YEAR);
        if month >= 12 {
            if year >= MAX_YEAR {
                Self {
                    year: MAX_YEAR,
                    month: 12,
                }
            } else {
                Self {
                    year: year + 1,
                    month: 1,
                }
            }
        } else {
            Self {
                year,
                month: month + 1,
            }
        }
    }

    pub fn is_current(self, today: NaiveDate) -> bool {
        self.year == today.year() && self.month == today.month()
    }

    pub fn title(self) -> String {
        let name = match self.month.clamp(1, 12) {
            1 => "January",
            2 => "February",
            3 => "March",
            4 => "April",
            5 => "May",
            6 => "June",
            7 => "July",
            8 => "August",
            9 => "September",
            10 => "October",
            11 => "November",
            _ => "December",
        };
        format!("{name} {}", self.year.clamp(MIN_YEAR, MAX_YEAR))
    }

    pub fn weeks(self, today: NaiveDate) -> [[CalendarDay; 7]; 6] {
        let year = self.year.clamp(MIN_YEAR, MAX_YEAR);
        let month = self.month.clamp(1, 12);
        let fallback = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap_or(today);
        let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(fallback);
        let leading = first.weekday().num_days_from_monday() as i64;
        let start = first
            .checked_sub_signed(Duration::days(leading))
            .unwrap_or(first);
        let mut grid = [[CalendarDay {
            day: 1,
            in_month: false,
            is_today: false,
        }; 7]; 6];
        for (week_idx, week) in grid.iter_mut().enumerate() {
            for (day_idx, cell) in week.iter_mut().enumerate() {
                let offset = (week_idx * 7 + day_idx) as i64;
                if let Some(date) = start.checked_add_signed(Duration::days(offset)) {
                    *cell = CalendarDay {
                        day: date.day(),
                        in_month: date.year() == year && date.month() == month,
                        is_today: date == today,
                    };
                }
            }
        }
        grid
    }
}
