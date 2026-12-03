#![allow(dead_code)]

use std::env;
use std::io;
use std::process;

enum RegexElem {
    Literal(char),
    DigitClass,
    AlphaNumericClass,
}

impl RegexElem {
    fn is_match(&self, ch: char) -> bool {
        match self {
            RegexElem::Literal(c) => ch == *c,
            RegexElem::DigitClass => ch.is_ascii_digit(),
            RegexElem::AlphaNumericClass => ch.is_ascii_alphanumeric() || ch == '_',
        }
    }
}

#[derive(Debug)]
enum PatternError {
    Empty,
    UnknownEscape(usize),
    TruncatedEscape,
}

#[derive(Debug)]
enum RegexError<'a> {
    BadPattern {
        pattern: &'a str,
        reason: PatternError,
    },
}

type RegexResult<'a, X> = Result<X, RegexError<'a>>;

fn parse_pattern(pattern: &str) -> RegexResult<'_, Vec<RegexElem>> {
    let mut result = Vec::new();
    let mut escape = false;
    for (idx, ch) in pattern.chars().enumerate() {
        if escape {
            escape = false;
            result.push(match ch {
                'd' => RegexElem::DigitClass,
                'w' => RegexElem::AlphaNumericClass,
                '\\' => RegexElem::Literal('\\'),
                _ => {
                    return Err(RegexError::BadPattern {
                        pattern,
                        reason: PatternError::UnknownEscape(idx),
                    });
                }
            });
        } else {
            match ch {
                '\\' => {
                    escape = true;
                }
                x => {
                    result.push(RegexElem::Literal(x));
                }
            }
        }
    }

    if escape {
        return Err(RegexError::BadPattern {
            pattern,
            reason: PatternError::TruncatedEscape,
        });
    }

    if result.is_empty() {
        return Err(RegexError::BadPattern {
            pattern,
            reason: PatternError::Empty,
        });
    }

    Ok(result)
}

fn match_pattern<'a>(input_line: &'a str, pattern: &'a str) -> RegexResult<'a, bool> {
    let pattern = parse_pattern(pattern)?;
    let span = pattern.len();
    let input: Vec<char> = input_line.chars().collect();

    for start in 0..=input.len() - span {
        let mut found = true;
        for j in 0..span {
            if pattern[j].is_match(input[start + j]) == false {
                found = false;
                break;
            }
        }

        if found {
            return Ok(true);
        }
    }

    Ok(false)
}

// Usage: echo <input_text> | your_program.sh -E <pattern>
fn main() {
    if env::args().nth(1).unwrap() != "-E" {
        println!("Expected first argument to be '-E'");
        process::exit(1);
    }

    let pattern = env::args().nth(2).unwrap();
    let mut input_line = String::new();

    io::stdin().read_line(&mut input_line).unwrap();

    // TODO: Uncomment the code below to pass the first stage
    if match_pattern(&input_line, &pattern).unwrap() {
        process::exit(0)
    } else {
        process::exit(1)
    }
}
