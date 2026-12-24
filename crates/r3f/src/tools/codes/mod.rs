mod machine;
mod screen;
mod text;
mod world;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub(super) use machine::Line;
use machine::Stop;
pub(super) use screen::open;
use text::Section;
use world::{GameWorld, Search};

use crate::code::RewriteError;
use crate::file::File;
use crate::heap;
use crate::process::Process;
use crate::settings::settings;
use crate::sync::Local;
use crate::sys::svc;
use crate::{code, running};

struct Code {
    section: Section,
    is_enabled: bool,
    owner: u32,
    storage: [u32; 2],
    searches: Vec<Search>,
    is_synced: bool,
    error: Option<CodeError>,
}

#[derive(Clone, Copy, PartialEq)]
enum CodeError {
    Stop(Stop),
    Rewrite(RewriteError),
}

impl Code {
    fn new(section: Section) -> Self {
        Self {
            section,
            is_enabled: false,
            owner: running::new_owner(),
            storage: [0; 2],
            searches: Vec::new(),
            is_synced: false,
            error: None,
        }
    }

    fn is_heading(&self) -> bool {
        self.section.lines.is_empty()
    }

    fn set_enabled(&mut self, is_enabled: bool) {
        self.is_enabled = is_enabled && !self.is_heading();
        self.error = None;
        if !self.is_enabled {
            code::restore(|rewrite| rewrite.owner == Some(self.owner));
        }
        self.storage = [0; 2];
        self.searches.clear();
    }

    fn run(&mut self) {
        if !self.is_synced {
            self.sync();
        }
        let mut world = GameWorld::new(&mut self.searches);
        let mut result = Ok(());
        running::call(Some(self.owner), || {
            result = machine::run(&self.section.lines, &mut self.storage, &mut world);
        });
        let rewrite_error = world.rewrite_error.map(CodeError::Rewrite);
        self.error = rewrite_error.or(result.err().map(CodeError::Stop));
    }

    fn sync(&mut self) {
        let lines = &self.section.lines;
        let (address, size) = (lines.as_ptr() as usize as u32, size_of_val(&lines[..]) as u32);
        svc::flush_data_cache(address, size);
        svc::invalidate_instruction_cache(address, size);
        self.is_synced = true;
    }

    fn error_text(&self) -> Option<String> {
        self.error.map(|error| match error {
            CodeError::Stop(stop) => stop.to_string(),
            CodeError::Rewrite(error) => error.to_string(),
        })
    }
}

struct Codes {
    list: Vec<Code>,
    path: Option<String>,
    is_unreadable: bool,
    enabled: usize,
}

static CODES: Local<Codes> =
    Local::new(Codes { list: Vec::new(), path: None, is_unreadable: false, enabled: 0 });

const FILE: &str = "cheats.txt";

impl Codes {
    fn load(&mut self) {
        if self.path.is_some() {
            return;
        }
        let title_id = Process::title_id();
        let places = [
            FILE.into(),
            format!("/luma/titles/{title_id:016X}/cheats.txt"),
            format!("/cheats/{title_id:016X}.txt"),
        ];
        let found = places.into_iter().find_map(|path| File::open(&path).map(|file| (path, file.size())));
        let (path, size) = found.unwrap_or((FILE.into(), 0));
        let text = heap::has_room(size as usize * 3 + heap::SPARE).then(|| File::read_text(&path));
        self.is_unreadable = size > 0 && text.as_ref().is_none_or(Option::is_none);
        self.path = Some(path);
        let sections = text::parse(&text.flatten().unwrap_or_default());
        self.list = sections.into_iter().map(Code::new).collect();
        let enabled = settings(|settings| settings.enabled_codes.clone());
        for code in &mut self.list {
            code.set_enabled(enabled.contains(&code.section.name));
        }
        self.count();
    }

    fn count(&mut self) {
        let enabled = self.list.iter().filter(|code| code.is_enabled);
        let names: Vec<String> = enabled.map(|code| code.section.name.clone()).collect();
        self.enabled = names.len();
        settings(|settings| settings.enabled_codes = names);
    }

    fn save(&self) -> bool {
        let text = || text::write(self.list.iter().map(|code| &code.section));
        !self.is_unreadable && File::replace(self.path.as_deref().unwrap_or(FILE), text())
    }

    fn end(&self) -> usize {
        self.list.iter().rposition(|code| !code.section.name.is_empty()).map_or(0, |index| index + 1)
    }
}

pub(super) fn prepare() {
    if settings(|settings| !settings.enabled_codes.is_empty()) {
        CODES.with(Codes::load);
    }
}

pub(super) fn run() {
    CODES.with(|codes| {
        if codes.enabled > 0 {
            codes.list.iter_mut().filter(|code| code.is_enabled).for_each(Code::run);
        }
    });
}

pub(super) fn add(name: String, lines: Vec<Line>) -> bool {
    CODES.with(|codes| {
        codes.load();
        let mut code = Code::new(Section { name, lines, ..Section::default() });
        code.set_enabled(true);
        let end = codes.end();
        codes.list.insert(end, code);
        codes.count();
        codes.save()
    })
}
