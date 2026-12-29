//! Cuts an RTF stream into groups, control words and bytes of text.

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Token<'a> {
    Open,
    Close,
    /// A control word and its number.
    Word(&'a str, Option<i32>),
    /// A control symbol such as `\*` or `\~`.
    Symbol(u8),
    /// A byte written as `\'xx`.
    Byte(u8),
    Text(&'a [u8]),
    /// The raw bytes that follow `\binN`.
    Binary(&'a [u8]),
}

pub(super) struct Lexer<'a> {
    rest: &'a [u8],
}

fn split(bytes: &[u8], at: usize) -> (&[u8], &[u8]) {
    bytes.split_at_checked(at).unwrap_or((bytes, &[]))
}

fn count(bytes: &[u8], test: impl Fn(u8) -> bool) -> usize {
    bytes.iter().position(|&b| !test(b)).unwrap_or(bytes.len())
}

impl<'a> Lexer<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    fn take(&mut self, length: usize) -> &'a [u8] {
        let (head, tail) = split(self.rest, length);
        self.rest = tail;
        head
    }

    fn control(&mut self) -> Option<Token<'a>> {
        let &first = self.rest.first()?;
        if !first.is_ascii_alphabetic() {
            self.take(1);
            if first != b'\'' {
                return Some(Token::Symbol(first));
            }
            let hex = self.rest.get(..2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
            return Some(match hex {
                Some(byte) => {
                    self.take(2);
                    Token::Byte(byte)
                }
                None => Token::Symbol(b'\''),
            });
        }
        let length = count(self.rest, |b| b.is_ascii_alphabetic()).min(64);
        let word = std::str::from_utf8(self.take(length)).unwrap_or_default();
        let sign = usize::from(self.rest.first() == Some(&b'-') && self.rest.get(1).is_some_and(u8::is_ascii_digit));
        let digits = count(split(self.rest, sign).1, |b| b.is_ascii_digit()).min(10);
        let number = (digits > 0)
            .then(|| self.take(sign + digits))
            .and_then(|n| std::str::from_utf8(n).ok()?.parse::<i64>().ok())
            .map(|n| n.clamp(i32::MIN.into(), i32::MAX.into()) as i32);
        if self.rest.first() == Some(&b' ') {
            self.take(1);
        }
        if word == "bin" {
            let length = usize::try_from(number.unwrap_or(0)).unwrap_or(0);
            return Some(Token::Binary(self.take(length)));
        }
        Some(Token::Word(word, number))
    }
}

impl<'a> Iterator for Lexer<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let &first = self.rest.first()?;
            match first {
                b'{' | b'}' => {
                    self.take(1);
                    return Some(if first == b'{' { Token::Open } else { Token::Close });
                }
                b'\\' => {
                    self.take(1);
                    return self.control();
                }
                b'\r' | b'\n' | 0 => {
                    self.take(1);
                }
                _ => {
                    let length = count(self.rest, |b| !matches!(b, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0));
                    return Some(Token::Text(self.take(length)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_cut() {
        use Token::*;
        let found: Vec<_> = Lexer::new(b"{\\f1\\li-20 a\r\n\\'e9\\*\\bin3 {}}x}\\").collect();
        assert_eq!(
            found,
            [Open, Word("f", Some(1)), Word("li", Some(-20)), Text(b"a"), Byte(0xe9), Symbol(b'*'), Binary(b"{}}"), Text(b"x"), Close]
        );
        assert_eq!(Lexer::new(b"\\bin99999 ab").next(), Some(Binary(b"ab")));
    }
}
