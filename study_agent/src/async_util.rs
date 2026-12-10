//! A tiny helper type used by every "async method on a trait object".
//!
//! A trait object (`Box<dyn Tool>`) needs every method to have ONE fixed return type.
//! An `async fn` returns a different anonymous future type each time, so we hand-box the
//! future: `Pin<Box<dyn Future<Output = T> + Send>>`. That is all `BoxFuture` is.

use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
