use alloc::vec::Vec;
use core::ops::Range;

use super::value::{Kind, Test};

pub trait World {
    type Store: Store;

    fn memory(&mut self, address: u32, size: usize) -> Option<&[u8]>;

    fn create(&mut self, slot: usize) -> Option<Self::Store>;

    fn open(&mut self, slot: usize) -> Option<Self::Store>;
}

pub trait Store {
    fn read_at(&self, offset: u32, buffer: &mut [u8]) -> Option<usize>;
    fn write_at(&self, offset: u32, content: &[u8]) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScanError {
    Store,
    Memory,
}

fn reserve<T>(list: &mut Vec<T>, count: usize) -> Result<(), ScanError> {
    list.try_reserve_exact(count).map_err(|_| ScanError::Memory)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit {
    pub address: u32,
    value: [u32; 2],
}

impl Hit {
    fn new(address: u32, value: u64) -> Self {
        Self { address, value: [value as u32, (value >> 32) as u32] }
    }

    pub fn value(&self) -> u64 {
        u64::from(self.value[1]) << 32 | u64::from(self.value[0])
    }
}

pub const LIMIT: usize = 10_000;

pub struct Results {
    pub kind: Kind,
    pub step: usize,
    pub count: usize,
    pub hits: Vec<Hit>,
    stored: Option<Stored>,
}

#[derive(Clone, Copy)]
struct Stored {
    slot: usize,
    length: u32,
    uniform: Option<u64>,
}

const PAGE: usize = 0x1000;
const TAIL: usize = 8;
type Bits = [u32; PAGE / 32];
const BUFFER: usize = 64 * 1024;

const ALL_HIT: u32 = 1;
const ALL_ZERO: u32 = 2;

pub struct Scan<S> {
    kind: Kind,
    step: usize,
    test: Test,
    input: Input<S>,
    output: Output<S>,
    pub done: u32,
    pub total: u32,
}

enum Input<S> {
    Memory(Vec<Range<u32>>),
    Hits(Vec<Hit>),
    File(Reader<S>, Option<u64>),
}

impl<S: Store> Scan<S> {
    pub fn first(
        kind: Kind,
        step: usize,
        test: Test,
        mut regions: Vec<Range<u32>>,
    ) -> Result<Self, ScanError> {
        let total = regions.iter().map(|region| region.end - region.start).sum();
        regions.reverse();
        let output = Output::new(kind, step, test, 0)?;
        Ok(Self { kind, step, test, input: Input::Memory(regions), output, done: 0, total })
    }

    pub fn next(
        previous: &Results,
        test: Test,
        world: &mut impl World<Store = S>,
    ) -> Result<Self, ScanError> {
        let Results { kind, step, .. } = *previous;
        let (input, slot, total, test) = if let Some(Stored { slot, length, uniform }) = previous.stored {
            let reader = Reader::new(world.open(slot).ok_or(ScanError::Store)?, length)?;
            let test = uniform.map_or(test, |old| test.with_old(kind, old));
            (Input::File(reader, uniform), 1 - slot, length, test)
        } else {
            let mut hits = Vec::new();
            reserve(&mut hits, previous.hits.len())?;
            hits.extend_from_slice(&previous.hits);
            (Input::Hits(hits), 0, 1, test)
        };
        let output = Output::new(kind, step, test, slot)?;
        Ok(Self { kind, step, test, input, output, done: 0, total })
    }

    pub fn advance(&mut self, world: &mut impl World<Store = S>) -> Result<bool, ScanError> {
        let mut bits: Bits = [0; PAGE / 32];
        match &mut self.input {
            Input::Memory(regions) => {
                let Some(region) = regions.last_mut() else { return Ok(true) };
                let address = region.start;
                region.start += PAGE as u32;
                if region.start >= region.end {
                    regions.pop();
                }
                self.done += PAGE as u32;
                if let Some(current) = page(world, address, self.kind) {
                    self.test.scan(self.kind, current, &[], self.step, &mut bits);
                    self.output.add(world, address, &bits)?;
                }
            }
            Input::Hits(hits) => {
                for hit in core::mem::take(hits) {
                    let Some(bytes) = world.memory(hit.address, self.kind.size()) else { continue };
                    let current = self.kind.load(bytes);
                    if self.test.matches(self.kind, current, hit.value()) {
                        self.output.results.hits.push(Hit::new(hit.address, current));
                        self.output.results.count += 1;
                    }
                }
                self.done = self.total;
                return Ok(true);
            }
            Input::File(reader, uniform) => {
                let Some(record) = reader.record(self.step, uniform.is_none())? else { return Ok(true) };
                self.done = record.end;
                if let Some(current) = page(world, record.address, self.kind) {
                    self.test.scan(self.kind, current, record.content, self.step, &mut bits);
                    for (hits, old) in bits.iter_mut().zip(record.bits) {
                        *hits &= old;
                    }
                    let address = record.address;
                    self.output.add(world, address, &bits)?;
                }
            }
        }
        Ok(false)
    }

    pub fn finish(self) -> Result<Results, ScanError> {
        self.output.finish()
    }
}

fn page(world: &mut impl World, address: u32, kind: Kind) -> Option<&[u8]> {
    let with_tail = PAGE + kind.size() - 1;
    let size = if world.memory(address, with_tail).is_some() { with_tail } else { PAGE };
    world.memory(address, size)
}

struct Output<S> {
    results: Results,
    writer: Option<Writer<S>>,
    slot: usize,
    uniform: Option<u64>,
}

impl<S: Store> Output<S> {
    fn new(kind: Kind, step: usize, test: Test, slot: usize) -> Result<Self, ScanError> {
        let mut hits = Vec::new();
        reserve(&mut hits, LIMIT)?;
        let results = Results { kind, step, count: 0, hits, stored: None };
        Ok(Self { results, writer: None, slot, uniform: test.only_value() })
    }

    fn add(&mut self, world: &mut impl World<Store = S>, address: u32, bits: &Bits) -> Result<(), ScanError> {
        let count: usize =
            bits.iter().filter(|word| **word != 0).map(|word| word.count_ones() as usize).sum();
        if count == 0 {
            return Ok(());
        }
        if self.writer.is_none() && self.results.count + count > LIMIT {
            self.move_to_file(world)?;
        }
        let Some(current) = page(world, address, self.results.kind) else { return Ok(()) };
        let Results { kind, step, hits, .. } = &mut self.results;
        for index in indices(bits).take(LIMIT - hits.len()) {
            let at = index * *step;
            hits.push(Hit::new(address + at as u32, kind.load(&current[at..])));
        }
        self.results.count += count;
        if let Some(writer) = &mut self.writer {
            writer.record(address, bits, self.results.step, self.uniform.is_none().then_some(current))?;
        }
        Ok(())
    }

    fn move_to_file(&mut self, world: &mut impl World<Store = S>) -> Result<(), ScanError> {
        let mut writer = Writer::new(world.create(self.slot).ok_or(ScanError::Store)?)?;
        let Results { kind, step, hits, .. } = &self.results;
        let page_of = |hit: &Hit| hit.address & !(PAGE as u32 - 1);
        for group in hits.chunk_by(|a, b| page_of(a) == page_of(b)) {
            let address = page_of(&group[0]);
            let mut bits: Bits = [0; PAGE / 32];
            for hit in group {
                let index = (hit.address - address) as usize / step;
                bits[index / 32] |= 1 << (index % 32);
            }
            if let Some(current) = page(world, address, *kind) {
                writer.record(address, &bits, *step, self.uniform.is_none().then_some(current))?;
            }
        }
        self.writer = Some(writer);
        Ok(())
    }

    fn finish(mut self) -> Result<Results, ScanError> {
        if let Some(mut writer) = self.writer {
            writer.flush()?;
            self.results.stored =
                Some(Stored { slot: self.slot, length: writer.length, uniform: self.uniform });
        }
        self.results.hits.shrink_to_fit();
        Ok(self.results)
    }
}

fn indices(bits: &Bits) -> impl Iterator<Item = usize> {
    bits.iter().enumerate().flat_map(|(word, bits)| {
        let mut rest = *bits;
        core::iter::from_fn(move || {
            let bit = rest.trailing_zeros();
            (rest != 0).then(|| {
                rest &= rest - 1;
                word * 32 + bit as usize
            })
        })
    })
}

fn bit_words(step: usize) -> usize {
    PAGE / step / 32
}

struct Writer<S> {
    store: S,
    buffer: Vec<u8>,
    length: u32,
}

impl<S: Store> Writer<S> {
    fn new(store: S) -> Result<Self, ScanError> {
        let mut buffer = Vec::new();
        reserve(&mut buffer, BUFFER)?;
        Ok(Self { store, buffer, length: 0 })
    }

    fn record(
        &mut self,
        address: u32,
        bits: &Bits,
        step: usize,
        content: Option<&[u8]>,
    ) -> Result<(), ScanError> {
        const LARGEST: usize = 4 + PAGE / 8 + PAGE + TAIL;
        if self.buffer.len() + LARGEST > BUFFER {
            self.flush()?;
        }
        let bits = &bits[..bit_words(step)];
        let is_all_hit = bits.iter().all(|word| *word == u32::MAX);
        let is_all_zero = content.is_some_and(|content| content.iter().all(|byte| *byte == 0));
        let marks = (u32::from(is_all_hit) * ALL_HIT) | (u32::from(is_all_zero) * ALL_ZERO);
        self.buffer.extend_from_slice(&(address | marks).to_le_bytes());
        if !is_all_hit {
            self.buffer.extend(bits.iter().flat_map(|word| word.to_le_bytes()));
        }
        if let Some(content) = content.filter(|_| !is_all_zero) {
            self.buffer.extend_from_slice(content);
            self.buffer.resize(self.buffer.len() + PAGE + TAIL - content.len(), 0);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), ScanError> {
        if !self.store.write_at(self.length, &self.buffer) {
            return Err(ScanError::Store);
        }
        self.length += self.buffer.len() as u32;
        self.buffer.clear();
        Ok(())
    }
}

struct Reader<S> {
    store: S,
    length: u32,
    buffer: Vec<u8>,
    at: usize,
    offset: u32,
}

struct Record<'a> {
    address: u32,
    bits: Bits,
    content: &'a [u8],
    end: u32,
}

static ZEROS: [u8; PAGE + TAIL] = [0; PAGE + TAIL];

impl<S: Store> Reader<S> {
    fn new(store: S, length: u32) -> Result<Self, ScanError> {
        let mut buffer = Vec::new();
        reserve(&mut buffer, BUFFER)?;
        Ok(Self { store, length, buffer, at: 0, offset: 0 })
    }

    fn record(&mut self, step: usize, has_content: bool) -> Result<Option<Record<'_>>, ScanError> {
        const LARGEST: usize = 4 + PAGE / 8 + PAGE + TAIL;
        if self.buffer.len() - self.at < LARGEST && self.offset < self.length {
            self.refill()?;
        }
        if self.at == self.buffer.len() {
            return Ok(None);
        }
        let header = u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| ScanError::Store)?);
        let mut bits: Bits = [0; PAGE / 32];
        if header & ALL_HIT != 0 {
            bits[..bit_words(step)].fill(u32::MAX);
        } else {
            let bytes = self.take(bit_words(step) * 4)?;
            for (word, bytes) in bits.iter_mut().zip(bytes.as_chunks().0) {
                *word = u32::from_le_bytes(*bytes);
            }
        }
        let size = if has_content && header & ALL_ZERO == 0 { PAGE + TAIL } else { 0 };
        let start = self.at;
        self.take(size)?;
        let content = if size > 0 { &self.buffer[start..start + size] } else { &ZEROS[..] };
        let end = self.offset - (self.buffer.len() - self.at) as u32;
        Ok(Some(Record { address: header & !(PAGE as u32 - 1), bits, content, end }))
    }

    fn take(&mut self, size: usize) -> Result<&[u8], ScanError> {
        let bytes = self.buffer.get(self.at..self.at + size).ok_or(ScanError::Store)?;
        self.at += size;
        Ok(bytes)
    }

    fn refill(&mut self) -> Result<(), ScanError> {
        self.buffer.drain(..self.at);
        self.at = 0;
        let kept = self.buffer.len();
        let size = (BUFFER - kept).min((self.length - self.offset) as usize);
        self.buffer.resize(kept + size, 0);
        let read = self.store.read_at(self.offset, &mut self.buffer[kept..]).ok_or(ScanError::Store)?;
        if read != size {
            return Err(ScanError::Store);
        }
        self.offset += size as u32;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::value::Comparison;
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    type Content = Rc<RefCell<Vec<u8>>>;

    impl Store for Content {
        fn read_at(&self, offset: u32, buffer: &mut [u8]) -> Option<usize> {
            let content = self.borrow();
            let rest = content.get(offset as usize..)?;
            let count = rest.len().min(buffer.len());
            buffer[..count].copy_from_slice(&rest[..count]);
            Some(count)
        }

        fn write_at(&self, offset: u32, bytes: &[u8]) -> bool {
            let mut content = self.borrow_mut();
            assert_eq!(content.len(), offset as usize, "続けて書く");
            content.extend_from_slice(bytes);
            content.len() < 40 << 20
        }
    }

    struct Game {
        memory: BTreeMap<u32, Vec<u8>>,
        files: [Content; 2],
    }

    impl World for Game {
        type Store = Content;

        fn memory(&mut self, address: u32, size: usize) -> Option<&[u8]> {
            let (start, bytes) = self.memory.range(..=address).next_back()?;
            bytes.get((address - start) as usize..)?.get(..size)
        }

        fn create(&mut self, slot: usize) -> Option<Content> {
            self.files[slot] = Content::default();
            Some(self.files[slot].clone())
        }

        fn open(&mut self, slot: usize) -> Option<Content> {
            Some(self.files[slot].clone()).filter(|content| !content.borrow().is_empty())
        }
    }

    const REGIONS: [(u32, usize); 2] = [(0x0800_0000, 5 * PAGE), (0x1400_0000, 7 * PAGE)];

    fn game() -> Game {
        let mut random = Random(7);
        let memory = REGIONS.map(|(address, size)| {
            let is_empty_page = |at: usize| at / PAGE % 3 == 1;
            let bytes = (0..size).map(|at| if is_empty_page(at) { 0 } else { random.byte() }).collect();
            (address, bytes)
        });
        Game { memory: memory.into(), files: Default::default() }
    }

    struct Random(u32);

    impl Random {
        fn byte(&mut self) -> u8 {
            self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12345);
            if self.0 >> 28 > 9 { (self.0 >> 16) as u8 & 3 } else { 0 }
        }
    }

    impl Game {
        fn play(&mut self, seed: u32) {
            let mut random = Random(seed);
            for bytes in self.memory.values_mut() {
                for byte in bytes.iter_mut().step_by(7) {
                    *byte = byte.wrapping_add(random.byte());
                }
            }
        }

        fn run(&mut self, mut scan: Scan<Content>) -> Results {
            while !scan.advance(self).unwrap() {}
            assert_eq!(scan.done, scan.total);
            scan.finish().unwrap()
        }

        fn first(&mut self, kind: Kind, step: usize, test: Test) -> Results {
            let regions = REGIONS.map(|(start, size)| start..start + size as u32).to_vec();
            self.run(Scan::first(kind, step, test, regions).unwrap())
        }

        fn next(&mut self, previous: &Results, test: Test) -> Results {
            let scan = Scan::next(previous, test, self).unwrap();
            self.run(scan)
        }

        fn naive(
            &self,
            kind: Kind,
            step: usize,
            test: Test,
            old: Option<&BTreeMap<u32, u64>>,
        ) -> BTreeMap<u32, u64> {
            let mut found = BTreeMap::new();
            for (start, bytes) in &self.memory {
                for at in (0..=bytes.len() - kind.size()).step_by(step) {
                    let (address, current) = (start + at as u32, kind.load(&bytes[at..]));
                    let before = old.map_or(Some(0), |old| old.get(&address).copied());
                    if before.is_some_and(|before| test.matches(kind, current, before)) {
                        found.insert(address, current);
                    }
                }
            }
            found
        }
    }

    fn assert_same(results: &Results, expected: &BTreeMap<u32, u64>) {
        assert_eq!(results.count, expected.len());
        let hits: Vec<(u32, u64)> = results.hits.iter().map(|hit| (hit.address, hit.value())).collect();
        assert_eq!(hits, expected.iter().take(LIMIT).map(|(a, b)| (*a, *b)).collect::<Vec<_>>());
        assert_eq!(results.stored.is_some(), expected.len() > LIMIT);
    }

    #[test]
    fn narrowing_down_agrees_with_a_simple_search() {
        use Comparison::*;
        let value = |kind, comparison, number| Test::value(kind, comparison, number, 0.0);
        for (kind, step) in
            [(Kind::U8, 1), (Kind::U16, 2), (Kind::U32, 4), (Kind::U32, 1), (Kind::U64, 4), (Kind::F32, 4)]
        {
            let firsts = [Test::Any, value(kind, Equal, 0), value(kind, NotEqual, 0), value(kind, Equal, 2)];
            for first in firsts {
                let mut game = game();
                let mut expected = game.naive(kind, step, first, None);
                let mut results = game.first(kind, step, first);
                assert_same(&results, &expected);
                let nexts = [
                    Test::previous(Equal),
                    Test::previous(NotEqual),
                    Test::previous(GreaterOrEqual),
                    Test::Difference(1),
                    value(kind, Less, 3),
                ];
                for (round, next) in nexts.into_iter().enumerate() {
                    game.play(round as u32 + 1);
                    let other = game.next(&results, Test::previous(Greater));
                    assert_same(&other, &game.naive(kind, step, Test::previous(Greater), Some(&expected)));
                    results = game.next(&results, next);
                    expected = game.naive(kind, step, next, Some(&expected));
                    assert_same(&results, &expected);
                    if round == 0 && expected.is_empty() {
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn empty_pages_take_little_space() {
        let mut game = game();
        game.memory.values_mut().for_each(|bytes| bytes.fill(0));
        let results = game.first(Kind::U8, 1, Test::Any);
        assert_eq!((results.count, game.files[0].borrow().len()), (12 * PAGE, 12 * 4));
    }

    #[test]
    fn memory_that_disappears_is_dropped() {
        let mut game = game();
        let many = game.first(Kind::U8, 1, Test::Any);
        let few = game.first(Kind::U32, 4, Test::value(Kind::U32, Comparison::Equal, 0x0100_0000, 0.0));
        assert!(many.stored.is_some() && few.stored.is_none());
        game.memory.remove(&0x0800_0000);
        for results in [many, few] {
            let next = game.next(&results, Test::previous(Comparison::Equal));
            assert!(next.count > 0 && next.hits.iter().all(|hit| hit.address >= 0x1400_0000));
        }
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let mut game = game();
        let results = game.first(Kind::U8, 1, Test::Any);
        game.files[0].borrow_mut().truncate(5000);
        let mut scan = Scan::next(&results, Test::Any, &mut game).unwrap();
        let outcome = loop {
            match scan.advance(&mut game) {
                Ok(true) => break Ok(()),
                Ok(false) => {}
                Err(error) => break Err(error),
            }
        };
        assert_eq!(outcome, Err(ScanError::Store));
        game.files[0].borrow_mut().clear();
        assert!(Scan::next(&results, Test::Any, &mut game).is_err());
    }
}
