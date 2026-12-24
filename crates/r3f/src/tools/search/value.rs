use alloc::format;
use alloc::string::String;
use core::fmt::{Display, LowerExp};

use crate::process::Process;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
}

impl Kind {
    pub const ALL: [Self; 6] = [Self::U8, Self::U16, Self::U32, Self::U64, Self::F32, Self::F64];
    pub const NAMES: [&str; 6] = [
        "1バイト（0〜255）",
        "2バイト（0〜65535）",
        "4バイト",
        "8バイト",
        "小数（4バイト）",
        "小数（8バイト）",
    ];

    pub const CODES: [&str; 6] = ["u8", "u16", "u32", "u64", "f32", "f64"];

    pub fn code(self) -> &'static str {
        Self::CODES[self as usize]
    }

    pub fn read(self, address: u32) -> Option<u64> {
        Process::read_bytes(address, self.size()).map(|bytes| self.load(&bytes))
    }

    pub fn write(self, address: u32, value: u64) -> bool {
        match self.size() {
            1 => Process::write8(address, value as u8),
            2 => Process::write16(address, value as u16),
            4 => Process::write32(address, value as u32),
            _ => Process::write64(address, value),
        }
    }

    pub fn size(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
            Self::U64 | Self::F64 => 8,
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    pub fn max(self) -> u64 {
        u64::MAX >> (64 - self.size() * 8)
    }

    pub fn format(self, bits: u64, is_hex: bool) -> String {
        match self {
            Self::F32 => {
                let value = f32::from_bits(bits as u32);
                format_float(value, value.into())
            }
            Self::F64 => {
                let value = f64::from_bits(bits);
                format_float(value, value)
            }
            _ if is_hex => format!("{bits:0width$X}", width = self.size() * 2),
            _ => format!("{bits}"),
        }
    }

    pub fn load(self, bytes: &[u8]) -> u64 {
        let mut all = [0; 8];
        all[..self.size()].copy_from_slice(&bytes[..self.size()]);
        u64::from_le_bytes(all)
    }

    pub fn bits_of(self, value: f64) -> u64 {
        if self == Self::F32 { u64::from((value as f32).to_bits()) } else { value.to_bits() }
    }
}

