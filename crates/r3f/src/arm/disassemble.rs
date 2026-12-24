use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::Target;

const CONDITIONS: [&str; 16] =
    ["eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "", ""];
const REGISTERS: [&str; 16] =
    ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc"];
const SHIFTS: [&str; 4] = ["lsl", "lsr", "asr", "ror"];
const SP: u32 = 13;
const PC: u32 = 15;

pub(crate) fn disassemble(word: u32, address: u32) -> String {
    let instruction = Instruction { word, address };
    let text = if instruction.bits(31, 28) == 0xF { instruction.unconditional() } else { instruction.any() };
    text.unwrap_or_else(|| format!(".word 0x{word:08X}"))
}

#[derive(Clone, Copy)]
struct Instruction {
    word: u32,
    address: u32,
}

impl Instruction {
    fn bits(self, high: u32, low: u32) -> u32 {
        self.word >> low & ((1 << (high - low + 1)) - 1)
    }

    fn is_set(self, bit: u32) -> bool {
        self.word >> bit & 1 != 0
    }

    fn register(self, low: u32) -> &'static str {
        REGISTERS[self.bits(low + 3, low) as usize]
    }

    fn condition(self) -> &'static str {
        CONDITIONS[self.bits(31, 28) as usize]
    }

    fn line(self, name: &str, operands: &str) -> Option<String> {
        Some(format!("{name}{} {operands}", self.condition()))
    }

    fn target(self) -> Option<String> {
        Target::of(self.word, self.address).map(|target| format!("0x{:08X}", target.address()))
    }

    fn any(self) -> Option<String> {
        let is_miscellaneous = self.bits(24, 23) == 0b10 && !self.is_set(20);
        match self.bits(27, 25) {
            0b000 if self.is_set(7) && self.is_set(4) => match self.bits(6, 5) {
                0 if self.is_set(24) => self.exclusive(),
                0 => self.multiply(),
                _ => self.load_store_small(),
            },
            0b000 if is_miscellaneous => self.miscellaneous(),
            0b001 if is_miscellaneous => self.status_immediate(),
            0b000 | 0b001 => self.data_processing(),
            0b011 if self.is_set(4) => self.media(),
            0b010 | 0b011 => self.load_store(),
            0b100 => self.load_store_many(),
            0b101 => self.line(if self.is_set(24) { "bl" } else { "b" }, &self.target()?),
            _ if self.bits(27, 24) == 0xF => self.line("svc", &immediate(self.bits(23, 0))),
            _ if self.bits(11, 9) == 0b101 => self.floating_point(),
            _ => self.coprocessor(""),
        }
    }

    fn data_processing(self) -> Option<String> {
        const NAMES: [&str; 16] = [
            "and", "eor", "sub", "rsb", "add", "adc", "sbc", "rsc", "tst", "teq", "cmp", "cmn", "orr", "mov",
            "bic", "mvn",
        ];
        let opcode = self.bits(24, 21);
        let name = NAMES[opcode as usize];
        let sets_flags = if self.is_set(20) { "s" } else { "" };
        let (first, destination) = (self.register(16), self.register(12));
        let is_immediate = self.is_set(25);

        match opcode {
            0b1000..=0b1011 if self.bits(15, 12) != 0 => return None,
            0b1101 | 0b1111 if self.bits(19, 16) != 0 => return None,
            _ => {}
        }
        if let (Some(Target::Address(_)), "") = (Target::of(self.word, self.address), sets_flags) {
            return self.line("adr", &format!("{destination}, {}", self.target()?));
        }
        let operand = if is_immediate {
            immediate(self.bits(7, 0).rotate_right(self.bits(11, 8) * 2))
        } else {
            self.shifted_register()?
        };
        match opcode {
            0b1000..=0b1011 => self.line(name, &format!("{first}, {operand}")),
            0b1101 if !is_immediate => match operand.split_once(", ") {
                Some((register, "rrx")) => {
                    self.line(&format!("rrx{sets_flags}"), &format!("{destination}, {register}"))
                }
                Some((register, shift)) => {
                    let (shift, amount) = shift.split_once(' ')?;
                    let operands = format!("{destination}, {register}, {amount}");
                    self.line(&format!("{shift}{sets_flags}"), &operands)
                }
                None => self.line(&format!("mov{sets_flags}"), &format!("{destination}, {operand}")),
            },
            0b1101 | 0b1111 => {
                self.line(&format!("{name}{sets_flags}"), &format!("{destination}, {operand}"))
            }
            _ => self.line(&format!("{name}{sets_flags}"), &format!("{destination}, {first}, {operand}")),
        }
    }

    fn shifted_register(self) -> Option<String> {
        let register = self.register(0);
        let shift = SHIFTS[self.bits(6, 5) as usize];
        if self.is_set(4) {
            return Some(format!("{register}, {shift} {}", self.register(8)));
        }
        Some(match (shift, self.bits(11, 7)) {
            ("lsl", 0) => register.into(),
            ("ror", 0) => format!("{register}, rrx"),
            (_, 0) => format!("{register}, {shift} #32"),
            (_, amount) => format!("{register}, {shift} #{amount}"),
        })
    }

    fn multiply(self) -> Option<String> {
        let sets_flags = if self.is_set(20) { "s" } else { "" };
        let [high, low, left, right] = [16, 12, 0, 8].map(|at| self.register(at));
        let long = |name: &str| {
            self.line(&format!("{name}{sets_flags}"), &format!("{low}, {high}, {left}, {right}"))
        };
        match self.bits(23, 21) {
            0b000 if self.bits(15, 12) == 0 => {
                self.line(&format!("mul{sets_flags}"), &format!("{high}, {left}, {right}"))
            }
            0b001 => self.line(&format!("mla{sets_flags}"), &format!("{high}, {left}, {right}, {low}")),
            0b010 if !self.is_set(20) => long("umaal"),
            0b100 => long("umull"),
            0b101 => long("umlal"),
            0b110 => long("smull"),
            0b111 => long("smlal"),
            _ => None,
        }
    }

    fn miscellaneous(self) -> Option<String> {
        let operation = self.bits(22, 21);
        let half = |bit| if self.is_set(bit) { "t" } else { "b" };
        let [high, low, left, right] = [16, 12, 0, 8].map(|at| self.register(at));
        if self.is_set(7) && !self.is_set(4) {
            let (x, y) = (half(5), half(6));
            return match operation {
                0b00 => self.line(&format!("smla{x}{y}"), &format!("{high}, {left}, {right}, {low}")),
                0b01 if !self.is_set(5) => {
                    self.line(&format!("smlaw{y}"), &format!("{high}, {left}, {right}, {low}"))
                }
                0b01 if self.bits(15, 12) == 0 => {
                    self.line(&format!("smulw{y}"), &format!("{high}, {left}, {right}"))
                }
                0b10 => self.line(&format!("smlal{x}{y}"), &format!("{low}, {high}, {left}, {right}")),
                0b11 if self.bits(15, 12) == 0 => {
                    self.line(&format!("smul{x}{y}"), &format!("{high}, {left}, {right}"))
                }
                _ => None,
            };
        }
        let is_exchange = self.bits(19, 8) == 0xFFF && operation == 0b01;
        match self.bits(7, 4) {
            0b0000 if !self.is_set(21) && self.word & 0x000F_0FFF == 0x000F_0000 => {
                let status = if self.is_set(22) { "spsr" } else { "apsr" };
                self.line("mrs", &format!("{low}, {status}"))
            }
            0b0000 if self.is_set(21) && self.bits(15, 8) == 0xF0 => {
                self.line("msr", &format!("{}, {left}", self.status_fields()?))
            }
            0b0001 if is_exchange => self.line("bx", left),
            0b0001 if operation == 0b11 && self.bits(19, 16) == 0xF && self.bits(11, 8) == 0xF => {
                self.line("clz", &format!("{low}, {left}"))
            }
            0b0010 if is_exchange => self.line("bxj", left),
            0b0011 if is_exchange => self.line("blx", left),
            0b0101 if self.bits(11, 8) == 0 => {
                let name = ["qadd", "qsub", "qdadd", "qdsub"][operation as usize];
                self.line(name, &format!("{low}, {left}, {high}"))
            }
            0b0111 if operation == 0b01 && self.bits(31, 28) == 0xE => {
                Some(format!("bkpt {}", immediate(self.bits(19, 8) << 4 | self.bits(3, 0))))
            }
            _ => None,
        }
    }

    fn status_fields(self) -> Option<String> {
        let mask = self.bits(19, 16);
        let status = if self.is_set(22) { "spsr" } else { "cpsr" };
        match (status, mask) {
            (_, 0) => None,
            ("cpsr", 0b1000) => Some("apsr_nzcvq".into()),
            ("cpsr", 0b0100) => Some("apsr_g".into()),
            ("cpsr", 0b1100) => Some("apsr_nzcvqg".into()),
            _ => {
                let letters = ["f", "s", "x", "c"].into_iter().zip([8, 4, 2, 1]);
                let fields: String =
                    letters.filter(|(_, bit)| mask & bit != 0).map(|(letter, _)| letter).collect();
                Some(format!("{status}_{fields}"))
            }
        }
    }

    fn status_immediate(self) -> Option<String> {
        const HINTS: [&str; 5] = ["nop", "yield", "wfe", "wfi", "sev"];
        if !self.is_set(21) || self.bits(15, 12) != 0xF {
            return None;
        }
        if self.bits(22, 16) == 0b010_0000 {
            let hint = HINTS.get(self.bits(7, 0) as usize).filter(|_| self.bits(11, 8) == 0)?;
            return Some(format!("{hint}{}", self.condition()));
        }
        let value = self.bits(7, 0).rotate_right(self.bits(11, 8) * 2);
        self.line("msr", &format!("{}, {}", self.status_fields()?, immediate(value)))
    }

    fn place(self, offset: &str) -> String {
        let base = self.register(16);
        let (is_before, writes_back) = (self.is_set(24), self.is_set(21));
        match (is_before, writes_back) {
            (true, _) if offset.is_empty() => format!("[{base}]{}", if writes_back { "!" } else { "" }),
            (true, true) => format!("[{base}, {offset}]!"),
            (true, false) => format!("[{base}, {offset}]"),
            (false, _) if offset.is_empty() => format!("[{base}], #0"),
            (false, _) => format!("[{base}], {offset}"),
        }
    }

    fn signed_offset(self, value: u32) -> String {
        match (self.is_set(23), value) {
            (true, 0) => String::new(),
            (true, _) => immediate(value),
            (false, 0) => "#-0".into(),
            (false, _) => immediate(value).replace('#', "#-"),
        }
    }

    fn signed_register(self, register: &str) -> String {
        format!("{}{register}", if self.is_set(23) { "" } else { "-" })
    }

    fn load_store(self) -> Option<String> {
        let (is_load, is_byte) = (self.is_set(20), self.is_set(22));
        let value = self.register(12);
        let is_translated = !self.is_set(24) && self.is_set(21);
        let offset = if !self.is_set(25) {
            let only_one = match self.word & 0x0FFF_0FFF {
                0x052D_0004 => Some("push"),
                0x049D_0004 => Some("pop"),
                _ => None,
            };
            if let Some(name) = only_one {
                return self.line(name, &format!("{{{value}}}"));
            }
            self.signed_offset(self.bits(11, 0))
        } else {
            self.signed_register(&self.shifted_register()?)
        };
        let name = format!(
            "{}{}{}",
            if is_load { "ldr" } else { "str" },
            if is_byte { "b" } else { "" },
            if is_translated { "t" } else { "" },
        );
        self.line(&name, &format!("{value}, {}", self.place(&offset)))
    }

    fn load_store_small(self) -> Option<String> {
        let name = match (self.is_set(20), self.bits(6, 5)) {
            (true, 0b01) => "ldrh",
            (true, 0b10) => "ldrsb",
            (true, 0b11) => "ldrsh",
            (false, 0b01) => "strh",
            (false, 0b10) => "ldrd",
            _ => "strd",
        };
        let is_translated = !self.is_set(24) && self.is_set(21);
        if is_translated {
            return None;
        }
        let offset = if self.is_set(22) {
            self.signed_offset(self.bits(11, 8) << 4 | self.bits(3, 0))
        } else if self.bits(11, 8) == 0 {
            self.signed_register(self.register(0))
        } else {
            return None;
        };
        let mut value = String::from(self.register(12));
        if name.ends_with('d') {
            let next = self.pair(12)?;
            value = format!("{value}, {next}");
        }
        self.line(name, &format!("{value}, {}", self.place(&offset)))
    }

    fn pair(self, low: u32) -> Option<&'static str> {
        let index = self.bits(low + 3, low);
        (index.is_multiple_of(2) && index < 14).then(|| REGISTERS[index as usize + 1])
    }

    fn exclusive(self) -> Option<String> {
        let (result, value, base) = (self.register(12), self.register(0), self.register(16));
        let operation = self.bits(23, 20);
        if matches!(operation, 0b0000 | 0b0100) && self.bits(11, 8) == 0 {
            let name = if operation == 0 { "swp" } else { "swpb" };
            return self.line(name, &format!("{result}, {value}, [{base}]"));
        }
        if self.bits(11, 8) != 0xF {
            return None;
        }
        let size = ["", "d", "b", "h"][self.bits(22, 21) as usize];
        match (operation, self.is_set(20)) {
            (0b1000.., true) if self.bits(3, 0) == 0xF => {
                let pair = if size == "d" { format!(", {}", self.pair(12)?) } else { String::new() };
                self.line(&format!("ldrex{size}"), &format!("{result}{pair}, [{base}]"))
            }
            (0b1000.., false) => {
                let pair = if size == "d" { format!(", {}", self.pair(0)?) } else { String::new() };
                self.line(&format!("strex{size}"), &format!("{result}, {value}{pair}, [{base}]"))
            }
            _ => None,
        }
    }

    fn load_store_many(self) -> Option<String> {
        let list = self.bits(15, 0);
        if list == 0 {
            return None;
        }
        let is_load = self.is_set(20);
        let user_registers = if self.is_set(22) { " ^" } else { "" };
        let list = register_list((0..16).filter(|index| list >> index & 1 != 0));
        let is_stack = self.bits(19, 16) == SP && self.is_set(21) && user_registers.is_empty();
        match (is_load, self.bits(24, 23)) {
            (true, 0b01) if is_stack => return self.line("pop", &list),
            (false, 0b10) if is_stack => return self.line("push", &list),
            _ => {}
        }
        let name = if is_load { "ldm" } else { "stm" };
        let order = ["da", "", "db", "ib"][self.bits(24, 23) as usize];
        let writes_back = if self.is_set(21) { "!" } else { "" };
        let operands = format!("{}{writes_back}, {list}{user_registers}", self.register(16));
        self.line(&format!("{name}{order}"), &operands)
    }

    fn media(self) -> Option<String> {
        let [first, destination, last, _] = [16, 12, 0, 8].map(|at| self.register(at));
        let kind = self.bits(7, 5);
        let has_first = self.bits(19, 16) != PC;
        let three = format!("{destination}, {first}, {last}");
        match self.bits(24, 20) {
            operation @ 0b00000..=0b00111 => {
                let prefix = ["", "s", "q", "sh", "", "u", "uq", "uh"][operation as usize & 7];
                let name = ["add16", "asx", "sax", "sub16", "add8", "", "", "sub8"][kind as usize];
                if prefix.is_empty() || name.is_empty() || self.bits(11, 8) != 0xF {
                    return None;
                }
                self.line(&format!("{prefix}{name}"), &three)
            }
            0b01000 if kind & 1 == 0 => {
                let amount = self.bits(11, 7);
                match (self.is_set(6), amount) {
                    (false, 0) => self.line("pkhbt", &three),
                    (false, _) => self.line("pkhbt", &format!("{three}, lsl #{amount}")),
                    (true, 0) => self.line("pkhtb", &format!("{three}, asr #32")),
                    (true, _) => self.line("pkhtb", &format!("{three}, asr #{amount}")),
                }
            }
            0b01000 if kind == 0b101 && self.bits(11, 8) == 0xF => self.line("sel", &three),
            operation @ (0b01010 | 0b01011 | 0b01110 | 0b01111) if kind & 1 == 0 => {
                let is_unsigned = operation & 0b00100 != 0;
                let limit = self.bits(20, 16) + u32::from(!is_unsigned);
                let shift = match (self.is_set(6), self.bits(11, 7)) {
                    (false, 0) => String::new(),
                    (false, amount) => format!(", lsl #{amount}"),
                    (true, 0) => ", asr #32".into(),
                    (true, amount) => format!(", asr #{amount}"),
                };
                let name = if is_unsigned { "usat" } else { "ssat" };
                self.line(name, &format!("{destination}, #{limit}, {last}{shift}"))
            }
            operation @ (0b01010 | 0b01110) if kind == 0b001 && self.bits(11, 8) == 0xF => {
                let is_unsigned = operation & 0b00100 != 0;
                let limit = self.bits(19, 16) + u32::from(!is_unsigned);
                let name = if is_unsigned { "usat16" } else { "ssat16" };
                self.line(name, &format!("{destination}, #{limit}, {last}"))
            }
            operation @ 0b01000..=0b01111 if kind == 0b011 && self.bits(9, 8) == 0 => {
                let size = ["b16", "", "b", "h"][operation as usize & 3];
                let sign = if operation & 0b00100 != 0 { "u" } else { "s" };
                let rotation = match self.bits(11, 10) * 8 {
                    0 => String::new(),
                    amount => format!(", ror #{amount}"),
                };
                if size.is_empty() {
                    None
                } else if has_first {
                    self.line(&format!("{sign}xta{size}"), &format!("{three}{rotation}"))
                } else {
                    self.line(&format!("{sign}xt{size}"), &format!("{destination}, {last}{rotation}"))
                }
            }
            operation @ (0b01011 | 0b01111) if !has_first && self.bits(11, 8) == 0xF => {
                let name = match (operation, kind) {
                    (0b01011, 0b001) => "rev",
                    (0b01011, 0b101) => "rev16",
                    (0b01111, 0b101) => "revsh",
                    _ => return None,
                };
                self.line(name, &format!("{destination}, {last}"))
            }
            operation @ (0b10000 | 0b10100 | 0b10101 | 0b11000) => self.media_multiply(operation, kind),
            0b11111 if kind == 0b111 && self.bits(31, 28) == 0xE => {
                Some(format!("udf {}", immediate(self.bits(19, 8) << 4 | self.bits(3, 0))))
            }
            _ => None,
        }
    }

    fn media_multiply(self, operation: u32, kind: u32) -> Option<String> {
        let [destination, added, left, right] = [16, 12, 0, 8].map(|at| self.register(at));
        let adds = self.bits(15, 12) != PC;
        let suffix = if self.is_set(5) { "x" } else { "" };
        let (name, without) = match (operation, kind >> 1) {
            (0b10000, 0b00) => (format!("smlad{suffix}"), format!("smuad{suffix}")),
            (0b10000, 0b01) => (format!("smlsd{suffix}"), format!("smusd{suffix}")),
            (0b10100, 0b00 | 0b01) => {
                let name = if kind >> 1 == 0 { "smlald" } else { "smlsld" };
                return self
                    .line(&format!("{name}{suffix}"), &format!("{added}, {destination}, {left}, {right}"));
            }
            (0b10101, 0b00) => {
                let suffix = if self.is_set(5) { "r" } else { "" };
                (format!("smmla{suffix}"), format!("smmul{suffix}"))
            }
            (0b10101, 0b11) => {
                let suffix = if self.is_set(5) { "r" } else { "" };
                return self
                    .line(&format!("smmls{suffix}"), &format!("{destination}, {left}, {right}, {added}"));
            }
            (0b11000, _) if kind == 0 => ("usada8".into(), "usad8".into()),
            _ => return None,
        };
        if adds {
            self.line(&name, &format!("{destination}, {left}, {right}, {added}"))
        } else {
            self.line(&without, &format!("{destination}, {left}, {right}"))
        }
    }

    fn float_register(self, low: u32, extra: u32, is_double: bool) -> Option<String> {
        let (index, extra) = (self.bits(low + 3, low), self.bits(extra, extra));
        match (is_double, extra) {
            (true, 0) => Some(format!("d{index}")),
            (true, _) => None,
            (false, _) => Some(format!("s{}", index << 1 | extra)),
        }
    }

    fn floating_point(self) -> Option<String> {
        let is_double = self.is_set(8);
        if self.bits(27, 25) == 0b110 {
            return if self.bits(24, 21) == 0b0010 {
                self.float_pair(is_double)
            } else {
                self.float_load_store(is_double)
            };
        }
        if self.is_set(4) { self.float_transfer(is_double) } else { self.float_arithmetic(is_double) }
    }

    fn float_load_store(self, is_double: bool) -> Option<String> {
        let is_load = self.is_set(20);
        let first = self.float_register(12, 22, is_double)?;
        let count = self.bits(7, 0);
        if self.is_set(24) && !self.is_set(21) {
            let name = if is_load { "vldr" } else { "vstr" };
            return self.line(name, &format!("{first}, {}", self.place(&self.signed_offset(count * 4))));
        }
        let start: u32 = first[1..].parse().ok()?;
        let (letter, registers) = if is_double { ('d', count / 2) } else { ('s', count) };
        let is_valid = registers > 0 && start + registers <= if is_double { 16 } else { 32 };
        if !is_valid || (is_double && !count.is_multiple_of(2)) {
            return None;
        }
        let list = match registers {
            1 => format!("{{{letter}{start}}}"),
            _ => format!("{{{letter}{start}-{letter}{}}}", start + registers - 1),
        };
        let is_stack = self.bits(19, 16) == SP && self.is_set(21);
        let (name, order) = match (self.bits(24, 23), self.is_set(21)) {
            (0b01, _) if is_stack && is_load => return self.line("vpop", &list),
            (0b10, true) if is_stack && !is_load => return self.line("vpush", &list),
            (0b01, _) => (if is_load { "vldm" } else { "vstm" }, "ia"),
            (0b10, true) => (if is_load { "vldm" } else { "vstm" }, "db"),
            _ => return None,
        };
        let writes_back = if self.is_set(21) { "!" } else { "" };
        self.line(&format!("{name}{order}"), &format!("{}{writes_back}, {list}", self.register(16)))
    }

    fn float_pair(self, is_double: bool) -> Option<String> {
        if !self.is_set(22) || self.bits(7, 6) != 0 || !self.is_set(4) {
            return None;
        }
        let [low, high] = [12, 16].map(|at| self.register(at));
        let float = if is_double {
            self.float_register(0, 5, true)?
        } else {
            let first = self.bits(3, 0) << 1 | self.bits(5, 5);
            if first == 31 {
                return None;
            }
            format!("s{first}, s{}", first + 1)
        };
        if self.is_set(20) {
            self.line("vmov", &format!("{low}, {high}, {float}"))
        } else {
            self.line("vmov", &format!("{float}, {low}, {high}"))
        }
    }

    fn float_transfer(self, is_double: bool) -> Option<String> {
        let register = self.register(12);
        let is_from_float = self.is_set(20);
        if is_double {
            if self.bits(23, 22) != 0 || self.bits(6, 0) != 0b001_0000 {
                return None;
            }
            let float = format!("{}[{}]", self.float_register(16, 7, true)?, self.bits(21, 21));
            return if is_from_float {
                self.line("vmov", &format!("{register}, {float}")).map(|line| line.replacen(' ', ".32 ", 1))
            } else {
                self.line("vmov", &format!("{float}, {register}")).map(|line| line.replacen(' ', ".32 ", 1))
            };
        }
        if self.bits(6, 0) != 0b001_0000 {
            return None;
        }
        match self.bits(23, 21) {
            0b000 => {
                let float = self.float_register(16, 7, false)?;
                if is_from_float {
                    self.line("vmov", &format!("{register}, {float}"))
                } else {
                    self.line("vmov", &format!("{float}, {register}"))
                }
            }
            0b111 if !self.is_set(7) => {
                let status = match self.bits(19, 16) {
                    0 => "fpsid",
                    1 => "fpscr",
                    8 => "fpexc",
                    _ => return None,
                };
                match (is_from_float, register, status) {
                    (true, "pc", "fpscr") => self.line("vmrs", "APSR_nzcv, fpscr"),
                    (true, ..) => self.line("vmrs", &format!("{register}, {status}")),
                    (false, ..) => self.line("vmsr", &format!("{status}, {register}")),
                }
            }
            _ => None,
        }
    }

    fn float_arithmetic(self, is_double: bool) -> Option<String> {
        let kind = if is_double { "f64" } else { "f32" };
        let is_second = self.is_set(6);
        let choose = |first, second| Some(if is_second { second } else { first });
        let line = |name: &str, kind: &str, operands: &str| {
            Some(format!("{name}{}.{kind} {operands}", self.condition()))
        };
        let destination = || self.float_register(12, 22, is_double);
        let source = || self.float_register(0, 5, is_double);
        let name = match (self.is_set(23), self.bits(21, 20)) {
            (false, 0b00) => choose("vmla", "vmls"),
            (false, 0b01) => choose("vnmls", "vnmla"),
            (false, 0b10) => choose("vmul", "vnmul"),
            (false, _) => choose("vadd", "vsub"),
            (true, 0b00) if !is_second => Some("vdiv"),
            (true, 0b11) => None,
            _ => return None,
        };
        if let Some(name) = name {
            let first = self.float_register(16, 7, is_double)?;
            return line(name, kind, &format!("{}, {first}, {}", destination()?, source()?));
        }
        if !is_second {
            return None;
        }
        let is_set = self.is_set(7);
        match self.bits(19, 16) {
            0b0000 => line(
                if is_set { "vabs" } else { "vmov" },
                kind,
                &format!("{}, {}", destination()?, source()?),
            ),
            0b0001 => line(
                if is_set { "vsqrt" } else { "vneg" },
                kind,
                &format!("{}, {}", destination()?, source()?),
            ),
            0b0100 => line(
                if is_set { "vcmpe" } else { "vcmp" },
                kind,
                &format!("{}, {}", destination()?, source()?),
            ),
            0b0101 if self.word & 0x2F == 0 => {
                line(if is_set { "vcmpe" } else { "vcmp" }, kind, &format!("{}, #0", destination()?))
            }
            0b0111 if is_set => {
                let other = if is_double { "f32" } else { "f64" };
                let operands = format!("{}, {}", self.float_register(12, 22, !is_double)?, source()?);
                line("vcvt", &format!("{other}.{kind}"), &operands)
            }
            0b1000 => {
                let from = if is_set { "s32" } else { "u32" };
                let operands = format!("{}, {}", destination()?, self.float_register(0, 5, false)?);
                line("vcvt", &format!("{kind}.{from}"), &operands)
            }
            direction @ (0b1100 | 0b1101) => {
                let to = if direction & 1 != 0 { "s32" } else { "u32" };
                let operands = format!("{}, {}", self.float_register(12, 22, false)?, source()?);
                line(if is_set { "vcvt" } else { "vcvtr" }, &format!("{to}.{kind}"), &operands)
            }
            _ => None,
        }
    }

    fn coprocessor(self, suffix: &str) -> Option<String> {
        let number = self.bits(11, 8);
        if number == 10 || number == 11 {
            return None;
        }
        let [register, second] = [12, 16].map(|at| self.register(at));
        let [first_code, second_code] = [self.bits(15, 12), self.bits(19, 16)];
        let last_code = self.bits(3, 0);
        if self.bits(27, 25) == 0b111 {
            let extra = self.bits(7, 5);
            return if self.is_set(4) {
                let name = if self.is_set(20) { "mrc" } else { "mcr" };
                let register = if register == "pc" && self.is_set(20) { "apsr_nzcv" } else { register };
                let operation = self.bits(23, 21);
                let operands =
                    format!("p{number}, #{operation}, {register}, c{second_code}, c{last_code}, #{extra}");
                self.line(&format!("{name}{suffix}"), &operands)
            } else {
                let operation = self.bits(23, 20);
                let operands =
                    format!("p{number}, #{operation}, c{first_code}, c{second_code}, c{last_code}, #{extra}");
                self.line(&format!("cdp{suffix}"), &operands)
            };
        }
        if self.bits(24, 21) == 0b0010 {
            let name = if self.is_set(20) { "mrrc" } else { "mcrr" };
            let operation = self.bits(7, 4);
            let operands = format!("p{number}, #{operation}, {register}, {second}, c{last_code}");
            return self.line(&format!("{name}{suffix}"), &operands);
        }
        let name = if self.is_set(20) { "ldc" } else { "stc" };
        let long = if self.is_set(22) { "l" } else { "" };
        let place = match (self.is_set(24), self.is_set(21)) {
            (false, false) if self.is_set(23) => format!("[{second}], {{{}}}", self.bits(7, 0)),
            (false, false) => return None,
            _ => self.place(&self.signed_offset(self.bits(7, 0) * 4)),
        };
        self.line(&format!("{name}{suffix}{long}"), &format!("p{number}, c{first_code}, {place}"))
    }

    fn unconditional(self) -> Option<String> {
        match self.bits(27, 25) {
            0b101 => Some(format!("blx {}", self.target()?)),
            0b110 | 0b111 if self.bits(27, 24) != 0xF => self.coprocessor("2"),
            0b010 if self.word & 0x0170_F000 == 0x0150_F000 => {
                Some(format!("pld {}", self.place(&self.signed_offset(self.bits(11, 0)))))
            }
            0b011 if self.word & 0x0170_F010 == 0x0150_F000 => {
                Some(format!("pld {}", self.place(&self.signed_register(&self.shifted_register()?))))
            }
            _ => match self.word {
                0xF57F_F01F => Some("clrex".into()),
                0xF101_0000 => Some("setend le".into()),
                0xF101_0200 => Some("setend be".into()),
                _ => None,
            },
        }
    }
}

