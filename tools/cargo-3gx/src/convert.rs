use crate::bytes::{read_u32, slice};
use crate::elf::{Elf, Segment};
use crate::format::{IMAGE_BASE, Image, Info, Plugin};

const META_SECTION: &str = ".3gx.meta";
const META_MAGIC: &[u8] = b"R3FMETA1";
const MINIMUM_HEAP: u32 = 64 * 1024;

const LINUX_HELPERS: [u32; 4] = [0xFFFF_0F60, 0xFFFF_0FA0, 0xFFFF_0FC0, 0xFFFF_0FE0];

pub fn plugin_from_elf(bytes: &[u8]) -> Result<Plugin, String> {
    let elf = Elf::parse(bytes)?;
    let plugin = Plugin { info: read_info(&elf)?, image: read_image(&elf)? };

    match plugin.heap_size() {
        Some(heap) if heap >= MINIMUM_HEAP => Ok(plugin),
        _ => Err(format!(
            "プラグインが大きすぎます: 実行イメージ {} KiB / 割り当て {} KiB（plugin! の memory を増やしてください）",
            plugin.image.mapped_size() / 1024,
            plugin.info.memory_size() / 1024,
        )),
    }
}

fn read_info(elf: &Elf) -> Result<Info, String> {
    let meta =
        elf.section(META_SECTION)?.ok_or("メタ情報がありません。r3f::plugin! を書いたか確認してください")?;
    if slice(meta, 0, META_MAGIC.len())? != META_MAGIC {
        return Err("メタ情報の版が違います。r3f と cargo-3gx の版をそろえてください".into());
    }

    let text = |offset| -> Result<String, String> {
        let raw = elf_block(elf, meta, offset, 1)?;
        String::from_utf8(raw.to_vec()).map_err(|_| "メタ情報の文字列がUTF-8ではありません".into())
    };
    let targets = elf_block(elf, meta, 0x28, 4)?;

    Ok(Info {
        title: text(0x08)?,
        author: text(0x10)?,
        summary: text(0x18)?,
        description: text(0x20)?,
        targets: (0..targets.len()).step_by(4).map(|at| read_u32(targets, at)).collect::<Result<_, _>>()?,
        version: read_u32(meta, 0x30)?,
        flags: read_u32(meta, 0x34)?,
    })
}

fn elf_block<'a>(elf: &Elf<'a>, meta: &[u8], offset: usize, item_size: usize) -> Result<&'a [u8], String> {
    let address = read_u32(meta, offset)?;
    let count = read_u32(meta, offset + 4)? as usize;
    if count == 0 { Ok(&[]) } else { elf.read_memory(address, count * item_size) }
}

fn read_image(elf: &Elf) -> Result<Image, String> {
    let find = |matches: fn(&Segment) -> bool| elf.segments.iter().find(|segment| matches(segment));
    let code = find(|s| s.executable).ok_or("コードがありません")?;
    let rodata = find(|s| !s.executable && !s.writable);
    let data = find(|s| s.writable);

    if elf.entry != IMAGE_BASE || code.address != IMAGE_BASE {
        return Err(format!(
            "開始アドレスが 0x{IMAGE_BASE:08X} ではありません（リンカースクリプトを確認してください）"
        ));
    }

    let mut next = IMAGE_BASE;
    for segment in [Some(code), rodata, data].into_iter().flatten() {
        let file_size = segment.data.len() as u32;
        let is_fully_in_file = segment.writable || file_size == segment.memory_size;
        if segment.address != next || !file_size.is_multiple_of(4) || !is_fully_in_file {
            return Err(format!("セクションの配置が不正です（0x{:08X}）", segment.address));
        }
        next += file_size;
    }

    if let Some(helper) = LINUX_HELPERS.iter().find(|helper| contains_word(code.data, **helper)) {
        return Err(format!("3DSに無いLinux用の関数（0x{helper:08X}）を参照しています"));
    }

    let bytes_of = |segment: Option<&Segment>| segment.map_or(Vec::new(), |s| s.data.to_vec());
    Ok(Image {
        code: code.data.to_vec(),
        rodata: bytes_of(rodata),
        data: bytes_of(data),
        bss_size: data.map_or(0, |s| s.memory_size - s.data.len() as u32),
    })
}

fn contains_word(code: &[u8], wanted: u32) -> bool {
    code.as_chunks().0.contains(&wanted.to_le_bytes())
}
