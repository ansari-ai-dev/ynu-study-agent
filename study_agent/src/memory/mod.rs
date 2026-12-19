//! Long-term memory (bonus feature): facts about the student that survive restarts.
//!
//! STORAGE   one JSON file (`data/memory.json`): a list of `{ id, text, saved_on }`.
//! WRITE     only when the model calls `memory_manager` with action `save` - i.e. when the
//!           student says "remember ..." or states a lasting fact (name, goal, target GPA).
//! RETRIEVE  (1) at start-up the 15 most recent facts are added to the system prompt, so the
//!           agent "knows" the student immediately; (2) the `recall` action searches by keyword.
pub mod store;
