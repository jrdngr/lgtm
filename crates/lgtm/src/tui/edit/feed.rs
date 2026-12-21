//! What the app hands the editor: bases, conflict sides, what changed on disk, and the files.

use std::path::Path;

use super::Editor;

impl Editor {
    /// The buffers whose base the gutter still needs, marked as asked for. Files outside
    /// the root and files git ignores have none, and the files must be listed to know which
    /// are ignored.
    pub fn take_base_requests(&mut self) -> Vec<String> {
        if !self.sidebar.loaded {
            return vec![];
        }
        let sidebar = &self.sidebar;
        self.open
            .iter_mut()
            .filter_map(|o| {
                (!std::mem::replace(&mut o.base_asked, true)).then(|| o.buf.name.clone())
            })
            .filter(|name| !Path::new(name).is_absolute() && !sidebar.is_ignored(name))
            .collect()
    }

    /// The files being resolved whose sides jj should fill in, marked as asked for.
    pub fn take_resolve_requests(&mut self) -> Vec<(String, String)> {
        self.open
            .iter_mut()
            .filter_map(|o| {
                let ask = o.resolve.is_some() && !std::mem::replace(&mut o.resolve_asked, true);
                ask.then(|| (o.buf.name.clone(), o.buf.text.to_string()))
            })
            .collect()
    }

    /// Takes the sides jj filled in for the file `name`, when its text is still `text`.
    pub fn set_resolve(&mut self, name: &str, text: &str, filled: &lgtm_core::resolve::Session) {
        if let Some(o) = self.open.iter_mut().find(|o| o.buf.name == name)
            && o.buf.text == text
            && let Some(r) = o.resolve.as_mut()
        {
            r.adopt(filled);
        }
    }

    /// Asks for every buffer's base again, after jj may have moved `@-`.
    pub fn bases_stale(&mut self) {
        self.open.iter_mut().for_each(|o| o.base_asked = false);
    }

    pub fn set_base(&mut self, name: &str, text: String) {
        if let Some(o) = self.open.iter_mut().find(|o| o.buf.name == name)
            && o.buf.base.as_deref() != Some(text.as_str())
        {
            o.buf.base = Some(text.into());
        }
    }

    /// Takes what other programs wrote to open files: a buffer with no unsaved edits reads
    /// it, and one with edits is marked as in conflict.
    pub fn check_disk(&mut self) {
        for o in &mut self.open {
            if let Some(text) = o.buf.disk_text() {
                if o.dirty() {
                    o.conflict = true;
                } else {
                    o.buf.take_disk(&text);
                    if o.resolve.is_some() && !o.start_resolving() {
                        o.resolve = None;
                    }
                }
            }
        }
    }

    /// Takes how the working copy changes files, for the sidebar.
    pub fn set_decor(&mut self, decor: crate::tui::decor::Decorations) {
        self.sidebar.decor = decor;
    }

    /// Whether the working copy changes `path`, as the trees color it.
    pub fn changed(&self, path: &str) -> bool {
        self.sidebar.decor.file(path).is_some()
    }

    /// Takes files written outside: heat for them, word to the language servers, and whether
    /// the file list needs reading again because files came or went.
    pub fn written(&mut self, paths: &[String]) -> bool {
        self.servers.lsp.files_changed(paths);
        self.sidebar.heat.written(paths);
        self.sidebar.stale(paths)
    }

    /// Whether the file list needs reading again because files git ignores came or went.
    pub fn listing_stale(&self, paths: &[String]) -> bool {
        self.sidebar.stale(paths)
    }

    /// Whether the sidebar shows heat.
    pub fn heat_on(&self) -> bool {
        self.sidebar.heat_on
    }

    pub fn set_heat_on(&mut self, on: bool) {
        self.sidebar.heat_on = on;
    }

    /// Takes the repo's files, for the sidebar and `space o`.
    pub fn set_files(&mut self, listing: crate::tui::walk::Listing) {
        self.sidebar.set_listing(listing);
        if self.finder.is_some() {
            let paths = self.listed();
            if let Some(f) = self.finder.as_mut() {
                f.set_paths(paths);
            }
        }
    }

    /// Shows only the folder `scope` of the root in the tree and the file lists.
    pub fn set_scope(&mut self, scope: &str) {
        self.sidebar.set_scope(scope);
    }

    /// The files git doesn't ignore, each with whether it has unsaved edits.
    pub(super) fn listed(&self) -> Vec<(String, bool)> {
        let dirty = |p: &str| self.open.iter().any(|o| o.buf.name == p && o.dirty());
        self.sidebar
            .files()
            .map(|p| (p.clone(), dirty(p)))
            .collect()
    }
}
