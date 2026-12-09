//! The editor's core: buffers, selections, the key table, motions and edits. Nothing here
//! draws, so it's tested through key cases.

pub mod buffer;
mod comment;
pub mod fold;
mod goto;
pub mod gutter;
mod indent;
pub mod insert;
pub mod keymap;
pub mod keys;
pub mod markdown;
pub mod motion;
pub mod multi;
pub mod objects;
pub mod ops;
pub mod pairs;
pub mod repeat;
mod paragraph;
mod surround;
pub mod search;
pub mod wrap;

#[cfg(test)]
pub mod spec;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_objects;
