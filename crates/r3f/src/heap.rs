use core::alloc::{GlobalAlloc, Layout};
use core::ptr;

use crate::gfx;
use crate::sync::Mutex;

const UNIT: usize = size_of::<Free>();

struct Free {
    size: usize,
    next: *mut Free,
}

pub(crate) struct Heap {
    first: *mut Free,
}

unsafe impl Send for Heap {}

impl Heap {
    pub const fn empty() -> Self {
        Self { first: ptr::null_mut() }
    }

    pub unsafe fn add_region(&mut self, start: usize, size: usize) {
        let aligned = start.next_multiple_of(UNIT);
        let size = (start + size).saturating_sub(aligned) / UNIT * UNIT;
        if size > 0 {
            unsafe { self.release(aligned as *mut u8, size) };
        }
    }

    fn has_room(&self, size: usize) -> bool {
        let mut block = self.first;
        unsafe {
            while !block.is_null() && (*block).size < size {
                block = (*block).next;
            }
        }
        !block.is_null()
    }

    fn block_size(layout: Layout) -> Option<usize> {
        layout.size().max(1).checked_next_multiple_of(UNIT)
    }

    fn allocate(&mut self, layout: Layout) -> *mut u8 {
        let Some(wanted) = Self::block_size(layout) else { return ptr::null_mut() };
        let align = layout.align().max(UNIT);

        let mut link: *mut *mut Free = &mut self.first;
        unsafe {
            while !(*link).is_null() {
                let block = *link;
                let (start, size) = (block as usize, (*block).size);
                let padding = start.next_multiple_of(align) - start;

                if size >= padding && size - padding >= wanted {
                    let taken = start + padding;
                    let rest = size - padding - wanted;
                    let mut next = (*block).next;
                    if rest > 0 {
                        let tail = (taken + wanted) as *mut Free;
                        tail.write(Free { size: rest, next });
                        next = tail;
                    }
                    if padding > 0 {
                        block.write(Free { size: padding, next });
                    } else {
                        *link = next;
                    }
                    return taken as *mut u8;
                }
                link = &raw mut (*block).next;
            }
        }
        ptr::null_mut()
    }

    unsafe fn release(&mut self, block: *mut u8, size: usize) {
        let block = block.cast::<Free>();
        unsafe {
            let mut previous: *mut Free = ptr::null_mut();
            let mut next = self.first;
            while !next.is_null() && (next as usize) < block as usize {
                previous = next;
                next = (*next).next;
            }

            block.write(Free { size, next });
            if !next.is_null() && end_of(block) == next as usize {
                (*block).size += (*next).size;
                (*block).next = (*next).next;
            }

            if previous.is_null() {
                self.first = block;
            } else if end_of(previous) == block as usize {
                (*previous).size += (*block).size;
                (*previous).next = (*block).next;
            } else {
                (*previous).next = block;
            }
        }
    }
}

unsafe fn end_of(block: *const Free) -> usize {
    block as usize + unsafe { (*block).size }
}

pub(crate) struct PluginAllocator(pub Mutex<Heap>);

unsafe impl GlobalAlloc for PluginAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let block = self.0.lock().allocate(layout);
        if block.is_null() && gfx::drop_backdrops() { self.0.lock().allocate(layout) } else { block }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        let size = Heap::block_size(layout).unwrap_or(0);
        unsafe { self.0.lock().release(block, size) };
    }
}

#[cfg_attr(target_arch = "arm", global_allocator)]
pub(crate) static HEAP: PluginAllocator = PluginAllocator(Mutex::new(Heap::empty()));

pub(crate) const SPARE: usize = 96 * 1024;

pub(crate) fn has_room(size: usize) -> bool {
    let has_room = || HEAP.0.lock().has_room(size);
    cfg!(not(target_arch = "arm")) || has_room() || (gfx::drop_backdrops() && has_room())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(align(64))]
    struct Arena([u8; 64 * 1024]);

    fn heap(arena: &mut Arena) -> Heap {
        let mut heap = Heap::empty();
        unsafe { heap.add_region(arena.0.as_mut_ptr() as usize, arena.0.len()) };
        heap
    }

    fn free_blocks(heap: &Heap) -> Vec<usize> {
        let mut sizes = Vec::new();
        let mut block = heap.first;
        while !block.is_null() {
            unsafe {
                sizes.push((*block).size);
                block = (*block).next;
            }
        }
        sizes
    }

    #[test]
    fn respects_alignment() {
        let mut arena = Box::new(Arena([0; 64 * 1024]));
        let mut heap = heap(&mut arena);
        for align in [1, 8, 64, 4096] {
            let block = heap.allocate(Layout::from_size_align(24, align).unwrap());
            assert!(!block.is_null());
            assert_eq!(block as usize % align, 0);
        }
    }

    #[test]
    fn returns_null_when_full() {
        let mut arena = Box::new(Arena([0; 64 * 1024]));
        let mut heap = heap(&mut arena);
        assert!(heap.has_room(64 * 1024) && !heap.has_room(64 * 1024 + 1));
        assert!(heap.allocate(Layout::from_size_align(64 * 1024 + 1, 8).unwrap()).is_null());
        assert!(!heap.allocate(Layout::from_size_align(64 * 1024, 8).unwrap()).is_null());
        assert!(heap.allocate(Layout::from_size_align(1, 1).unwrap()).is_null());
    }

    #[test]
    fn random_use_never_overlaps_and_fully_merges() {
        let mut arena = Box::new(Arena([0; 64 * 1024]));
        let mut heap = heap(&mut arena);
        let mut live: Vec<(*mut u8, Layout, u8)> = Vec::new();
        let mut seed = 0x1234_5678_u32;
        let mut random = |limit: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % limit
        };

        for round in 0..20_000 {
            if random(5) < 3 {
                let layout = Layout::from_size_align(random(900) as usize + 1, 1 << random(8)).unwrap();
                let block = heap.allocate(layout);
                if !block.is_null() {
                    let fill = round as u8;
                    unsafe { block.write_bytes(fill, layout.size()) };
                    live.push((block, layout, fill));
                }
            } else if !live.is_empty() {
                let (block, layout, fill) = live.swap_remove(random(live.len() as u32) as usize);
                let bytes = unsafe { core::slice::from_raw_parts(block, layout.size()) };
                assert!(bytes.iter().all(|&byte| byte == fill), "他の領域に上書きされた");
                unsafe { heap.release(block, Heap::block_size(layout).unwrap()) };
            }
        }
        for (block, layout, _) in live {
            unsafe { heap.release(block, Heap::block_size(layout).unwrap()) };
        }
        assert_eq!(free_blocks(&heap), [64 * 1024]);
    }
}
