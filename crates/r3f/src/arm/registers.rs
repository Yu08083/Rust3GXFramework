#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Registers {
    pub s: [f32; 16],
    pub cpsr: u32,
    pub(crate) fpscr: u32,
    pub sp: u32,
    pub r: [u32; 13],
    pub lr: u32,
    pub pc: u32,
}

impl Registers {
    pub(crate) const NAMES: [&str; 16] =
        ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc"];

    pub(crate) fn get(&self, index: usize) -> u32 {
        match index {
            0..=12 => self.r[index],
            13 => self.sp,
            14 => self.lr,
            _ => self.pc,
        }
    }

    pub(crate) fn set(&mut self, index: usize, value: u32) {
        match index {
            0..=12 => self.r[index] = value,
            13 => {}
            14 => self.lr = value,
            _ => self.pc = value,
        }
    }

    pub(super) fn operand(&self, index: u32) -> u32 {
        let value = self.get(index as usize);
        if index == 15 { value.wrapping_add(8) } else { value }
    }
}
