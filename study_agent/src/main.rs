//! YNU Study Agent - Phase 1: prove that the model can ask for a tool.
//!
//! Run:  cargo run
//! Or:   cargo run -- "your own question here"

// Many modules are not used yet. Phase 2 removes this line.
#![allow(dead_code)]

mod agent;
mod config;
mod error;
mod guardrails;
mod llm;
mod memory;
mod tools;

use serde_json::{json, Value};

use crate::config::Config;
use crate::error::AgentError;
use crate::llm::client::LlmClient;
use crate::llm::types::{tool_spec, ChatMessage};

// `#[tokio::main]` turns `async fn main` into a normal main that starts the tokio runtime.
#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("\nERROR: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), AgentError> {
    let cfg = Config::from_env()?;
    println!("Model: {}   Base URL: {}", cfg.model, cfg.base_url);

    // The question comes from the command line, or a default one.
    let question = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "What is 12.5% of 840?".to_string());

    // 1) Tell the model which tools exist. The DESCRIPTION is what the model reads
    //    when it decides whether to use the tool, so write it carefully.
    let tools: Vec<Value> = vec![tool_spec(
        "calculate",
        "Evaluate an arithmetic expression exactly and return the number. \
         Use it for any calculation instead of computing in your head.",
        json!({
            "type": "object",
            "properties": {
                "expression": {
                    "type": "string",
                    "description": "Arithmetic expression, e.g. \"840 * 0.125\""
                }
            },
            "required": ["expression"]
        }),
    )];

    // 2) The conversation so far.
    let messages = vec![
        ChatMessage::system("You are a helpful study assistant. Use tools when they help."),
        ChatMessage::user(&question),
    ];

    // 3) Send it.
    let client = LlmClient::new(&cfg)?;
    println!("Question: {question}\nCalling the model ...\n");
    let raw = client.chat_raw(&messages, Some(&tools)).await?;

    // 4) Show the raw JSON so you can see exactly what the model returned.
    let value: Value = serde_json::from_str(&raw)?;
    println!("----- RAW REPLY -----\n{}\n---------------------\n", serde_json::to_string_pretty(&value)?);

    // 5) Parse it into typed structs and explain it.
    let reply: crate::llm::types::ChatResponse = serde_json::from_str(&raw)?;
    let choice = reply.choices.into_iter().next().ok_or(AgentError::EmptyReply)?;
    println!("finish_reason: {}", choice.finish_reason.as_deref().unwrap_or("?"));

    match choice.message.tool_calls {
        Some(calls) if !calls.is_empty() => {
            for call in calls {
                println!("TOOL CALL REQUESTED -> {}({})   [id: {}]", call.function.name, call.function.arguments, call.id);
            }
            println!("\nSUCCESS: the model decided to use a tool. In Phase 2 we will run it and loop.");
        }
        _ => {
            println!("The model answered directly (no tool): {}", choice.message.content.unwrap_or_default());
        }
    }
    println!("tokens used: {} (prompt {}, completion {})", reply.usage.total_tokens, reply.usage.prompt_tokens, reply.usage.completion_tokens);
    Ok(())
}
