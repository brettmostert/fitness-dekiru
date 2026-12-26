//! Dekiru core: the model, sessions, the event-replay player and plan rules.
//! No I/O and no UI, so it runs in tests and under any shell.

pub mod coach;
pub mod model;
pub mod player;
pub mod rules;
pub mod session;
pub mod voice;

#[cfg(test)]
mod tests;
