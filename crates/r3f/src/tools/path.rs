use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::process::Process;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Path {
    pub base: u32,
    pub offsets: Vec<u32>,
}

impl Path {
    pub fn direct(address: u32) -> Self {
        Self { base: address, offsets: Vec::new() }
    }

    pub fn resolve(&self) -> Option<u32> {
        Process::follow(self.base, &self.offsets)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text: String = text.split_whitespace().collect();
        let depth = text.chars().take_while(|character| *character == '[').count();
        let mut parts = text[depth..].split(']');
        let number = |digits: &str| u32::from_str_radix(digits, 16).ok();
        let base = number(parts.next()?)?;
        let offsets: Vec<u32> = parts
            .map(|part| if part.is_empty() { Some(0) } else { number(part.strip_prefix('+')?) })
            .collect::<Option<_>>()?;
        (offsets.len() == depth).then_some(Self { base, offsets })
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for _ in &self.offsets {
            f.write_str("[")?;
        }
        write!(f, "{:08X}", self.base)?;
        for offset in &self.offsets {
            write!(f, "]+{offset:X}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_survive_a_round_trip() {
        let path = Path { base: 0x0080_0000, offsets: vec![0x10, 0x24] };
        assert_eq!(path.to_string(), "[[00800000]+10]+24");
        assert_eq!(Path::parse("[[00800000] + 10] + 24"), Some(path));
        assert_eq!(Path::direct(0x0830_1234).to_string(), "08301234");
        assert_eq!(Path::parse("8301234"), Some(Path::direct(0x0830_1234)));
        assert_eq!(Path::parse("[00800000]"), Some(Path { base: 0x0080_0000, offsets: vec![0] }));
        for wrong in ["", "[[00800000]+10", "00800000]+10", "[xyz]+1", "[00800000]10"] {
            assert_eq!(Path::parse(wrong), None, "{wrong}");
        }
    }
}
