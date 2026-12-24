#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color(u32);

#[allow(non_upper_case_globals)]
impl Color {
    pub const Black: Self = Self::rgb(0x10, 0x10, 0x10);
    pub const White: Self = Self::rgb(0xE0, 0xE0, 0xE0);
    pub const Gray: Self = Self::rgb(0x90, 0x90, 0x90);
    pub const DarkGray: Self = Self::rgb(0x40, 0x40, 0x40);
    pub const Red: Self = Self::rgb(0xFF, 0x70, 0x60);
    pub const Green: Self = Self::rgb(0x50, 0xD0, 0x50);
    pub const Blue: Self = Self::rgb(0x60, 0xA0, 0xFF);
    pub const Yellow: Self = Self::rgb(0xE8, 0xC0, 0x50);
    pub const Orange: Self = Self::rgb(0xFF, 0x98, 0x40);
    pub const Pink: Self = Self::rgb(0xFF, 0x90, 0xC0);
    pub const Purple: Self = Self::rgb(0xB0, 0x80, 0xFF);
    pub const Cyan: Self = Self::rgb(0x50, 0xD0, 0xE0);

    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self((red as u32) << 16 | (green as u32) << 8 | blue as u32)
    }

    pub(crate) const fn bits(self) -> u32 {
        self.0
    }
}
