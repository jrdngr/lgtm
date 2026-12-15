//! The layout last shown on each set of displays, so plugging into a desk's monitor brings
//! back the layout used there.

use super::Model;

impl Model {
    /// Notes the shown layout as the one for `screens`. True if that changed what's noted.
    pub fn note_screens(&mut self, screens: &str) -> bool {
        let shown = self.layout().id;
        self.screens.insert(screens.to_owned(), shown) != Some(shown)
    }

    /// Shows the layout last shown on `screens`, if there was one and it's still there.
    /// True if the shown layout changed.
    pub fn show_for_screens(&mut self, screens: &str) -> bool {
        let Some(&id) = self.screens.get(screens) else {
            return false;
        };
        match self.layouts.iter().position(|l| l.id == id) {
            Some(i) if i != self.active => {
                self.active = i;
                true
            }
            Some(_) => false,
            None => {
                self.screens.remove(screens);
                false
            }
        }
    }
}

/// Names a set of displays by their sizes, so the same desk gets the same name whichever
/// port each monitor is in.
pub fn screens_key(sizes: &[(f32, f32)]) -> String {
    let mut sizes: Vec<String> = sizes
        .iter()
        .map(|(w, h)| format!("{}x{}", w.round(), h.round()))
        .collect();
    sizes.sort();
    sizes.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_monitors_in_any_order_get_one_key() {
        let a = screens_key(&[(1512., 982.), (3440., 1440.)]);
        let b = screens_key(&[(3440., 1440.), (1512.2, 981.9)]);
        assert_eq!(a, b);
        assert_ne!(a, screens_key(&[(1512., 982.), (2560., 1080.)]));
        assert_ne!(a, screens_key(&[(1512., 982.)]));
    }

    #[test]
    fn each_set_of_displays_gets_back_its_own_layout() {
        let (mut m, _) = Model::new();
        m.new_layout();
        m.select_layout(0);
        assert!(m.note_screens("desk"));
        assert!(!m.note_screens("desk"));
        m.select_layout(1);
        m.note_screens("laptop");

        assert!(m.show_for_screens("desk"));
        assert_eq!(m.active, 0);
        assert!(m.show_for_screens("laptop"));
        assert_eq!(m.active, 1);
        assert!(!m.show_for_screens("laptop"));
        assert!(!m.show_for_screens("home"));
        assert_eq!(m.active, 1);
    }

    #[test]
    fn a_deleted_layout_is_forgotten() {
        let (mut m, _) = Model::new();
        m.new_layout();
        m.note_screens("desk");
        let id = m.layout().id;
        m.delete_layout(id);
        assert!(!m.show_for_screens("desk"));
        assert!(m.screens.is_empty());
    }
}
