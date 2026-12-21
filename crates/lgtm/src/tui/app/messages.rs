//! What the loaders, the watcher and other processes send the app, and what it looks for
//! itself.

use std::sync::atomic::Ordering;
use std::time::Instant;

use super::App;
use crate::open_review;
use crate::tui::load::{Msg, Target};

impl App {
    /// Rematches marks when another app wrote to the store.
    pub(super) fn poll_store(&mut self) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let version = store.data_version().ok();
        if version == self.version {
            return;
        }
        self.version = version;
        let Some(store) = self.store.as_ref() else {
            return;
        };
        if let Some(r) = self.review.as_mut() {
            r.rematch(store);
        }
    }

    /// Records which review this app shows, for `lgtm agent review`.
    pub(super) fn record_shown(&mut self) {
        let Some(mine) = self.shown.as_mut() else {
            return;
        };
        mine.show(self.review.as_ref().map(|r| open_review::Shown {
            revset: r.revset.clone(),
            between: match &r.target {
                Target::Revset(_) => None,
                Target::Between { from, to, .. } => Some((from.clone(), to.clone())),
            },
            pr: r.pr().cloned(),
        }));
    }

    pub(super) fn message(&mut self, msg: Msg) {
        match msg {
            Msg::Log(result) => {
                self.drawer.loaded(result);
                for rev in self.drawer.picker.versions_revs() {
                    self.loader.versions(rev);
                }
            }
            Msg::Versions { rev, result } => {
                let labeled = result.and_then(|list| {
                    let ids: Vec<String> = list.iter().map(|v| v.commit_id.clone()).collect();
                    let mut labels: std::collections::HashMap<String, String> =
                        match self.store.as_ref() {
                            Some(store) => store
                                .turns_starting_at(&ids)?
                                .into_iter()
                                .map(|(c, t)| (c, lgtm_core::turns::turn_name(&t)))
                                .collect(),
                            None => Default::default(),
                        };
                    Ok(list
                        .into_iter()
                        .map(|v| {
                            let label = labels.remove(&v.commit_id);
                            (v, label)
                        })
                        .collect())
                });
                self.drawer.picker.versions_loaded(&rev, labeled);
            }
            Msg::Diff { id, result } => {
                if let Some(r) = self.review.as_mut().filter(|r| r.id == id) {
                    r.loaded(result);
                    if std::mem::take(&mut self.pull_pr) {
                        r.pulling = Some(Instant::now());
                        self.loader.pull(r.id, self.pr.clone(), r.bookmarks());
                    }
                    if let Some(store) = self.store.as_ref() {
                        r.load_comments(store);
                    }
                    self.snapshots.store(r.working_copy(), Ordering::Relaxed);
                }
            }
            Msg::Containing { id, found } => {
                if let Some(r) = self.review.as_mut().filter(|r| r.id == id) {
                    r.containing = found;
                }
            }
            Msg::Files(listing) => self.buffers.set_files(listing),
            Msg::Base { name, text } => self.buffers.set_base(&name, text),
            Msg::Resolve {
                name,
                text,
                session,
            } => self.buffers.set_resolve(&name, &text, &session),
            Msg::Decor(decor) => self.buffers.set_decor(decor),
            Msg::Acted(result) => {
                self.busy = None;
                let made = std::mem::take(&mut self.making);
                match result {
                    Ok(_) => {
                        self.drawer.picker.to_working_copy = made;
                        self.loader.log();
                    }
                    Err(e) => self.drawer.notice = Some(format!("{e:#}")),
                }
            }
            Msg::Open { name, line } => self.open_file(&name, line),
            Msg::WorkspaceName(name) => {
                self.buffers.workspace = (name != "default").then_some(name);
            }
            Msg::Workspaces(listed) => self.drawer.workspaces_listed(listed, &self.root),
            Msg::Bookmarks(found) => {
                let outcome = self.drawer.bookmarks(found);
                self.drawer_outcome(outcome);
            }
            Msg::PushPlan(plan) => {
                self.busy = None;
                let outcome = self.drawer.push_plan(plan);
                self.drawer_outcome(outcome);
            }
            Msg::Written(paths) => {
                if self.buffers.written(&paths) {
                    self.loader.files(&self.root);
                }
            }
            Msg::WrittenIgnored(paths) => {
                if self.buffers.listing_stale(&paths) {
                    self.loader.files(&self.root);
                }
            }
            Msg::Changed => {
                self.buffers.bases_stale();
                self.reload();
            }
            Msg::Highlight { id, file, sides } => {
                if let Some(r) = self.review.as_mut().filter(|r| r.id == id) {
                    r.highlighted(file, sides);
                }
            }
            Msg::Pulled { id, result } => {
                let Some(r) = self.review.as_mut().filter(|r| r.id == id) else {
                    return;
                };
                r.pulling = None;
                if let Some(store) = self.store.as_ref() {
                    r.pulled(store, result);
                    if let Some(pr) = r.pr() {
                        self.prs.insert(r.revset.clone(), pr.clone());
                    }
                }
            }
            Msg::Built { id, files, cfg } => {
                if let Some(r) = self.review.as_mut().filter(|r| r.id == id) {
                    r.built(files, cfg, self.store.as_ref());
                }
            }
        }
    }
}
