//! Spoken commands: what was heard, as text, turned into something the player can do. A small
//! grammar, not a language model, so it runs in microseconds and never guesses wildly. The
//! recogniser writes numbers either way ("twelve" or "12"), so both are understood.

/// Something said to the coach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// "done", "done, twelve reps", "finished at sixteen kilos".
    Done {
        reps: Option<u32>,
        kg: Option<u32>,
    },
    /// "twelve reps", or a bare number while reps are wanted.
    Reps(u32),
    /// "sixteen kilos".
    Kg(u32),
    /// A number with no unit: reps or effort, depending on what is being asked.
    Number(u32),
    /// "start", "go", "ready", "next set".
    Start,
    Pause,
    Resume,
    Skip,
    Undo,
    /// "more rest", "thirty more seconds".
    MoreRest(u32),
    /// "switch", "other side".
    Switch,
    /// "what's next".
    WhatNext,
    /// "how long", "time left".
    TimeLeft,
    /// "say that again".
    Repeat,
    /// "stop listening".
    StopListening,
    /// "end the workout": always confirmed before it happens.
    EndWorkout,
}

/// Parses what was heard. None when it isn't a command, so chatter is ignored.
pub fn parse(heard: &str) -> Option<Command> {
    let words = normalise(heard);
    if words.is_empty() {
        return None;
    }
    let text = words.join(" ");
    let has = |p: &str| contains_phrase(&words, p);
    let any = |ps: &[&str]| ps.iter().any(|p| has(p));
    let nums: Vec<(usize, u32)> = words.iter().enumerate().filter_map(|(i, w)| w.parse::<u32>().ok().map(|n| (i, n))).collect();
    let unit = |units: &[&str]| -> Option<u32> { nums.iter().find(|(i, _)| words.get(i + 1).is_some_and(|w| units.contains(&w.as_str()))).map(|(_, n)| *n) };
    let reps = unit(&["reps", "rep", "times", "repetitions"]);
    let kg = unit(&["kilos", "kilo", "kg", "kilograms", "k", "kgs"]);

    if any(&["stop listening", "mute", "be quiet"]) {
        return Some(Command::StopListening);
    }
    if any(&[
        "end the workout",
        "end workout",
        "end the session",
        "end session",
        "finish the workout",
        "stop the workout",
        "quit the workout",
        "end the whole workout",
    ]) {
        return Some(Command::EndWorkout);
    }
    if any(&["undo", "go back", "scratch that", "that's wrong", "that was wrong", "cancel that"]) {
        return Some(Command::Undo);
    }
    if any(&["say again", "say that again", "repeat that", "come again", "pardon", "what did you say"]) {
        return Some(Command::Repeat);
    }
    if any(&["what's next", "what is next", "whats next", "what's coming", "next exercise", "what now"]) {
        return Some(Command::WhatNext);
    }
    if any(&["how long", "time left", "how much time", "how much rest", "how many seconds"]) {
        return Some(Command::TimeLeft);
    }
    if any(&["more rest", "extra rest", "more time", "more seconds", "need a minute", "longer rest", "add rest"]) {
        let a_minute = any(&["a minute", "one minute", "another minute"]);
        let secs = unit(&["seconds", "second", "secs"]).or_else(|| unit(&["minute", "minutes"]).map(|m| m * 60)).unwrap_or(if a_minute { 60 } else { 30 });
        return Some(Command::MoreRest(secs.clamp(5, 600)));
    }
    if any(&["unpause", "resume", "carry on", "continue", "keep going", "i'm back", "im back"]) {
        return Some(Command::Resume);
    }
    if any(&["pause", "hold on", "hang on", "wait", "one moment", "one sec"]) {
        return Some(Command::Pause);
    }
    if any(&["skip", "skip it", "skip this"]) {
        return Some(Command::Skip);
    }
    if any(&["switch", "other side", "other arm", "other leg", "change sides", "swap sides"]) {
        return Some(Command::Switch);
    }
    if any(&["done", "finished", "that's it", "thats it", "set done", "complete", "got it", "i'm done", "im done"]) {
        return Some(Command::Done { reps: reps.or_else(|| lone_number(&words, &nums)), kg });
    }
    if let Some(n) = reps {
        return Some(Command::Reps(n));
    }
    if let Some(k) = kg {
        return Some(Command::Kg(k));
    }
    if any(&["start", "go", "ready", "let's go", "lets go", "begin", "next set", "next", "start set", "i'm ready", "im ready"]) {
        return Some(Command::Start);
    }
    // "twelve", "I did twelve", "eight out of ten".
    if let Some((_, n)) = nums.first()
        && (words.len() <= 3 || text.contains("out of"))
    {
        return Some(Command::Number(*n));
    }
    None
}

