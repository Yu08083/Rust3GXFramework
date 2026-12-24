use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use super::Text;
use super::hotkey::{self, Hotkey};
use crate::controller::Key;
use crate::gfx::{Area, Canvas};
use crate::ui::{draw_check_box, theme};
use crate::{code, running};

type Function = Box<dyn FnMut(&mut MenuEntry)>;

pub struct MenuEntry {
    pub(super) name: Text,
    pub(super) note: Text,
    pub(super) id_name: Text,
    pub(super) is_hidden: bool,
    pub(super) is_favorite: bool,
    pub(super) hotkeys: Vec<Hotkey>,
    cheat: Option<Function>,
    action: Option<Function>,
    is_cheat: bool,
    is_activated: bool,
    was_activated: bool,
    id: u32,
    error: Option<String>,
}

impl MenuEntry {
    pub fn new(name: impl Into<Cow<'static, str>>, function: impl FnMut(&mut MenuEntry) + 'static) -> Self {
        Self::with(name.into(), Some(Box::new(function)), None)
    }

    pub fn action(
        name: impl Into<Cow<'static, str>>,
        function: impl FnMut(&mut MenuEntry) + 'static,
    ) -> Self {
        Self::with(name.into(), None, Some(Box::new(function)))
    }

    fn with(name: Text, cheat: Option<Function>, action: Option<Function>) -> Self {
        Self {
            id_name: name.clone(),
            name,
            note: Text::Borrowed(""),
            is_hidden: false,
            is_favorite: false,
            hotkeys: Vec::new(),
            is_cheat: cheat.is_some(),
            cheat,
            action,
            is_activated: false,
            was_activated: false,
            id: running::new_owner(),
            error: None,
        }
    }

    pub fn note(self, note: impl Into<Cow<'static, str>>) -> Self {
        Self { note: note.into(), ..self }
    }

    pub fn settings(self, function: impl FnMut(&mut MenuEntry) + 'static) -> Self {
        Self { action: Some(Box::new(function)), ..self }
    }

    pub fn hotkey(mut self, name: impl Into<Cow<'static, str>>, keys: Key) -> Self {
        self.hotkeys.push(Hotkey { name: name.into(), keys, default: keys });
        self
    }

    pub fn key(&self, index: usize) -> Key {
        self.hotkeys[index].keys
    }

    pub fn is_activated(&self) -> bool {
        self.is_activated
    }

    pub fn was_just_activated(&self) -> bool {
        self.is_activated && !self.was_activated
    }

    pub fn enable(&mut self) {
        self.is_activated = self.is_cheat;
    }

    pub fn disable(&mut self) {
        self.is_activated = false;
    }

    pub fn set_name(&mut self, name: impl Into<Cow<'static, str>>) {
        self.name = name.into();
    }

    pub fn set_note(&mut self, note: impl Into<Cow<'static, str>>) {
        self.note = note.into();
    }

    pub fn hide(&mut self) {
        self.is_hidden = true;
    }

    pub fn show(&mut self) {
        self.is_hidden = false;
    }

    pub(super) fn run(&mut self) -> bool {
        let is_activated = self.is_activated;
        if is_activated || self.was_activated {
            self.call(Some(self.id), |entry| &mut entry.cheat);
            self.was_activated = is_activated;
            self.clean_up();
        }
        self.is_activated || self.was_activated
    }

    pub(super) fn select(&mut self) {
        if self.is_cheat {
            self.is_activated = !self.is_activated;
            self.error = None;
        } else {
            self.call(None, |entry| &mut entry.action);
        }
    }

    pub(super) fn open_settings(&mut self) {
        if self.hotkeys.is_empty() {
            self.call_settings();
        } else {
            hotkey::edit(self);
        }
    }

    pub(super) fn call_settings(&mut self) {
        if self.is_cheat {
            self.call(Some(self.id), |entry| &mut entry.action);
            self.clean_up();
        }
    }

    pub(super) fn has_settings(&self) -> bool {
        self.is_cheat && self.action.is_some()
    }

    fn call(&mut self, owner: Option<u32>, function: fn(&mut Self) -> &mut Option<Function>) {
        let Some(mut taken) = function(self).take() else { return };
        if let Some(outcome) = running::call(owner, || taken(self)) {
            self.error = outcome.err();
        }
        *function(self) = Some(taken);
    }

