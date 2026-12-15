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
    Quantifier(Quantifier),
    Wildcard,
}

#[derive(Debug)]
struct Quantifier {
    min: usize,
    max: Option<usize>,
    node: Box<RegexNode>,
}

enum Match {
    Single {
        span: usize,
    },
    Multiple {
        zero: bool,
        span: usize,
        count: usize,
    },
}

impl Match {
    fn span(&self) -> usize {
        match self {
            Match::Single { span } => *span,
            Match::Multiple { span, count, .. } => span * count,
        }
    }

    fn pop(&mut self) -> Option<usize> {
        match self {
            Match::Single { .. } => None,
            Match::Multiple { zero, count, .. } => {
                if *count > 0_usize {
                    *count -= 1;
                    Some(self.span())
                } else if *zero {
                    *zero = false;
                    Some(0)
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug)]
#[allow(dead_code)]
struct RegexNode {
    elem: RegexElem,
    pattern_start: usize,
    pattern_len: usize,
}

impl RegexNode {
    fn is_match(&self, input: &[char], start: usize) -> Option<Match> {
        match &self.elem {
            RegexElem::Literal(c) => {
                (input.get(start) == Some(c)).then_some(Match::Single { span: 1 })
            }
            RegexElem::Escape(c) => {
                (input.get(start) == Some(c)).then_some(Match::Single { span: 1 })
            }
            RegexElem::DigitClass => input
                .get(start)
                .is_some_and(|ch| ch.is_ascii_digit())
                .then_some(Match::Single { span: 1 }),
            RegexElem::AlphaNumericClass => input
                .get(start)
                .is_some_and(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .then_some(Match::Single { span: 1 }),
            RegexElem::Group { positive, elems } => (start < input.len()
                && elems.iter().any(|e| e.is_match(input, start).is_some()) == *positive)
                .then_some(Match::Single { span: 1 }),
            RegexElem::StartAnchor => (start == 0).then_some(Match::Single { span: 0 }),
            RegexElem::EndAnchor => (start == input.len()).then_some(Match::Single { span: 0 }),
            RegexElem::Quantifier(q) => q.is_match(input, start),
            RegexElem::Wildcard => input
                .get(start)
                .is_some_and(|ch| *ch != '\n')
                .then_some(Match::Single { span: 1 }),
        }
    }
}

impl Quantifier {
    fn is_match(&self, input: &[char], start: usize) -> Option<Match> {
        let mut pos = start;
        let mut count = 0;
        let mut first_span = None;

        while let Some(m) = self.node.is_match(input, pos) {
            let span = m.span();
            assert_eq!(*first_span.get_or_insert(span), span);

            count += 1;
            pos += span;

            if span == 0 || self.max.is_some_and(|x| x == count) {
                break;
            }
        }

        (count >= self.min).then_some(Match::Multiple {
            zero: self.min == 0,
            span: first_span.unwrap_or(0),
            count,
        })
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

    fn push_quantifier(
        &mut self,
        min: usize,
        max: Option<usize>,
        node: RegexNode,
    ) -> GrepResult<()> {
        if let Some(pred) = self.nodes.pop() {
            let pattern_start = pred.pattern_start;
            let pattern_len = pred.pattern_len + node.pattern_len;
            let elem = RegexElem::Quantifier(Quantifier {
                min,
                max,
                node: Box::new(pred),
            });
            self.nodes.push(RegexNode {
                elem,
                pattern_start,
                pattern_len,
            });
        } else {
            self.nodes.push(node);
        }
        Ok(())
    }

    fn process_node(&mut self, mut node: RegexNode) -> GrepResult<()> {
        match &node.elem {
            RegexElem::Literal('[') => return self.start_group(),
            RegexElem::Literal(']') => return self.finish_group(node),
            RegexElem::Literal('^') if node.pattern_start == 0 => {
                node.elem = RegexElem::StartAnchor;
            }
            RegexElem::Literal('+') => return self.push_quantifier(1, None, node),
            RegexElem::Literal('?') => return self.push_quantifier(0, Some(1), node),
            RegexElem::Literal('.') => {
                node.elem = RegexElem::Wildcard;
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
        if node_idx >= self.nodes.len() {
            return true;
        }

        let Some(mut m) = self.nodes[node_idx].is_match(input, input_pos) else {
            return false;
        };

        let mut next_pos = input_pos + m.span();
        loop {
            if self.match_inner(input, next_pos, node_idx + 1) {
                return true;
            }
            let Some(pos) = m.pop() else {
                return false;
            };
            next_pos = input_pos + pos;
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
