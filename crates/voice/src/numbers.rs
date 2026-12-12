//! Writes numbers out as words. The Kokoro word list has no entry for digits, so the
//! engine would otherwise skip them and "3 apps" would be heard as "apps".

/// `text` with every run of digits replaced by the words a person would say.
pub fn speak_numbers(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '-' && digit_at(&chars, i + 1) {
            if i > 0 && chars[i - 1].is_ascii_digit() {
                out.push_str(" to ");
            } else if i == 0 || chars[i - 1].is_whitespace() || chars[i - 1] == '(' {
                out.push_str("minus ");
            } else {
                out.push(' ');
            }
            i += 1;
        } else if c.is_ascii_digit() {
            if out.chars().last().is_some_and(char::is_alphabetic) {
                out.push(' ');
            }
            let (spoken, next) = number_at(&chars, i);
            out.push_str(&spoken);
            i = next;
            if chars.get(i).is_some_and(|c| c.is_alphabetic()) {
                out.push(' ');
            } else if chars.get(i) == Some(&'/') && digit_at(&chars, i + 1) {
                out.push(' ');
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
/// Longer runs (serial numbers, ids) are read digit by digit.
const MAX_CARDINAL_DIGITS: usize = 12;

fn digit_at(chars: &[char], i: usize) -> bool {
    chars.get(i).is_some_and(char::is_ascii_digit)
}

/// The end of the run of digits that starts at `i`.
fn run_end(chars: &[char], mut i: usize) -> usize {
    while digit_at(chars, i) {
        i += 1;
    }
    i
}

/// The words for the number that starts at `start`, and where reading continues.
fn number_at(chars: &[char], start: usize) -> (String, usize) {
    let mut end = run_end(chars, start);
    if let Some(time) = time_at(chars, start, end) {
        return time;
    }
    let mut digits: String = chars[start..end].iter().collect();
    // Thousands separators: "1,000,000".
    if digits.len() <= 3 {
        while chars.get(end) == Some(&',') && run_end(chars, end + 1) == end + 4 {
            digits.extend(&chars[end + 1..end + 4]);
            end += 4;
        }
    }
    let plain = digits.len() <= MAX_CARDINAL_DIGITS && (digits == "0" || !digits.starts_with('0'));
    let mut spoken = match digits.parse::<u64>() {
        Ok(value) if plain => cardinal(value),
        _ => one_by_one(&digits),
    };
    if is_ordinal_suffix(chars, end) {
        return (ordinal(&spoken), end + 2);
    }
    // Decimals and version numbers: every digit after a point is said on its own.
    while chars.get(end) == Some(&'.') && digit_at(chars, end + 1) {
        let next = run_end(chars, end + 1);
        let part: String = chars[end + 1..next].iter().collect();
        spoken.push_str(" point ");
        spoken.push_str(&one_by_one(&part));
        end = next;
    }
    if chars.get(end) == Some(&'%') {
        spoken.push_str(" percent");
        end += 1;
    }
    (spoken, end)
}

/// A clock time such as "3:45", where `colon` is just past the hour's digits.
fn time_at(chars: &[char], start: usize, colon: usize) -> Option<(String, usize)> {
    if colon - start > 2 || chars.get(colon) != Some(&':') {
        return None;
    }
    let end = run_end(chars, colon + 1);
    if end != colon + 3 || chars.get(end) == Some(&':') {
        return None;
    }
    let value = |from: usize, to: usize| chars[from..to].iter().collect::<String>().parse::<u64>();
    let (hour, minute) = (value(start, colon).ok()?, value(colon + 1, end).ok()?);
    if hour > 23 || minute > 59 {
        return None;
    }
    let rest: String = chars[end..].iter().take(5).collect();
    let rest = rest.trim_start().to_ascii_lowercase();
    let am_pm = ["am", "pm", "a.m", "p.m"]
        .iter()
        .any(|m| rest.starts_with(m));
    let minutes = match minute {
        0 if am_pm => String::new(),
        0 if (1..=12).contains(&hour) => " o'clock".to_string(),
        0 => " hundred".to_string(),
        1..=9 => format!(" oh {}", cardinal(minute)),
        _ => format!(" {}", cardinal(minute)),
    };
    Some((format!("{}{minutes}", cardinal(hour)), end))
}

fn cardinal(n: u64) -> String {
    const SCALES: [(u64, &str); 4] = [
        (1_000_000_000, "billion"),
        (1_000_000, "million"),
        (1_000, "thousand"),
        (100, "hundred"),
    ];
    for (size, name) in SCALES {
        if n >= size {
            let head = format!("{} {name}", cardinal(n / size));
            return match n % size {
                0 => head,
                rest => format!("{head} {}", cardinal(rest)),
            };
        }
    }
    let n = n as usize;
    match (n, n % 10) {
        (0..=19, _) => ONES[n].to_string(),
        (_, 0) => TENS[n / 10].to_string(),
        (_, ones) => format!("{} {}", TENS[n / 10], ONES[ones]),
    }
}

fn one_by_one(digits: &str) -> String {
    let words: Vec<&str> = digits
        .chars()
        .filter_map(|c| c.to_digit(10))
        .map(|d| ONES[d as usize])
        .collect();
    words.join(" ")
}

/// "st", "nd", "rd" or "th" right after a number, and not the start of a longer word.
fn is_ordinal_suffix(chars: &[char], at: usize) -> bool {
    let suffix: String = chars.iter().skip(at).take(2).collect();
    ["st", "nd", "rd", "th"].contains(&suffix.to_ascii_lowercase().as_str())
        && !chars.get(at + 2).is_some_and(|c| c.is_alphanumeric())
}

/// Turns the last word of a spoken number into its ordinal: "twenty one" -> "twenty first".
fn ordinal(spoken: &str) -> String {
    let (head, last) = match spoken.rsplit_once(' ') {
        Some((head, last)) => (format!("{head} "), last),
        None => (String::new(), spoken),
    };
    let last = match last {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        word => match word.strip_suffix('y') {
            Some(stem) => format!("{stem}ieth"),
            None => format!("{word}th"),
        },
    };
    head + &last
}

#[cfg(test)]
mod tests {
    use super::speak_numbers;

    #[track_caller]
    fn says(input: &str, spoken: &str) {
        assert_eq!(speak_numbers(input), spoken, "for {input:?}");
    }

    #[test]
    fn whole_numbers() {
        says("3 apps", "three apps");
        says("0", "zero");
        says("17 and 40", "seventeen and forty");
        says("42 files.", "forty two files.");
        says("105", "one hundred five");
        says("2026", "two thousand twenty six");
        says("1,000,000", "one million");
        says("3000000001", "three billion one");
    }

    #[test]
    fn very_long_or_zero_led_runs_are_read_digit_by_digit() {
        says("007", "zero zero seven");
        says(
            "1234567890123",
            "one two three four five six seven eight nine zero one two three",
        );
    }

    #[test]
    fn decimals_versions_and_percent() {
        says("3.5 GB", "three point five GB");
        says("0.05", "zero point zero five");
        says("version 2.0.4", "version two point zero point four");
        says("50%", "fifty percent");
        says("It is 3.", "It is three.");
    }

    #[test]
    fn clock_times() {
        says("3:45", "three forty five");
        says("10:05", "ten oh five");
        says("9:00", "nine o'clock");
        says("9:00 pm", "nine pm");
        says("17:00", "seventeen hundred");
    }

    #[test]
    fn dates_ranges_and_minus() {
        says("12/12/2026", "twelve twelve two thousand twenty six");
        says("-5 degrees", "minus five degrees");
        says("pages 3-5", "pages three to five");
    }

    #[test]
    fn ordinals() {
        says("1st 2nd 3rd 4th", "first second third fourth");
        says("21st", "twenty first");
        says("30th", "thirtieth");
        says("100th", "one hundredth");
    }

    #[test]
    fn digits_stuck_to_letters_get_a_space() {
        says("MP3", "MP three");
        says("win11 3D", "win eleven three D");
    }

    #[test]
    fn text_without_digits_is_untouched() {
        says("", "");
        says("  Open Notepad — now! 👍 ", "  Open Notepad — now! 👍 ");
        says("- a list, a:b and a/b", "- a list, a:b and a/b");
    }
}