fn immediate(value: u32) -> String {
    if value < 10 { format!("#{value}") } else { format!("#0x{value:X}") }
}

fn register_list(registers: impl Iterator<Item = usize>) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for register in registers {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == register && register < SP as usize => *last = register,
            _ => runs.push((register, register)),
        }
    }
    let texts: Vec<String> = runs
        .into_iter()
        .map(|(first, last)| match last - first {
            0 => REGISTERS[first].to_string(),
            1 => format!("{}, {}", REGISTERS[first], REGISTERS[last]),
            _ => format!("{}-{}", REGISTERS[first], REGISTERS[last]),
        })
        .collect();
    format!("{{{}}}", texts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_instructions_read_naturally() {
        let cases = [
            (0xE92D_4FF0, "push {r4-r11, lr}"),
            (0xE8BD_8010, "pop {r4, pc}"),
            (0xE59F_0010, "ldr r0, [pc, #0x10]"),
            (0xE1A0_4080, "lsl r4, r0, #1"),
            (0x1280_0001, "addne r0, r0, #1"),
            (0xEB00_0078, "bl 0x001001E8"),
            (0xE12F_FF1E, "bx lr"),
            (0xE5C1_2003, "strb r2, [r1, #3]"),
            (0xE791_0102, "ldr r0, [r1, r2, lsl #2]"),
            (0xED91_0A02, "vldr s0, [r1, #8]"),
            (0xEE20_0A81, "vmul.f32 s0, s1, s2"),
            (0xEEF1_FA10, "vmrs APSR_nzcv, fpscr"),
            (0xEE1D_0F70, "mrc p15, #0, r0, c13, c0, #3"),
            (0xEF00_0032, "svc #0x32"),
            (0xE320_F000, "nop"),
            (0xE28F_0008, "adr r0, 0x00100010"),
            (0xFFFF_FFFF, ".word 0xFFFFFFFF"),
        ];
        for (word, expected) in cases {
            assert_eq!(disassemble(word, 0x0010_0000), expected);
        }
    }

    #[test]
    fn nothing_makes_it_panic() {
        let mut word = 0_u32;
        for _ in 0..200_000 {
            word = word.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            disassemble(word, word ^ 0x1234_5678 & !3);
        }
    }

    #[test]
    #[ignore = "tests/disassembler.py が使う"]
    fn disassemble_a_file() {
        let path = |name| std::env::var(name).expect("tests/disassembler.py から実行してください");
        let words = std::fs::read(path("R3F_WORDS")).unwrap();
        let lines: Vec<String> =
            words.as_chunks().0.iter().map(|word| disassemble(u32::from_le_bytes(*word), 0)).collect();
        std::fs::write(path("R3F_LINES"), lines.join("\n")).unwrap();
    }
}
