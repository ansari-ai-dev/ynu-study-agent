//! YNU Study Agent: a hand-written ReAct agent with five tools, long-term memory and guardrails.
//!
//! cargo run                        interactive chat in the terminal
//! cargo run -- "your question"     one question, then exit
//! cargo run -- --serve             JSON-lines server on stdin/stdout (used by the Gradio page)
//! cargo run -- --eval [report.md] scripted test prompts on the real model, writes a report

mod agent;
mod async_util;
mod config;
mod error;
mod eval;
mod events;
mod guardrails;
mod llm;
mod memory;
mod serve;
mod storage;
mod tools;

use std::io::{self, Write};
use std::sync::Arc;

use crate::agent::react_loop::Agent;
use crate::config::Config;
use crate::error::AgentError;
use crate::events::{ConsoleSink, JsonSink};
use crate::llm::client::LlmClient;
use crate::serve::Reply;
use crate::tools::calc::CalculatorTool;
use crate::tools::gpa_tool::GpaTool;
use crate::tools::planner::GpaPlannerTool;
use crate::tools::memory_tool::MemoryTool;
use crate::tools::notes::NoteSearchTool;
use crate::tools::registry::ToolRegistry;
use crate::tools::todo::TodoTool;
use crate::tools::Typed;

#[derive(Debug, PartialEq)]
enum Mode {
    Serve,
    Eval(Option<String>),
    OneShot(String),
    Interactive,
}

fn parse_mode(args: &[String]) -> Mode {
    match args.first() {
        None => Mode::Interactive,
        Some(first) if first == "--serve" => Mode::Serve,
        Some(first) if first == "--eval" => Mode::Eval(args.get(1).cloned()),
        Some(first) => Mode::OneShot(first.clone()),
    }
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("\nERROR: {e}");
        std::process::exit(1);
    }
}

/// Builds the agent with all tools and loads the long-term memory into its system prompt.
/// Returns the agent and how many remembered facts were loaded.
fn build_agent(cfg: &Config) -> Result<(Agent<LlmClient>, usize), AgentError> {
    let mut tools = ToolRegistry::default();
    tools.register(Box::new(Typed(CalculatorTool)));
    tools.register(Box::new(Typed(GpaTool)));
    tools.register(Box::new(Typed(GpaPlannerTool)));
    tools.register(Box::new(Typed(TodoTool::new(cfg.todo_file.clone()))));
    tools.register(Box::new(Typed(NoteSearchTool::new(cfg.notes_dir.clone()))));
    tools.register(Box::new(Typed(MemoryTool::new(cfg.memory_file.clone()))));

    let mut agent = Agent::new(LlmClient::new(cfg)?, tools, cfg.max_iterations);
    let facts = memory::store::load_at_startup(&cfg.memory_file);
    if let Some(context) = memory::store::prompt_context(&facts) {
        agent.add_system_context(&context);
    }
    Ok((agent, facts.len()))
}

async fn run() -> Result<(), AgentError> {
    let cfg = Config::from_env()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = parse_mode(&args);

    // Evaluation mode builds its own fresh agents, one per test case.
    if let Mode::Eval(path) = &mode {
        let report = path.clone().unwrap_or_else(|| "eval_report.md".to_string());
        let all_passed = eval::run_eval(&cfg, std::path::Path::new(&report)).await?;
        if !all_passed {
            std::process::exit(2);
        }
        return Ok(());
    }

    let (mut agent, fact_count) = build_agent(&cfg)?;

    // Server mode: stdout must contain ONLY protocol lines, so nothing else is printed here.
    if mode == Mode::Serve {
        let out = Arc::new(JsonSink::new(io::stdout()));
        agent.set_sink(out.clone());
        out.send(&Reply::Ready { model: cfg.model.clone(), tools: agent.tool_names(), memory_facts: fact_count });
        let input = tokio::io::BufReader::new(tokio::io::stdin());
        return serve::serve(&mut agent, &out, input).await;
    }

    // Terminal modes: print the step lines as they happen.
    agent.set_sink(Arc::new(ConsoleSink));
    println!("Tools: {}", agent.tool_names().join(", "));
    if fact_count > 0 {
        println!("Long-term memory: {fact_count} fact(s) loaded.");
    }

    if let Mode::OneShot(question) = mode {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn command_line_modes() {
        assert_eq!(parse_mode(&args(&[])), Mode::Interactive);
        assert_eq!(parse_mode(&args(&["--serve"])), Mode::Serve);
        assert_eq!(parse_mode(&args(&["--eval"])), Mode::Eval(None));
        assert_eq!(parse_mode(&args(&["--eval", "out.md"])), Mode::Eval(Some("out.md".to_string())));
        assert_eq!(parse_mode(&args(&["What is 2+2?"])), Mode::OneShot("What is 2+2?".to_string()));
    }
}
