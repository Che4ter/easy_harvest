//! The text scanner of the facade's parsers: chrono's `parse_from_str` rules, so the forms
//! and the persisted files read as they did under chrono.

/// A cursor with the scanning rules of chrono's `parse_from_str`: a numeric
/// field skips leading whitespace and reads one digit up to its width, a
/// literal matches exactly, and the input must be used up.
#[derive(Clone, Copy)]
pub(super) struct Scan<'a>(pub(super) &'a str);

impl Scan<'_> {
    /// Skips whitespace (chrono's `Space` item).
    pub(super) fn space(&mut self) {
        self.0 = self.0.trim_start();
    }

    pub(super) fn literal(&mut self, literal: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(literal)?;
        Some(())
    }

    /// `Some` when nothing is left.
    pub(super) fn end(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }

    /// One to `max_digits` ASCII digits, no whitespace skipped.
    fn digits(&mut self, max_digits: usize) -> Option<i64> {
        let len = self
            .0
            .bytes()
            .take(max_digits)
            .take_while(u8::is_ascii_digit)
            .count();
        let (digits, rest) = self.0.split_at_checked(len)?;
        if digits.is_empty() {
            return None;
        }
        let value = digits.bytes().try_fold(0_i64, |value, digit| {
            value
                .checked_mul(10)?
                .checked_add(i64::from(digit.wrapping_sub(b'0')))
        })?;
        self.0 = rest;
        Some(value)
    }

    /// An unsigned field of up to `max_digits` digits after optional
    /// whitespace (`%m`, `%d`, `%H`, `%M`, `%S`).
    pub(super) fn number(&mut self, max_digits: usize) -> Option<i64> {
        self.space();
        self.digits(max_digits)
    }

    /// `%Y`: up to four digits, or any number of digits after a sign.
    pub(super) fn year(&mut self) -> Option<i64> {
        self.space();
        if let Some(rest) = self.0.strip_prefix('-') {
            self.0 = rest;
            self.digits(usize::MAX)?.checked_neg()
        } else if let Some(rest) = self.0.strip_prefix('+') {
            self.0 = rest;
            self.digits(usize::MAX)
        } else {
            self.digits(4)
        }
    }

    /// `:SS` with an optional `.fraction` (chrono's `%.f`: one to nine
    /// digits, further digits skipped), then whitespace.
    pub(super) fn seconds_and_fraction(&mut self) -> Option<(i64, i32)> {
        self.space();
        self.literal(":")?;
        let second = self.number(2)?;
        let mut nanosecond = 0;
        if let Some(rest) = self.0.strip_prefix('.') {
            self.0 = rest;
            let before = self.0.len();
            let value = self.digits(9)?;
            let used = u32::try_from(before - self.0.len()).ok()?;
            let scaled = value.checked_mul(10_i64.checked_pow(9_u32.checked_sub(used)?)?)?;
            nanosecond = i32::try_from(scaled).ok()?;
            self.0 = self.0.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        self.space();
        Some((second, nanosecond))
    }

    /// `T`, `t` or one space between the date and the time.
    pub(super) fn date_time_separator(&mut self) -> Option<()> {
        self.0 = self.0.strip_prefix(['T', 't', ' '])?;
        Some(())
    }

    /// `UTC` (any case), `Z`, `z` or `±HH[:]MM` (the colon may be missing or
    /// repeated, whitespace allowed in its place; `−` U+2212 counts as minus).
    pub(super) fn utc_offset(&mut self) -> Option<i32> {
        if let Some(prefix) = self.0.get(..3)
            && prefix.eq_ignore_ascii_case("UTC")
        {
            self.0 = self.0.get(3..)?;
            return Some(0);
        }
        if let Some(rest) = self.0.strip_prefix(['Z', 'z']) {
            self.0 = rest;
            return Some(0);
        }
        let negative = if let Some(rest) = self.0.strip_prefix('+') {
            self.0 = rest;
            false
        } else {
            self.0 = self.0.strip_prefix(['-', '\u{2212}'])?;
            true
        };
        let hours = self.two_digits()?;
        self.0 = self
            .0
            .trim_start_matches(|c: char| c == ':' || c.is_whitespace());
        let minutes = self.two_digits()?;
        if minutes > 59 {
            return None;
        }
        let seconds = hours * 3600 + minutes * 60;
        Some(if negative { -seconds } else { seconds })
    }

    /// Exactly two ASCII digits.
    fn two_digits(&mut self) -> Option<i32> {
        let (digits, rest) = self.0.split_at_checked(2)?;
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        self.0 = rest;
        digits.parse().ok()
    }
}