/// A number said on its own beside "done": "done twelve".
fn lone_number(words: &[String], nums: &[(usize, u32)]) -> Option<u32> {
    match nums {
        [(i, n)] if !words.get(i + 1).is_some_and(|w| ["kilos", "kilo", "kg", "seconds", "minutes"].contains(&w.as_str())) => Some(*n),
        _ => None,
    }
}

fn contains_phrase(words: &[String], phrase: &str) -> bool {
    let p: Vec<&str> = phrase.split(' ').collect();
    words.windows(p.len()).any(|w| w.iter().zip(&p).all(|(a, b)| a == b))
}

/// Lower case, punctuation gone (apostrophes kept), number words as digits:
/// "Done, twenty-four kilos." → ["done", "24", "kilos"].
pub fn normalise(heard: &str) -> Vec<String> {
    let clean: String = heard.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    let raw: Vec<&str> = clean.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        if let Some(n) = number_word(raw[i]) {
            let mut n = n;
            // "twenty four" → 24.
            if (20..=90).contains(&n)
                && n % 10 == 0
                && let Some(u) = raw.get(i + 1).and_then(|w| number_word(w))
                && (1..=9).contains(&u)
            {
                n += u;
                i += 1;
            }
            out.push(n.to_string());
        } else {
            // "12kg" → "12", "kg".
            let digits: String = raw[i].chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty() && digits.len() < raw[i].len() {
                out.push(digits.clone());
                out.push(raw[i][digits.len()..].to_string());
            } else {
                out.push(raw[i].to_string());
            }
        }
        i += 1;
    }
    out
}

fn number_word(w: &str) -> Option<u32> {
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
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    if let Some(i) = ONES.iter().position(|x| *x == w) {
        return Some(i as u32);
    }
    if let Some(i) = TENS.iter().position(|x| *x == w) {
        return Some(20 + 10 * i as u32);
    }
    // Words the recogniser tends to write for numbers.
    match w {
        "a" | "an" => None,
        "won" => Some(1),
        "to" | "too" => None,
        "for" => None,
        "ate" => Some(8),
        "hundred" => Some(100),
        _ => None,
    }
}

/// Digits written out as words, for voices that read from a dictionary: "Set 2 of 4, 16 kg" →
/// "Set two of four, sixteen kg". Handles whole numbers below a million; "1:30" becomes "one
/// thirty" and "2.5" "two point five".
pub fn numbers_in_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let cs: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_digit() {
            let start = i;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            let digits: String = cs[start..i].iter().collect();
            match digits.parse::<u32>() {
                Ok(n) if n < 1_000_000 => out.push_str(&say_number(n)),
                _ => out.push_str(&digits.chars().map(|d| say_number(d.to_digit(10).unwrap_or(0))).collect::<Vec<_>>().join(" ")),
            }
            // "2.5" → "two point five"; "1:30" → "one thirty".
            if i + 1 < cs.len() && cs[i + 1].is_ascii_digit() && (cs[i] == '.' || cs[i] == ':') {
                out.push_str(if cs[i] == '.' { " point " } else { " " });
                i += 1;
                if cs[i - 1] == '.' {
                    while i < cs.len() && cs[i].is_ascii_digit() {
                        out.push_str(&say_number(cs[i].to_digit(10).unwrap_or(0)));
                        i += 1;
                        if i < cs.len() && cs[i].is_ascii_digit() {
                            out.push(' ');
                        }
                    }
                }
            }
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

/// 42 → "forty two".
pub fn say_number(n: u32) -> String {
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
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    match n {
        0..20 => ONES[n as usize].to_string(),
        20..100 => match n % 10 {
            0 => TENS[(n / 10) as usize].to_string(),
            r => format!("{} {}", TENS[(n / 10) as usize], ONES[r as usize]),
        },
        100..1000 => match n % 100 {
            0 => format!("{} hundred", ONES[(n / 100) as usize]),
            r => format!("{} hundred and {}", ONES[(n / 100) as usize], say_number(r)),
        },
        _ => match n % 1000 {
            0 => format!("{} thousand", say_number(n / 1000)),
            r if r < 100 => format!("{} thousand and {}", say_number(n / 1000), say_number(r)),
            r => format!("{} thousand {}", say_number(n / 1000), say_number(r)),
        },
    }
}
