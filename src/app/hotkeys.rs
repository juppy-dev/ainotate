use global_hotkey::{
    GlobalHotKeyManager,
    hotkey::{Code, HotKey, Modifiers},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    Annotate,
    FullScreen,
}

#[allow(deprecated)] // The public Hyper combination uses SUPER; Carbon maps it to the Command key.
pub fn hyper() -> Modifiers {
    Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::SUPER
}

#[derive(Default)]
pub struct Hotkeys {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<(HotKey, HotkeyAction)>,
}

impl Hotkeys {
    pub fn register(&mut self, keys: &[(Code, HotkeyAction)]) -> Vec<String> {
        self.unregister_all();
        let manager = match GlobalHotKeyManager::new() {
            Ok(manager) => manager,
            Err(error) => return vec![format!("Hyper+A and Hyper+S: {error}")],
        };
        let mut failures = Vec::new();
        for &(code, action) in keys {
            let hotkey = HotKey::new(Some(hyper()), code);
            match manager.register(hotkey) {
                Ok(()) => self.registered.push((hotkey, action)),
                Err(error) => {
                    let name = if action == HotkeyAction::Annotate {
                        "Hyper+A"
                    } else {
                        "Hyper+S"
                    };
                    failures.push(format!("{name}: {error}"));
                }
            }
        }
        self.manager = Some(manager);
        failures
    }
    pub fn action(&self, id: u32) -> Option<HotkeyAction> {
        self.registered
            .iter()
            .find(|(key, _)| key.id() == id)
            .map(|(_, action)| *action)
    }
    pub fn unregister_all(&mut self) {
        if let Some(manager) = self.manager.take() {
            for (key, _) in self.registered.drain(..) {
                let _ = manager.unregister(key);
            }
        }
    }
}
