use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use crate::tools::path::Path;

#[derive(Clone, Copy)]
struct Node {
    address: u32,
    offset: u32,
    next: u32,
}

const END: u32 = u32::MAX;

pub struct Scan<'a> {
    pub memory: Vec<(u32, &'a [u32])>,
    pub fixed: Vec<Range<u32>>,
    pub reach: u32,
    pub depth: usize,
    pub limit: usize,
}

pub struct Found {
    pub paths: Vec<Path>,
    pub is_cut: bool,
}

pub const NODE_SIZE: usize = size_of::<Node>();
const PATH_LIMIT: usize = 1000;

impl Scan<'_> {
    pub fn run(&self, goal: u32, mut goes_on: impl FnMut(u32, u32) -> bool) -> Found {
        let total = self.memory.iter().map(|(_, words)| words.len() as u32).sum::<u32>() * self.depth as u32;
        let (mut paths, mut done, mut is_cut) = (Vec::new(), 0, false);
        let mut nodes = Vec::with_capacity(self.limit);
        nodes.push(Node { address: goal, offset: 0, next: END });
        let mut levels: Vec<Range<usize>> = core::iter::once(0..1).collect();
        while levels.len() <= self.depth {
            let targets = levels[levels.len() - 1].clone();
            let filter = Filter::new(&nodes[targets.clone()], self.reach);
            for (address, value) in self.pointers(&filter, |count| {
                done += count;
                goes_on(done, total)
            }) {
                let before = nodes[targets.clone()].partition_point(|node| node.address < value);
                let next = targets.start + before;
                let Some(target) = nodes[..targets.end].get(next) else { continue };
                let node = Node { address, offset: target.address - value, next: next as u32 };
                let is_known = |level: &Range<usize>| {
                    nodes[level.clone()].binary_search_by_key(&address, |node| node.address).is_ok()
                };
                if node.offset > self.reach || levels.iter().any(is_known) {
                    continue;
                }
                if self.fixed.iter().any(|range| range.contains(&address)) {
                    paths.push(path(&nodes, node));
                } else if nodes.len() < self.limit {
                    nodes.push(node);
                } else {
                    is_cut = true;
                }
                if paths.len() == PATH_LIMIT {
                    is_cut = true;
                    break;
                }
            }
            if nodes.len() == targets.end || paths.len() == PATH_LIMIT || !goes_on(done, total) {
                break;
            }
            levels.push(targets.end..nodes.len());
        }
        paths.sort_by_key(|path| (path.offsets.len(), path.offsets.iter().sum::<u32>()));
        Found { paths, is_cut }
    }

    fn pointers(
        &self,
        filter: &Filter,
        mut goes_on: impl FnMut(u32) -> bool,
    ) -> impl Iterator<Item = (u32, u32)> {
        const CHUNK: usize = 0x4000;
        let chunks = self.memory.iter().flat_map(|(start, words)| {
            let starts = (*start..).step_by(CHUNK * 4);
            words.chunks(CHUNK).zip(starts)
        });
        let chunks = chunks.take_while(move |(words, _)| goes_on(words.len() as u32));
        chunks.flat_map(move |(words, start)| {
            let passing = words.iter().enumerate().filter(|(_, value)| filter.passes(**value));
            passing.map(move |(index, value)| (start + index as u32 * 4, *value))
        })
    }
}

fn path(nodes: &[Node], last: Node) -> Path {
    let following = |node: &Node| nodes.get(node.next as usize).filter(|node| node.next != END).copied();
    let offsets = core::iter::successors(Some(last), following).map(|node| node.offset).collect();
    Path { base: last.address, offsets }
}

struct Filter {
    pages: Vec<u32>,
}

impl Filter {
    const PAGE_BITS: u32 = 12;
    const END: u32 = 0x4000_0000;

    fn new(targets: &[Node], reach: u32) -> Self {
        let mut pages = vec![0; (Self::END >> Self::PAGE_BITS) as usize / 32];
        for Node { address, .. } in targets {
            let first = address.saturating_sub(reach) >> Self::PAGE_BITS;
            for page in first..=address >> Self::PAGE_BITS {
                if let Some(bits) = pages.get_mut(page as usize / 32) {
                    *bits |= 1 << (page % 32);
                }
            }
        }
        Self { pages }
    }

