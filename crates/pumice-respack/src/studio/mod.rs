//! Making and editing resource packs. A [`draft::Draft`] is a folder with the files the user
//! changed; everything else is shown from the game files on this computer. The game files
//! themselves never become part of the draft unless the user edits them.

mod api;
mod draft;
mod edit;
mod export;
mod provider;
mod uses;
mod vanilla;
mod words;

#[cfg(test)]
mod tests;

pub use api::register;
pub use draft::{Draft, DraftInfo};
pub use provider::serve;