    fn clean_up(&self) {
        if !self.is_activated && !self.was_activated {
            code::restore(|rewrite| rewrite.owner == Some(self.id));
        }
    }

    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(super) fn buttons(&self) -> Vec<(Key, &'static str)> {
        let mut buttons = alloc::vec![(Key::A, if self.is_cheat { "ON/OFF" } else { "実行" })];
        if self.has_settings() || !self.hotkeys.is_empty() {
            buttons.push((Key::X, "設定"));
        }
        buttons
    }

    pub(super) fn draw_icon(&self, canvas: &mut Canvas, row: Area) {
        if self.is_cheat {
            return draw_check_box(canvas, row, self.is_activated);
        }
        for step in 0..6 {
            canvas.fill(Area::new(row.x + 3 + step, row.y + step, 1, 11 - step * 2), theme().text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::test_alone;
    use std::cell::RefCell;

    thread_local! {
        static CALLS: RefCell<Vec<(bool, bool)>> = const { RefCell::new(Vec::new()) };
    }

    fn record(entry: &mut MenuEntry) {
        CALLS.with_borrow_mut(|calls| calls.push((entry.is_activated(), entry.was_just_activated())));
    }

    fn record_once(entry: &mut MenuEntry) {
        record(entry);
        entry.disable();
    }

    fn calls() -> Vec<(bool, bool)> {
        CALLS.take()
    }

    #[test]
    fn a_cheat_runs_while_on_and_once_more_after() {
        let _alone = test_alone();
        let mut entry = MenuEntry::new("", record);
        entry.run();
        assert_eq!(calls(), [], "最初は OFF");
        entry.select();
        entry.run();
        entry.run();
        assert_eq!(calls(), [(true, true), (true, false)]);
        entry.select();
        entry.run();
        entry.run();
        assert_eq!(calls(), [(false, false)], "OFF にした直後に1回だけ");
        entry.select();
        entry.run();
        assert_eq!(calls(), [(true, true)]);
    }

    #[test]
    fn switching_back_before_the_next_frame_changes_nothing() {
        let _alone = test_alone();
        let mut entry = MenuEntry::new("", record);
        entry.select();
        entry.select();
        entry.run();
        assert_eq!(calls(), []);
        entry.enable();
        entry.run();
        entry.select();
        entry.select();
        entry.run();
        assert_eq!(calls(), [(true, true), (true, false)]);
    }

    #[test]
    fn a_cheat_can_turn_itself_off() {
        let _alone = test_alone();
        let mut entry = MenuEntry::new("", record_once);
        entry.select();
        for _ in 0..3 {
            entry.run();
        }
        assert_eq!(calls(), [(true, true), (false, false)]);
    }

    #[test]
    fn actions_and_settings_run_only_when_chosen() {
        let _alone = test_alone();
        let mut action = MenuEntry::action("", record);
        action.run();
        action.open_settings();
        assert_eq!(calls(), []);
        action.select();
        assert_eq!(calls().len(), 1);

        let mut cheat = MenuEntry::new("", |_| {}).settings(record);
        cheat.select();
        cheat.run();
        assert_eq!(calls(), []);
        cheat.open_settings();
        assert_eq!(calls(), [(true, false)]);
    }

    #[test]
    fn closures_keep_their_own_state() {
        let _alone = test_alone();
        let mut count = 0;
        let mut entry = MenuEntry::new("", move |entry| {
            count += 1;
            entry.set_name(count.to_string());
        });
        entry.enable();
        entry.run();
        entry.run();
        assert_eq!((&*entry.name, &*entry.id_name), ("2", ""));
    }

    #[test]
    fn actions_cannot_be_switched_on() {
        let mut action = MenuEntry::action("", record);
        action.enable();
        assert!(!action.is_activated());
    }

    #[test]
    fn a_failure_is_shown_until_the_cheat_is_switched() {
        let _alone = test_alone();
        fn fail_at_first(entry: &mut MenuEntry) {
            if entry.was_just_activated() {
                running::record(Err::<(), _>("失敗"));
            }
        }
        let mut entry = MenuEntry::new("", fail_at_first);
        entry.select();
        entry.run();
        entry.run();
        assert_eq!(entry.error(), Some("失敗"));
        entry.select();
        assert_eq!(entry.error(), None);
    }
}
