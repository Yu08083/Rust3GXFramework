use core::cell::UnsafeCell;
use core::fmt;

use crate::arm::{RelocateError, relocate};
use crate::code::{self, Kind, RewriteError, read_code};
use crate::process::read;
use crate::running;
use crate::sys::svc;

pub struct Hook<F> {
    replacement: F,
    original: Trampoline,
}

struct Trampoline(UnsafeCell<[u32; Self::WORDS]>);

impl Trampoline {
    const WORDS: usize = 10;
}

unsafe impl Sync for Trampoline {}

impl<F: Function> Hook<F> {
    pub const fn new(replacement: F) -> Self {
        Self { replacement, original: Trampoline(UnsafeCell::new([0; Trampoline::WORDS])) }
    }

    pub fn enable(&'static self, address: u32) -> bool {
        running::record(self.install(address))
    }

    pub fn disable(&self) {
        let kind = self.kind();
        code::restore(|rewrite| rewrite.kind == kind);
    }

    pub fn original(&'static self) -> F {
        let code = self.original.0.get();
        unsafe {
            let is_ready = code.cast::<u32>().read_volatile() != 0;
            assert!(is_ready, "original() was called before enable()");
            F::from_address(code as usize)
        }
    }

    fn kind(&self) -> Kind {
        Kind::Jump(self.replacement.address() as u32)
    }

    fn install(&'static self, address: u32) -> Result<(), HookError> {
        if code::is_active(address, self.kind()) {
            return Ok(());
        }
        if address & 1 != 0 {
            return Err(HookError::Thumb);
        }
        self.disable();
        let jump = code::jump(address, self.replacement.address() as u32);
        let original = read_code(address, jump.len())?;
        self.write_trampoline(&relocate(address, &original, read)?);
        Ok(code::rewrite(address, &jump, self.kind())?)
    }

    fn write_trampoline(&self, code: &[u32]) {
        let start = self.original.0.get().cast::<u32>();
        assert!(code.len() <= Trampoline::WORDS);
        for (index, word) in code.iter().enumerate() {
            unsafe { start.add(index).write_volatile(*word) };
        }
        let size = size_of_val(code) as u32;
        svc::flush_data_cache(start as usize as u32, size);
        svc::invalidate_instruction_cache(start as usize as u32, size);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HookError {
    Rewrite(RewriteError),
    Unsupported { word: u32 },
    TooShort,
    Thumb,
    Exclusive,
}

impl From<RewriteError> for HookError {
    fn from(error: RewriteError) -> Self {
        Self::Rewrite(error)
    }
}

impl From<RelocateError> for HookError {
    fn from(error: RelocateError) -> Self {
        match error {
            RelocateError::Unsupported { word } => Self::Unsupported { word },
            RelocateError::TooShort => Self::TooShort,
        }
    }
}

impl fmt::Display for HookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rewrite(error) => error.fmt(f),
            Self::Unsupported { word } => write!(f, "フックに対応していない命令です（{word:08X}）"),
            Self::TooShort => f.write_str("関数が短すぎてフックできません"),
            Self::Thumb => f.write_str("Thumb 命令の関数はフックできません"),
            Self::Exclusive => f.write_str("ldrex と strex の間には割り込めません"),
        }
    }
}

pub unsafe trait Function: Copy + 'static {
    #[doc(hidden)]
    fn address(self) -> usize;
    #[doc(hidden)]
    unsafe fn from_address(address: usize) -> Self;
}

macro_rules! function {
    ($($argument:ident)*) => {
        unsafe impl<R: 'static, $($argument: 'static),*> Function for extern "C" fn($($argument),*) -> R {
            fn address(self) -> usize {
                self as usize
            }
            unsafe fn from_address(address: usize) -> Self {
                unsafe { core::mem::transmute::<usize, Self>(address) }
            }
        }
    };
}
function!();
function!(A);
function!(A B);
function!(A B C);
function!(A B C D);
function!(A B C D E);
function!(A B C D E F);
function!(A B C D E F G);
function!(A B C D E F G H);
