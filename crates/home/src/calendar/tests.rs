use super::civil;

const fn leap(year: u64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

const fn days_in(year: u64, month: u64) -> u64 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[test]
fn each_day_is_the_date_after_the_one_before() {
    let mut date = (1970, 1, 1);
    for days in 0..200_000 {
        assert_eq!(civil(days), date, "{days} days after 1970-01-01");
        let (year, month, day) = date;
        date = if day < days_in(year, month) {
            (year, month, day + 1)
        } else if month < 12 {
            (year, month + 1, 1)
        } else {
            (year + 1, 1, 1)
        };
    }
}
