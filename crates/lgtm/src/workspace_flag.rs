//! `-w`, `--workspace [<name>]`: runs lgtm in another jj workspace of the repo, named or
//! picked from a list.

use std::path::Path;

use lgtm_core::jj::Jj;

/// Takes `-w` and the workspace name after it out of `args`, and moves into that workspace.
/// With no name, or one that's a path and not a workspace, the workspaces are listed to pick
/// from. Returns an exit code when lgtm should stop.
pub fn take(args: &mut Vec<String>) -> Option<i32> {
    let i = args.iter().position(|a| a == "-w" || a == "--workspace")?;
    args.remove(i);
    let cwd = std::env::current_dir().unwrap_or_default();
    let Some(root) = lgtm_core::repo::root_of(&cwd).filter(|r| r.join(".jj").is_dir()) else {
        eprintln!("lgtm: -w needs a jj repo");
        return Some(1);
    };
    let list = match crate::snap::block_on(Jj::new(&root).workspaces()) {
        Ok(list) => list,
        Err(e) => {
            eprintln!("lgtm: {e:#}");
            return Some(1);
        }
    };
    let arg = args.get(i).filter(|a| !a.starts_with('-')).cloned();
    let named = arg
        .as_ref()
        .and_then(|a| list.iter().find(|w| &w.name == a));
    let to = match (named, arg) {
        (Some(w), _) => {
            args.remove(i);
            w.root.clone()
        }
        (None, Some(a)) if !Path::new(&a).exists() => {
            let names: Vec<&str> = list.iter().map(|w| w.name.as_str()).collect();
            eprintln!("lgtm: no workspace named {a}: {}", names.join(", "));
            return Some(1);
        }
        _ => match crate::tui::pick_workspace(list, &root) {
            Ok(Some(to)) => to,
            Ok(None) => return Some(0),
            Err(e) => {
                eprintln!("lgtm: {e:#}");
                return Some(1);
            }
        },
    };
    if let Err(e) = crate::tui::enter_workspace(&root, &to) {
        eprintln!("lgtm: {}: {e}", to.display());
        return Some(1);
    }
    None
}
