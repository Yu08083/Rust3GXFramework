use core::fmt::{self, Write};

#[macro_export]
macro_rules! log {
    ($($argument:tt)*) => { $crate::log::write(format_args!($($argument)*)) };
}

#[doc(hidden)]
pub fn write(message: fmt::Arguments<'_>) {
    let mut line = Line::<256>::new();
    let _ = line.write_fmt(message);
    #[cfg(target_arch = "arm")]
    crate::sys::svc::output_debug_string(line.as_str());
}

pub(crate) struct Line<const N: usize> {
    bytes: [u8; N],
    length: usize,
}

impl<const N: usize> Line<N> {
    pub const fn new() -> Self {
        Self { bytes: [0; N], length: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.length]).unwrap_or("")
    }
}

impl<const N: usize> Write for Line<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for character in text.chars() {
            let end = self.length + character.len_utf8();
            let Some(space) = self.bytes.get_mut(self.length..end) else { return Err(fmt::Error) };
            character.encode_utf8(space);
            self.length = end;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_cut_between_characters() {
        let mut line = Line::<7>::new();
        assert!(line.write_str("あいう").is_err());
        assert_eq!(line.as_str(), "あい");
    }
}
