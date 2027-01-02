//! Tools module: the `Tool` trait, the typed-argument helper, and the concrete tools.
//!
//! Two traits, one adapter:
//!
//! ```text
//! Tool      - object safe (no generics), so the registry can store Box<dyn Tool>.
//!             It receives arguments as raw serde_json::Value.
//! TypedTool - what we actually write for each tool. It has an associated type Args,
//!             so run() receives a real Rust struct, never loose JSON.
//! Typed<T>  - adapter: turns any TypedTool into a Tool by deserializing the JSON into
//!             T::Args first. Wrong or missing fields become a readable BadArguments error.
//! ```

pub mod calc;
pub mod gpa;
pub mod gpa_tool;
pub mod memory_tool;
pub mod notes;
pub mod planner;
pub mod registry;
pub mod todo;

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::async_util::BoxFuture;
use crate::error::ToolError;

pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    /// Read by the model when it decides which tool to use - write it carefully.
    fn description(&self) -> &str;
    /// JSON Schema of the arguments, sent to the model.
    fn parameters(&self) -> Value;
    fn call<'a>(&'a self, args: Value) -> BoxFuture<'a, Result<String, ToolError>>;
}

pub trait TypedTool: Send + Sync {
    type Args: DeserializeOwned;

    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters(&self) -> Value;
    fn run<'a>(&'a self, args: Self::Args) -> BoxFuture<'a, Result<String, ToolError>>;
}

pub struct Typed<T>(pub T);

impl<T: TypedTool> Tool for Typed<T> {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn description(&self) -> &str {
        self.0.description()
    }
    fn parameters(&self) -> Value {
        self.0.parameters()
    }
    fn call<'a>(&'a self, args: Value) -> BoxFuture<'a, Result<String, ToolError>> {
        match serde_json::from_value::<T::Args>(args) {
            Ok(parsed) => self.0.run(parsed),
            Err(e) => {
                // Tell the model what was wrong AND what the correct shape is, so it can fix itself.
                let message = format!(
                    "{e}. Expected arguments matching this JSON schema: {}",
                    self.0.parameters()
                );
                Box::pin(async move { Err(ToolError::BadArguments(message)) })
            }
        }
    }
}
