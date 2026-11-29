//! Switches the keyboard layout to fit a test's language for the duration of the test.
//!
//! Only on macOS, where the enabled input sources are matched with [`logic::choose_layout`]:
//! the current layout is kept if it already fits, otherwise the best enabled one is selected,
//! and nothing changes when none fits. Elsewhere every call is a no-op.

pub use logic::KeyboardLayout;

#[cfg(target_os = "macos")]
mod macos;

/// Restores the layout that was active before [`switch_for_language`] when dropped (or on
/// [`LayoutGuard::restore`]), unless the user picked another layout in the meantime.
#[derive(Debug)]
#[must_use = "the previous layout is restored as soon as the guard is dropped"]
pub struct LayoutGuard {
    previous: String,
    selected: String,
}

impl LayoutGuard {
    /// Id of the layout that was selected for the test.
    pub fn selected(&self) -> &str {
        &self.selected
    }

    pub fn restore(self) {}
}

impl Drop for LayoutGuard {
    fn drop(&mut self) {
        if current_layout().is_some_and(|current| current.id == self.selected) {
            select(&self.previous);
        }
    }
}

/// Selects the enabled layout that best fits `language`. `None` when the current layout
/// already fits, nothing fits, or switching isn't supported, so there is nothing to restore.
pub fn switch_for_language(language: &str) -> Option<LayoutGuard> {
    let current = current_layout();
    let candidates = enabled_layouts();
    match logic::choose_layout(language, current.as_ref(), &candidates) {
        logic::LayoutChoice::Switch(index) => {
            let previous = current?.id;
            let selected = candidates[index].id.clone();
            select(&selected).then_some(LayoutGuard { previous, selected })
        }
        logic::LayoutChoice::KeepCurrent | logic::LayoutChoice::NoMatch => None,
    }
}

/// The active keyboard layout or input mode.
pub fn current_layout() -> Option<KeyboardLayout> {
    #[cfg(target_os = "macos")]
    return macos::current_layout();
    #[cfg(not(target_os = "macos"))]
    return None;
}

/// The keyboard layouts and input modes the user has enabled, in input menu order.
pub fn enabled_layouts() -> Vec<KeyboardLayout> {
    #[cfg(target_os = "macos")]
    return macos::enabled_layouts();
    #[cfg(not(target_os = "macos"))]
    return Vec::new();
}

fn select(id: &str) -> bool {
    #[cfg(target_os = "macos")]
    return macos::select(id);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = id;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads (never changes) the input sources, to check the platform bindings work.
    #[test]
    #[cfg(target_os = "macos")]
    fn lists_enabled_layouts_including_the_current_one() {
        let layouts = enabled_layouts();
        let current = current_layout().expect("a current keyboard layout");
        assert!(!layouts.is_empty());
        assert!(layouts.iter().any(|layout| layout.id == current.id), "{current:?} in {layouts:?}");
    }
}