fn format_float(value: impl Display + LowerExp, size: f64) -> String {
    let is_short = size == 0.0 || (1e-4..1e10).contains(&size.abs());
    if is_short { format!("{value}") } else { format!("{value:e}") }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Comparison {
    Equal,
    NotEqual,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Test {
    Any,
    Range { low: u64, high: u64, is_inverted: bool },
    Previous(u8),
    Difference(u64),
}

const SMALLER: u8 = 0b001;
const SAME: u8 = 0b010;
const LARGER: u8 = 0b100;

impl Test {
    pub fn value(kind: Kind, comparison: Comparison, value: u64, tolerance: f64) -> Self {
        const NOTHING: Test = Test::Range { low: 1, high: 0, is_inverted: false };

        let range = |low, high| Self::Range { low, high, is_inverted: false };
        if kind.is_float() {
            let center =
                if kind == Kind::F32 { f32::from_bits(value as u32).into() } else { f64::from_bits(value) };
            let near = |offset: f64| kind.bits_of(center + offset);
            let (lowest, highest) = (kind.bits_of(f64::NEG_INFINITY), kind.bits_of(f64::INFINITY));
            let (low, high) = (near(-tolerance), near(tolerance));
            let next = |up: bool| match kind {
                Kind::F32 if up => f32::from_bits(value as u32).next_up().to_bits().into(),
                Kind::F32 => f32::from_bits(value as u32).next_down().to_bits().into(),
                _ if up => f64::from_bits(value).next_up().to_bits(),
                _ => f64::from_bits(value).next_down().to_bits(),
            };
            return match comparison {
                Comparison::Equal => range(low, high),
                Comparison::NotEqual => Self::Range { low, high, is_inverted: true },
                Comparison::Greater => range(next(true), highest),
                Comparison::GreaterOrEqual => range(value, highest),
                Comparison::Less => range(lowest, next(false)),
                Comparison::LessOrEqual => range(lowest, value),
            };
        }
        match comparison {
            Comparison::Equal => range(value, value),
            Comparison::NotEqual => Self::Range { low: value, high: value, is_inverted: true },
            Comparison::Greater if value == kind.max() => NOTHING,
            Comparison::Greater => range(value + 1, kind.max()),
            Comparison::GreaterOrEqual => range(value, kind.max()),
            Comparison::Less if value == 0 => NOTHING,
            Comparison::Less => range(0, value - 1),
            Comparison::LessOrEqual => range(0, value),
        }
    }

    pub fn previous(comparison: Comparison) -> Self {
        Self::Previous(match comparison {
            Comparison::Equal => SAME,
            Comparison::NotEqual => SMALLER | LARGER,
            Comparison::Greater => LARGER,
            Comparison::GreaterOrEqual => LARGER | SAME,
            Comparison::Less => SMALLER,
            Comparison::LessOrEqual => SMALLER | SAME,
        })
    }

    pub fn with_old(self, kind: Kind, old: u64) -> Self {
        let comparison = match self {
            Self::Previous(SAME) => Comparison::Equal,
            Self::Previous(LARGER) => Comparison::Greater,
            Self::Previous(SMALLER) => Comparison::Less,
            Self::Previous(mask) if mask == LARGER | SAME => Comparison::GreaterOrEqual,
            Self::Previous(mask) if mask == SMALLER | SAME => Comparison::LessOrEqual,
            Self::Previous(_) => Comparison::NotEqual,
            Self::Difference(difference) => {
                let sum = match kind {
                    Kind::F32 => {
                        (f32::from_bits(old as u32) + f32::from_bits(difference as u32)).to_bits().into()
                    }
                    Kind::F64 => (f64::from_bits(old) + f64::from_bits(difference)).to_bits(),
                    _ => old.wrapping_add(difference) & kind.max(),
                };
                return Self::value(kind, Comparison::Equal, sum, 0.0);
            }
            _ => return self,
        };
        Self::value(kind, comparison, old, 0.0)
    }

    pub fn only_value(self) -> Option<u64> {
        match self {
            Self::Range { low, high, is_inverted: false } if low == high => Some(low),
            _ => None,
        }
    }

    pub fn matches(self, kind: Kind, current: u64, old: u64) -> bool {
        match kind {
            Kind::U8 => self.matches_as::<u8>(current, old),
            Kind::U16 => self.matches_as::<u16>(current, old),
            Kind::U32 => self.matches_as::<u32>(current, old),
            Kind::U64 => self.matches_as::<u64>(current, old),
            Kind::F32 => self.matches_as::<f32>(current, old),
            Kind::F64 => self.matches_as::<f64>(current, old),
        }
    }

    fn matches_as<T: Number>(self, current: u64, old: u64) -> bool {
        let (current, old) = (T::from_raw(current), T::from_raw(old));
        match self {
            Self::Any => true,
            Self::Range { low, high, is_inverted } => {
                is_in_range(current, T::from_raw(low), T::from_raw(high), is_inverted)
            }
            Self::Previous(mask) => is_related(current, old, mask),
            Self::Difference(difference) => current.is_sum(old, T::from_raw(difference)),
        }
    }

    pub fn scan(self, kind: Kind, current: &[u8], old: &[u8], step: usize, hits: &mut [u32]) {
        match kind {
            Kind::U8 => self.scan_as::<u8>(current, old, step, hits),
            Kind::U16 => self.scan_as::<u16>(current, old, step, hits),
            Kind::U32 => self.scan_as::<u32>(current, old, step, hits),
            Kind::U64 => self.scan_as::<u64>(current, old, step, hits),
            Kind::F32 => self.scan_as::<f32>(current, old, step, hits),
            Kind::F64 => self.scan_as::<f64>(current, old, step, hits),
        }
    }

    fn scan_as<T: Number>(self, current: &[u8], old: &[u8], step: usize, hits: &mut [u32]) {
        let size = size_of::<T>();
        let count = (current.len() + 1).saturating_sub(size).div_ceil(step).min(hits.len() * 32);
        let load = |bytes: &[u8], index: usize| unsafe {
            bytes.as_ptr().add(index * step).cast::<T>().read_unaligned()
        };
        match self {
            Self::Any => collect(count, hits, |_| true),
            Self::Range { low, high, is_inverted } => {
                let (low, high) = (T::from_raw(low), T::from_raw(high));
                collect(count, hits, |index| is_in_range(load(current, index), low, high, is_inverted));
            }
            Self::Previous(mask) => {
                assert!(old.len() >= current.len());
                collect(count, hits, |index| is_related(load(current, index), load(old, index), mask));
            }
            Self::Difference(difference) => {
                assert!(old.len() >= current.len());
                let difference = T::from_raw(difference);
                collect(count, hits, |index| load(current, index).is_sum(load(old, index), difference));
            }
        }
    }
}

#[inline(always)]
fn collect(count: usize, hits: &mut [u32], is_hit: impl Fn(usize) -> bool) {
    for (word, hits) in hits.iter_mut().enumerate() {
        *hits = 0;
        let start = word * 32;
        for index in start..count.min(start + 32) {
            if is_hit(index) {
                *hits |= 1 << (index - start);
            }
        }
    }
}

#[inline(always)]
fn is_in_range<T: Number>(value: T, low: T, high: T, is_inverted: bool) -> bool {
    if is_inverted { value < low || value > high } else { low <= value && value <= high }
}

#[inline(always)]
fn is_related<T: Number>(current: T, old: T, mask: u8) -> bool {
    let relation = if current > old {
        LARGER
    } else if current < old {
        SMALLER
    } else if current.is_same(old) {
        SAME
    } else {
        return mask == SMALLER | LARGER;
    };
    mask & relation != 0
}

trait Number: Copy + PartialOrd {
    fn from_raw(bits: u64) -> Self;
    fn is_sum(self, old: Self, difference: Self) -> bool;
    fn is_same(self, other: Self) -> bool;
}

macro_rules! integer {
    ($($kind:ty)*) => { $(
        impl Number for $kind {
            fn from_raw(bits: u64) -> Self {
                bits as Self
            }
            fn is_sum(self, old: Self, difference: Self) -> bool {
                self == old.wrapping_add(difference)
            }
            fn is_same(self, other: Self) -> bool {
                self == other
            }
        }
    )* };
}
integer!(u8 u16 u32 u64);

macro_rules! float {
    ($($kind:ident $bits:ty)*) => { $(
        impl Number for $kind {
            fn from_raw(bits: u64) -> Self {
                Self::from_bits(bits as $bits)
            }
            fn is_sum(self, old: Self, difference: Self) -> bool {
                let error = self - (old + difference);
                error.abs() <= difference.abs() * 0.001
            }
            fn is_same(self, other: Self) -> bool {
                self == other || self.to_bits() == other.to_bits()
            }
        }
    )* };
}
float!(f32 u32 f64 u64);

#[cfg(test)]
mod tests {
    use super::*;
    use Comparison::*;

    const COMPARISONS: [Comparison; 6] = [Equal, NotEqual, Greater, GreaterOrEqual, Less, LessOrEqual];

    fn passes(comparison: Comparison, left: f64, right: f64) -> bool {
        match comparison {
            Equal => left == right,
            NotEqual => left != right,
            Greater => left > right,
            GreaterOrEqual => left >= right,
            Less => left < right,
            LessOrEqual => left <= right,
        }
    }

    #[test]
    fn every_comparison_works_for_every_kind() {
        for kind in Kind::ALL {
            let numbers = [0.0, 1.0, 100.0, 254.0, 255.0];
            let bits = |number: f64| if kind.is_float() { kind.bits_of(number) } else { number as u64 };
            for comparison in COMPARISONS {
                for (left, right) in numbers.iter().flat_map(|left| numbers.map(|right| (*left, right))) {
                    let expected = passes(comparison, left, right);
                    let with_value = Test::value(kind, comparison, bits(right), 0.0);
                    assert_eq!(
                        with_value.matches(kind, bits(left), 0),
                        expected,
                        "{kind:?} {left} {comparison:?} {right}"
                    );
                    let with_old = Test::previous(comparison);
                    assert_eq!(
                        with_old.matches(kind, bits(left), bits(right)),
                        expected,
                        "{kind:?} {left} {right}"
                    );
                }
            }
            let grown = Test::Difference(bits(5.0));
            assert!(
                grown.matches(kind, bits(15.0), bits(10.0)) && !grown.matches(kind, bits(14.0), bits(10.0))
            );
        }
        let shrunk = Test::Difference(5_u64.wrapping_neg());
        assert!(shrunk.matches(Kind::U16, 10, 15) && !shrunk.matches(Kind::U16, 15, 10));
        assert!(!Test::value(Kind::U8, Greater, 255, 0.0).matches(Kind::U8, 255, 0));
        assert!(!Test::value(Kind::U64, Less, 0, 0.0).matches(Kind::U64, u64::MAX, 0));
    }

    #[test]
    fn a_known_old_value_can_be_built_in() {
        for kind in Kind::ALL {
            let bits =
                |number: u32| if kind.is_float() { kind.bits_of(number.into()) } else { number.into() };
            let mut tests = vec![Test::Difference(bits(3))];
            tests.extend(COMPARISONS.map(Test::previous));
            for (test, current) in
                tests.iter().flat_map(|test| [6, 7, 8, 10].map(|current| (test, bits(current))))
            {
                let expected = test.matches(kind, current, bits(7));
                assert_eq!(
                    test.with_old(kind, bits(7)).matches(kind, current, 0),
                    expected,
                    "{kind:?} {test:?}"
                );
            }
        }
    }

    #[test]
    fn fractions_allow_a_small_difference() {
        let bits = |value: f32| u64::from(value.to_bits());
        let near = Test::value(Kind::F32, Equal, bits(87.0), 1.0);
        for (value, expected) in [(87.9, true), (86.0, true), (88.1, false), (85.9, false), (f32::NAN, false)]
        {
            assert_eq!(near.matches(Kind::F32, bits(value), 0), expected, "{value}");
        }
        let far = Test::value(Kind::F32, NotEqual, bits(87.0), 1.0);
        assert!(far.matches(Kind::F32, bits(90.0), 0) && !far.matches(Kind::F32, bits(f32::NAN), 0));
    }

    #[test]
    fn scanning_agrees_with_testing_one_by_one() {
        let mut state = 1_u32;
        let mut bytes = |count: usize| -> Vec<u8> {
            (0..count)
                .map(|_| {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    if state >> 28 > 6 { 0 } else { (state >> 16) as u8 & 3 }
                })
                .collect()
        };
        let (current, old) = (bytes(300), bytes(300));
        for kind in Kind::ALL {
            let value = kind.load(&current[40..]);
            let mut tests = vec![Test::Any, Test::Difference(1)];
            tests.extend(COMPARISONS.map(|comparison| Test::value(kind, comparison, value, 0.0)));
            tests.extend(COMPARISONS.map(Test::previous));
            for step in [1, 2, 4] {
                for test in &tests {
                    let mut hits = [u32::MAX; 10];
                    test.scan(kind, &current, &old, step, &mut hits);
                    for index in 0..hits.len() * 32 {
                        let at = index * step;
                        let expected = at + kind.size() <= current.len()
                            && test.matches(kind, kind.load(&current[at..]), kind.load(&old[at..]));
                        assert_eq!(
                            hits[index / 32] >> (index % 32) & 1 != 0,
                            expected,
                            "{kind:?} {step} {test:?} {at}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn values_are_shown_in_both_bases() {
        assert_eq!(Kind::U16.format(255, false), "255");
        assert_eq!(Kind::U16.format(255, true), "00FF");
        assert_eq!(Kind::F32.format(1.5_f32.to_bits().into(), true), "1.5");
        assert_eq!((Kind::U8.max(), Kind::U64.max()), (255, u64::MAX));
    }
}
