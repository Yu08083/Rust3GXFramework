use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, Ordering};

pub struct Global<T> {
    bits: AtomicU32,
    kind: PhantomData<T>,
}

pub unsafe trait Value: Copy {}

macro_rules! value {
    ($($kind:ty)*) => { $(unsafe impl Value for $kind {})* };
}
value!(bool u8 u16 u32 i8 i16 i32 f32);

impl<T: Value> Global<T> {
    pub const fn new(value: T) -> Self {
        union Bits<T: Copy> {
            value: T,
            all: u32,
        }
        let mut bits = Bits { all: 0 };
        bits.value = value;
        Self { bits: AtomicU32::new(unsafe { bits.all }), kind: PhantomData }
    }

    pub fn get(&self) -> T {
        let bits = self.bits.load(Ordering::Relaxed);
        unsafe { (&raw const bits).cast::<T>().read() }
    }

    pub fn set(&self, value: T) {
        self.bits.store(Self::new(value).bits.into_inner(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_every_size_survive() {
        static FLAG: Global<bool> = Global::new(true);
        static SMALL: Global<i8> = Global::new(-1);
        static SPEED: Global<f32> = Global::new(1.5);
        assert!(FLAG.get() && SMALL.get() == -1 && SPEED.get() == 1.5);

        FLAG.set(false);
        SMALL.set(-128);
        SPEED.set(-0.25);
        assert!(!FLAG.get() && SMALL.get() == -128 && SPEED.get() == -0.25);
    }
}