    fn passes(&self, value: u32) -> bool {
        let page = value >> Self::PAGE_BITS;
        let is_near = || self.pages.get(page as usize / 32).is_some_and(|bits| bits >> (page % 32) & 1 != 0);
        value.is_multiple_of(4) && is_near()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAP: u32 = 0x0800_0000;
    const FIXED: u32 = 0x0040_0000;

    fn scan(pointers: &[(u32, u32)], depth: usize, reach: u32, goal: u32) -> Vec<String> {
        let (mut fixed, mut heap) = (vec![0; 0x100], vec![0; 0x8000]);
        for (address, value) in pointers {
            let (words, start) = if *address < HEAP { (&mut fixed, FIXED) } else { (&mut heap, HEAP) };
            words[(address - start) as usize / 4] = *value;
        }
        let memory = vec![(FIXED, &fixed[..]), (HEAP, &heap[..])];
        let range = FIXED..FIXED + 0x400;
        let found = Scan { memory, fixed: vec![range], reach, depth, limit: 100 }.run(goal, |_, _| true);
        assert!(!found.is_cut);
        found.paths.iter().map(Path::to_string).collect()
    }

    #[test]
    fn every_level_is_followed() {
        let pointers = [
            (FIXED + 0x10, HEAP + 0x100),
            (HEAP + 0x108, HEAP + 0x2000),
            (FIXED + 0x20, HEAP + 0x1F00),
            (HEAP + 0x2040, HEAP + 0x9000),
        ];
        let goal = HEAP + 0x9024;
        assert_eq!(scan(&pointers, 1, 0x400, goal), [""; 0]);
        assert_eq!(scan(&pointers, 2, 0x400, goal), ["[[00400020]+140]+24"]);
        assert_eq!(scan(&pointers, 3, 0x400, goal), ["[[00400020]+140]+24", "[[[00400010]+8]+40]+24"]);
        assert_eq!(scan(&pointers, 3, 0x100, goal), ["[[[00400010]+8]+40]+24"], "離れすぎているものは除く");
    }

    #[test]
    fn loops_and_odd_values_are_ignored() {
        let goal = HEAP + 0x500;
        let pointers = [
            (HEAP + 0x100, HEAP + 0x500),
            (HEAP + 0x200, HEAP + 0x100),
            (HEAP + 0x104, HEAP + 0x200),
            (FIXED, HEAP + 0x4FD),
            (FIXED + 4, HEAP + 0x504),
            (FIXED + 8, HEAP + 0x500),
        ];
        assert_eq!(scan(&pointers, 5, 0x100, goal), ["[00400008]+0"]);
    }

    #[test]
    fn searching_can_be_stopped() {
        let words = vec![HEAP; 0x20000];
        let scan =
            Scan { memory: vec![(HEAP, &words[..])], fixed: vec![], reach: 0x100, depth: 5, limit: 100 };
        let mut calls = 0;
        let found = scan.run(HEAP + 4, |_, _| {
            calls += 1;
            calls < 3
        });
        assert!(found.paths.is_empty() && calls <= 4, "{calls}");
    }

    #[test]
    fn too_many_pointers_are_cut() {
        let words = vec![HEAP + 0x4000; 0x1000];
        let (fixed, range) = ([HEAP + 8; 4], FIXED..FIXED + 0x10);
        let scan = Scan {
            memory: vec![(FIXED, &fixed[..]), (HEAP, &words[..])],
            fixed: vec![range],
            reach: 0x100,
            depth: 2,
            limit: 100,
        };
        let found = scan.run(HEAP + 0x4000, |_, _| true);
        let paths: Vec<String> = found.paths.iter().map(Path::to_string).collect();
        assert_eq!(paths, [0, 4, 8, 12].map(|at| format!("[[{:08X}]+0]+0", FIXED + at)));
        assert!(found.is_cut);
    }
}
