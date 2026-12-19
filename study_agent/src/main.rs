//! YNU Study Agent: a hand-written ReAct agent with five tools, long-term memory and guardrails.
//!
//! Run interactively:   cargo run
//! One question only:   cargo run -- "What is 12.5% of 840?"

mod agent;
mod async_util;
mod config;
mod error;
mod guardrails;
mod llm;
mod memory;
mod storage;
mod tools;

use std::io::{self, Write};

use crate::agent::react_loop::Agent;
use crate::config::Config;
use crate::error::AgentError;
use crate::llm::client::LlmClient;
use crate::tools::calc::CalculatorTool;
use crate::tools::gpa_tool::GpaTool;
use crate::tools::memory_tool::MemoryTool;
use crate::tools::notes::NoteSearchTool;
use crate::tools::registry::ToolRegistry;
use crate::tools::todo::TodoTool;
use crate::tools::Typed;

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("\nERROR: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), AgentError> {
    let cfg = Config::from_env()?;

    let mut tools = ToolRegistry::default();
    tools.register(Box::new(Typed(CalculatorTool)));
    tools.register(Box::new(Typed(GpaTool)));
    tools.register(Box::new(Typed(TodoTool::new(cfg.todo_file.clone()))));
    tools.register(Box::new(Typed(NoteSearchTool::new(cfg.notes_dir.clone()))));
    tools.register(Box::new(Typed(MemoryTool::new(cfg.memory_file.clone()))));
    println!("Tools: {}", tools.names().join(", "));

    let mut agent = Agent::new(LlmClient::new(&cfg)?, tools, cfg.max_iterations);
    agent.verbose = true;

    // Long-term memory: facts saved in earlier sessions become part of the system prompt.
    let facts = memory::store::load_at_startup(&cfg.memory_file);
    if let Some(context) = memory::store::prompt_context(&facts) {
        agent.add_system_context(&context);
        println!("Long-term memory: {} fact(s) loaded.", facts.len());
    }

    // One-shot mode: the question was given on the command line.
    if let Some(question) = std::env::args().nth(1) {
        let answer = agent.run_turn(&question).await?;
        println!("\nAgent> {answer}");
        return Ok(());
    }

    // Interactive mode: the same agent (and its history) lives for the whole session.
    println!("YNU Study Agent ({}). Ask me anything; type `exit` to quit.", cfg.model);
    loop {
        print!("\nYou> ");
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            break; // end of input (Ctrl+Z / Ctrl+D)
        }
        let input = line.trim();
        if input.is_empty() {
            continue;
        }
        if input.eq_ignore_ascii_case("exit") || input.eq_ignore_ascii_case("quit") {
            break;
        }
        match agent.run_turn(input).await {
            Ok(answer) => println!("\nAgent> {answer}"),
            Err(AgentError::Rejected(reason)) => println!("\nAgent> I cannot process that message: {reason}"),
            Err(AgentError::IterationLimit(n)) => {
                println!("\nAgent> I stopped after {n} steps without a final answer. Please rephrase or simplify.")
            }
            Err(e) => println!("\nAgent> Sorry, something went wrong: {e}"),
        }
    }
    println!("Goodbye!");
    Ok(())
}
