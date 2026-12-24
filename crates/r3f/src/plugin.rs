use core::sync::atomic::AtomicI32;

#[allow(dead_code)]
#[repr(C)]
pub struct PluginHeader {
    magic: u32,
    version: u32,
    pub(crate) heap_address: u32,
    pub(crate) heap_size: u32,
    image_size: u32,
    is_default_plugin: u32,
    pub(crate) event: *const AtomicI32,
    pub(crate) reply: *const AtomicI32,
}

impl PluginHeader {
    pub(crate) fn is_default(&self) -> bool {
        self.is_default_plugin != 0
    }

    pub(crate) fn get() -> &'static Self {
        const ADDRESS: *const PluginHeader = 0x0700_0000 as *const PluginHeader;
        unsafe { &*ADDRESS }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Memory {
    Mib2,
    Mib5,
    Mib10,
}

impl Memory {
    const fn flags(self) -> u32 {
        const RUNS_EVERYWHERE: u32 = 2 << 4;
        const SWAP_NOT_NEEDED: u32 = 1 << 7;
        let size = match self {
            Self::Mib2 => 1 << 2 | SWAP_NOT_NEEDED,
            Self::Mib5 => 0 << 2,
            Self::Mib10 => 2 << 2,
        };
        size | RUNS_EVERYWHERE
    }
}

#[doc(hidden)]
#[repr(C)]
pub struct PluginMeta {
    magic: [u8; 8],
    title: Block,
    author: Block,
    summary: Block,
    description: Block,
    targets: Block,
    version: u32,
    flags: u32,
}

#[repr(C)]
struct Block {
    address: *const u8,
    count: usize,
}

unsafe impl Sync for PluginMeta {}

#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<PluginMeta>() == 0x38);

impl PluginMeta {
    #[doc(hidden)]
    pub const fn new(
        [title, author, summary, description]: [&'static str; 4],
        targets: &'static [u32],
        version: u32,
        memory: Memory,
    ) -> Self {
        assert!(!title.is_empty(), "plugin! の title が空です");
        Self {
            magic: *b"R3FMETA1",
            title: Block::text(title),
            author: Block::text(author),
            summary: Block::text(summary),
            description: Block::text(description),
            targets: Block { address: targets.as_ptr().cast(), count: targets.len() },
            version,
            flags: memory.flags(),
        }
    }
}

impl Block {
    const fn text(text: &'static str) -> Self {
        Self { address: text.as_ptr(), count: text.len() }
    }
}

#[doc(hidden)]
pub const fn low_title_ids<const N: usize>(ids: &[u64]) -> [u32; N] {
    let mut low = [0; N];
    let mut index = 0;
    while index < N {
        low[index] = ids[index] as u32;
        index += 1;
    }
    low
}

#[doc(hidden)]
pub const fn version(major: &str, minor: &str, patch: &str) -> u32 {
    parse_u8(major) << 24 | parse_u8(minor) << 16 | parse_u8(patch) << 8
}

const fn parse_u8(text: &str) -> u32 {
    let digits = text.as_bytes();
    let mut value = 0;
    let mut index = 0;
    while index < digits.len() {
        value = value * 10 + (digits[index] - b'0') as u32;
        index += 1;
    }
    assert!(value <= 255, "版数の各要素は 0〜255 です");
    value
}

#[macro_export]
macro_rules! plugin {
    (
        title: $title:expr,
        author: $author:expr
        $(, summary: $summary:expr)?
        $(, description: $description:expr)?
        $(, targets: [$($target:expr),* $(,)?])?
        $(, memory: $memory:ident)?
        $(,)?
    ) => {
        const _: () = {
            use $crate::plugin::{Memory, PluginMeta, low_title_ids, version};

            const TARGETS: &[u64] = &[$($($target),*)?];
            static LOW_TARGETS: [u32; TARGETS.len()] = low_title_ids(TARGETS);

            #[used]
            #[unsafe(link_section = ".3gx.meta")]
            static META: PluginMeta = PluginMeta::new(
                [
                    $title,
                    $author,
                    $crate::plugin!(@or "" $(, $summary)?),
                    $crate::plugin!(@or "" $(, $description)?),
                ],
                &LOW_TARGETS,
                version(
                    env!("CARGO_PKG_VERSION_MAJOR"),
                    env!("CARGO_PKG_VERSION_MINOR"),
                    env!("CARGO_PKG_VERSION_PATCH"),
                ),
                $crate::plugin!(@or Memory::Mib2 $(, Memory::$memory)?),
            );

            #[unsafe(no_mangle)]
            extern "Rust" fn r3f_plugin_main() {
                main()
            }
        };
    };
    (@or $default:expr) => { $default };
    (@or $default:expr, $value:expr) => { $value };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_uses_one_byte_per_part() {
        assert_eq!(version("1", "2", "3"), 0x0102_0300);
        assert_eq!(version("0", "12", "255"), 0x000C_FF00);
    }

    #[test]
    fn title_ids_keep_the_low_half() {
        assert_eq!(low_title_ids::<2>(&[0x0004_0000_0008_6200, 1]), [0x0008_6200, 1]);
    }

    #[test]
    fn only_the_small_layout_avoids_swapping() {
        assert_eq!(Memory::Mib2.flags(), 0b1010_0100);
        assert_eq!(Memory::Mib5.flags(), 0b0010_0000);
        assert_eq!(Memory::Mib10.flags(), 0b0010_1000);
    }
}
