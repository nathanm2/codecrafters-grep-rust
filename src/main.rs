use argh::FromArgs;
use std::io;
use std::process;
use std::process::ExitCode;
use thiserror::Error;

#[derive(Debug)]
enum RegexElem {
    Literal(char),
    Escape(char),
    DigitClass,
    AlphaNumericClass,
    StartAnchor,
    EndAnchor,
    Group {
        positive: bool,
        elems: Vec<RegexNode>,
    },
}

#[derive(Debug)]
#[allow(dead_code)]
struct RegexNode {
    elem: RegexElem,
    pattern_start: usize,
    pattern_len: usize,
}

impl RegexNode {
    fn is_match(&self, input: &[char], pos: usize) -> Option<usize> {
        match &self.elem {
            RegexElem::Literal(c) => (input.get(pos) == Some(c)).then_some(1),
            RegexElem::Escape(c) => (input.get(pos) == Some(c)).then_some(1),
            RegexElem::DigitClass => input
                .get(pos)
                .is_some_and(|ch| ch.is_ascii_digit())
                .then_some(1),
            RegexElem::AlphaNumericClass => input
                .get(pos)
                .is_some_and(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .then_some(1),
            RegexElem::Group { positive, elems } => (pos < input.len()
                && elems.iter().any(|e| e.is_match(input, pos).is_some()) == *positive)
                .then_some(1),
            RegexElem::StartAnchor => (pos == 0).then_some(0),
            RegexElem::EndAnchor => (pos == input.len()).then_some(0),
        }
    }
}

#[derive(Error, Debug)]
enum GrepError {
    #[error("trailing backslash")]
    TrailingBackslash,
    #[error(r"unmatched ( or \( at {0})")]
    UnmatchedGroup(usize),
}

type GrepResult<X> = Result<X, GrepError>;

struct RegexBuilder {
    nodes: Vec<RegexNode>,
    group_start: Option<usize>,
    escape_start: Option<usize>,
}

impl RegexBuilder {
    fn new() -> Self {
        RegexBuilder {
            nodes: Vec::new(),
            group_start: None,
            escape_start: None,
        }
    }

    fn start_group(&mut self) -> GrepResult<()> {
        if let Some(offset) = self.group_start {
            Err(GrepError::UnmatchedGroup(offset))
        } else {
            self.group_start = Some(self.nodes.len());
            Ok(())
        }
    }

    fn finish_group(&mut self, node: RegexNode) -> GrepResult<()> {
        let Some(pos) = self.group_start.take() else {
            self.nodes.push(node);
            return Ok(());
        };

        let mut group_elems = self.nodes.split_off(pos);
        let positive = !matches!(
            group_elems.first().map(|n| &n.elem),
            Some(RegexElem::Literal('^'))
        );

        if positive {
            group_elems.swap_remove(1);
        }

        self.nodes.push(RegexNode {
            elem: RegexElem::Group {
                positive,
                elems: group_elems,
            },
            pattern_start: pos,
            pattern_len: node.pattern_start - pos,
        });

        Ok(())
    }

    fn process_node(&mut self, mut node: RegexNode) -> GrepResult<()> {
        match &node.elem {
            RegexElem::Literal('[') => return self.start_group(),
            RegexElem::Literal(']') => return self.finish_group(node),
            RegexElem::Literal('^') if node.pattern_start == 0 => {
                node.elem = RegexElem::StartAnchor;
            }
            _ => {}
        }
        self.nodes.push(node);
        Ok(())
    }

    fn process_char(&mut self, pos: usize, ch: char) -> GrepResult<()> {
        if let Some(start) = self.escape_start {
            self.escape_start = None;
            let elem = match ch {
                'd' => RegexElem::DigitClass,
                'w' => RegexElem::AlphaNumericClass,
                x => RegexElem::Escape(x),
            };
            self.process_node(RegexNode {
                elem,
                pattern_start: start,
                pattern_len: pos - start + 1,
            })
        } else if ch == '\\' {
            self.escape_start = Some(pos);
            Ok(())
        } else {
            self.process_node(RegexNode {
                elem: RegexElem::Literal(ch),
                pattern_start: pos,
                pattern_len: 1,
            })
        }
    }

    fn finish(mut self) -> GrepResult<Vec<RegexNode>> {
        if self.escape_start.is_some() {
            return Err(GrepError::TrailingBackslash);
        }

        if let Some(pos) = self.group_start {
            return Err(GrepError::UnmatchedGroup(pos));
        }

        if let Some(last) = self.nodes.last_mut() {
            if matches!(last.elem, RegexElem::Literal('$')) {
                last.elem = RegexElem::EndAnchor;
            }
        }

        Ok(self.nodes)
    }

    fn parse(pattern: &str) -> GrepResult<Regex> {
        let mut parser = RegexBuilder::new();

        for (pos, ch) in pattern.chars().enumerate() {
            parser.process_char(pos, ch)?;
        }

        Ok(Regex {
            nodes: parser.finish()?,
        })
    }
}

#[derive(Debug)]
struct Regex {
    nodes: Vec<RegexNode>,
}

impl Regex {
    fn match_str(&self, input_line: &str) -> bool {
        let input: Vec<char> = input_line.chars().collect();

        for input_pos in 0..=input.len() {
            if self.match_inner(&input, input_pos, 0) {
                return true;
            }
        }

        false
    }

    fn match_inner(&self, input: &[char], input_pos: usize, node_idx: usize) -> bool {
        // Did we finish?
        if node_idx >= self.nodes.len() {
            return true;
        }

        if let Some(offset) = self.nodes[node_idx].is_match(input, input_pos) {
            self.match_inner(input, input_pos + offset, node_idx + 1)
        } else {
            false
        }
    }
}

/// Print lines that match patterns
#[derive(FromArgs)]
#[argh(help_triggers("-h", "--help"))]
struct GrepArgs {
    /// interpret PATTERNS as extended regular expressions.
    #[argh(switch, short = 'E')]
    extended_regex: bool,

    /// debug PATTERNS parsing
    #[argh(switch, short = 'D')]
    debug_regex: bool,

    /// search pattern
    #[argh(positional)]
    args: Vec<String>,
}

fn main() -> Result<ExitCode, GrepError> {
    let args: GrepArgs = argh::from_env();

    if !args.extended_regex {
        println!("Expected first argument to be '-E'");
        process::exit(1);
    }

    if args.args.len() == 0 {
        println!("Missing pattern");
        process::exit(1);
    }

    let regex = RegexBuilder::parse(&args.args[0])?;

    if args.debug_regex {
        println!("{:?}", regex);
    }

    let mut input_line = String::new();
    io::stdin().read_line(&mut input_line).unwrap();

    let code = if regex.match_str(&input_line) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    };
    Ok(code)
}
