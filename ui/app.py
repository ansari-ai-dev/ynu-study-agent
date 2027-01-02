"""Gradio web page for the YNU Study Agent.

THIS FILE IS ONLY A WINDOW. It starts the Rust program in `--serve` mode, forwards what you
type to it, and shows the steps and the answer that come back. The ReAct loop, the tools, the
long-term memory and the guardrails are all written in Rust (study_agent/).

Run (from the project root or from this folder):
    pip install -r ui/requirements.txt
    python ui/app.py            # real agent (needs .env with your DeepSeek key)
    python ui/app.py --fake     # test the page without the Rust program or any API cost

The page only listens on 127.0.0.1, so nobody else on the network can use your API balance.
"""

import argparse
import atexit
import os
import sys
from pathlib import Path

# Gradio checks its own local server through HTTP. If the computer has a proxy or VPN
# configured, that check can be sent to the proxy and fail with "502". Local addresses must
# never go through a proxy, so we exclude them BEFORE Gradio is imported.
for _name in ("NO_PROXY", "no_proxy"):
    _current = os.environ.get(_name, "")
    if "127.0.0.1" not in _current:
        os.environ[_name] = (_current + "," if _current else "") + "127.0.0.1,localhost"

import gradio as gr

from agent_client import AgentProcess
from chat_view import apply_event, user_message

HERE = Path(__file__).resolve().parent
RUST_DIR = HERE.parent / "study_agent"

EXAMPLES = [
    "What is 12.5% of 840?",
    "My scores: Rust 3 credits 90, Math 5 credits 70, English 2 credits 85. Calculate my GPA, "
    "then add a to-do to improve my weakest course, due in one week.",
    "What do my notes say about ownership?",
    "My cumulative GPA is 3.0 over 60 credits and I will take 20 credits next semester. "
    "What average do I need next semester to reach 3.2?",
    "Remember that my target GPA is 3.5.",
    "Show my to-do list.",
]


def make_agent(fake: bool) -> AgentProcess:
    if fake:
        return AgentProcess([sys.executable, str(HERE / "fake_agent.py")], cwd=HERE,
                            ready_timeout=20, turn_timeout=30)
    return AgentProcess(["cargo", "run", "--quiet", "--", "--serve"], cwd=RUST_DIR)


def make_chatbot():
    """Gradio 5 needs type="messages"; Gradio 6 removed that argument (messages are the default)."""
    try:
        return gr.Chatbot(type="messages", label="Conversation", height=520)
    except TypeError:
        return gr.Chatbot(label="Conversation", height=520)


def build_demo(agent: AgentProcess, info: dict) -> gr.Blocks:
    def respond(message, history):
        message = (message or "").strip()
        history = list(history or [])
        if not message:
            yield "", history
            return
        history.append(user_message(message))
        yield "", history
        for event in agent.ask(message):
            apply_event(history, event)
            yield "", list(history)

    def new_conversation():
        agent.reset()
        return [], ""

    tools = ", ".join(info.get("tools", []))
    with gr.Blocks(title="YNU Study Agent") as demo:
        gr.Markdown(
            "# 🎓 YNU Study Agent\n"
            "A ReAct AI agent written in **Rust**. Every tool call appears as a collapsible step "
            "while the agent works.\n\n"
            f"**Model:** `{info.get('model', '?')}` · **Tools:** {tools} · "
            f"**Remembered facts:** {info.get('memory_facts', 0)}"
        )
        chatbot = make_chatbot()
        with gr.Row():
            box = gr.Textbox(placeholder="Ask about GPA, to-dos, your notes ...", show_label=False,
                             scale=8, autofocus=True)
            send = gr.Button("Send", variant="primary", scale=1)
        new_chat = gr.Button("New conversation")
        gr.Examples(examples=EXAMPLES, inputs=box, label="Try one of these")
        gr.Markdown("*This page only displays the agent. All agent logic runs in the Rust program.*")

        box.submit(respond, [box, chatbot], [box, chatbot], api_name="chat")
        send.click(respond, [box, chatbot], [box, chatbot], api_name=False)
        new_chat.click(new_conversation, None, [chatbot, box], api_name=False)
    return demo


def main() -> None:
    parser = argparse.ArgumentParser(description="Gradio page for the YNU Study Agent")
    parser.add_argument("--fake", action="store_true", help="use a fake agent (no Rust, no API cost)")
    parser.add_argument("--port", type=int, default=7860)
    parser.add_argument("--no-browser", action="store_true", help="do not open the browser automatically")
    args = parser.parse_args()

    agent = make_agent(args.fake)
    print("Starting the agent (the first start compiles the Rust program and can take a minute) ...")
    try:
        info = agent.start()
    except RuntimeError as e:
        print(f"\nCould not start the agent.\n{e}")
        sys.exit(1)
    atexit.register(agent.close)

    demo = build_demo(agent, info)
    demo.launch(server_name="127.0.0.1", server_port=args.port, inbrowser=not args.no_browser)


if __name__ == "__main__":
    main()
