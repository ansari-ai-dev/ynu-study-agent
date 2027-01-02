"""Starts the real Gradio page with the fake agent and talks to it like a browser would."""
import unittest
import warnings

import app

# gradio_client leaves an event loop open on Windows; that is noise from the library, not our code.
warnings.filterwarnings("ignore", category=ResourceWarning)


class AppSmokeTests(unittest.TestCase):
    def test_page_starts_and_answers_through_gradio(self):
        from gradio_client import Client

        agent = app.make_agent(fake=True)
        info = agent.start()
        self.addCleanup(agent.close)
        demo = app.build_demo(agent, info)
        demo.launch(server_name="127.0.0.1", server_port=None, prevent_thread_lock=True, quiet=True)
        self.addCleanup(demo.close)
        client = Client(demo.local_url, verbose=False)
        _, history = client.predict("What is 12.5% of 840?", [], api_name="/chat")
        text = str(history)
        self.assertIn("✅ calculate", text)        # the finished tool step reached the chat
        self.assertIn("105", text)                 # and so did the answer


if __name__ == "__main__":
    unittest.main()
