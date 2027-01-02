export const d = {
  lead: "How to use Stayput as it is in the repository today. It is under construction.",
  commands: "Commands",
  commandsNote: "These lines are the help of the program itself.",
  oneTask: "Giving a task",
  allCommands: "All commands",
  everywhere: "Options of every command",
  background: "Background sessions",
  app: "App and phone",
  states: "States of a session",
  statesNote: "A state is always a word:",
  models: "Models",
  modelsBody: `<p>A model on your own computer is the default. Stayput looks for a llama.cpp server on ports 8080 and 9931 of this computer; <code>--port</code> names another one. The model has to be able to call tools.</p>
<p>In the cloud Stayput works with your own key for:</p>
<table><thead><tr><th scope="col">Provider</th><th scope="col">Name</th><th scope="col">Model if you name none</th></tr></thead><tbody>
<tr><td>Claude by Anthropic</td><td><code>anthropic</code></td><td><code>claude-sonnet-5-6</code></td></tr>
<tr><td>GPT by OpenAI</td><td><code>openai</code></td><td><code>gpt-6.2-sol</code></td></tr>
<tr><td>Gemini by Google</td><td><code>google</code></td><td><code>gemini-helium</code></td></tr>
<tr><td>OpenCode Go, a subscription to many models</td><td><code>opencode-go</code></td><td><code>glm-5.3</code></td></tr>
<tr><td>OpenCode with prepaid credit</td><td><code>opencode</code></td><td><code>glm-5.3</code></td></tr></tbody></table>
<p>Save the key once with <code>stayput models --key openai</code>: it is asked for, not shown, and kept in the key store of your system. <code>stayput models --list openai</code> shows the models, <code>--model openai:gpt-6.2-sol</code> takes one for a task and <code>stayput models --use openai</code> for all new ones. When a provider says that a limit is reached, Stayput waits and goes on by itself.</p>
<p><strong>A cloud provider sees everything the agent reads.</strong> These paths follow the documentation of the providers and have not yet been tried with a real key.</p>
<p>A subscription to Claude, ChatGPT or Gemini works through their own agent: <code>stayput guest claude</code>, <code>codex</code> or <code>gemini</code>.</p>
<p><code>stayput models --exam</code> tests a model and gives it a grade. A model without an exam works with grade B: one tool at a time, and only actions that can be undone. The grade is about quality. Safety does not depend on it.</p>`,
  undo: "Undo",
  undoBody: `<p><code>stayput undo</code> takes back the newest change. A file that changed since is not overwritten; <code>stayput undo --force</code> saves it first and then restores.</p>
<p>What undo cannot do:</p>
<ul><li>Files that git ignores are not saved, so their changes cannot be taken back.</li>
<li>After <code>kill -9</code> or a power cut in the middle of a command, Stayput cannot tell its changes from yours.</li>
<li>The saved copies are in <code>~/.stayput</code>, readable only by you. They hold the contents of files, secret ones included, and nothing removes them yet.</li></ul>`,
  journal: "Journal",
  journalBody: `<p>Stayput records what happened in a chain of records on your computer. <code>stayput journal verify</code> checks the chain and prints its last value. Give that value back later with <code>--head</code> and a journal whose end was cut off is found.</p>
<p>The journal finds damage and naive edits. It does not find a full rewrite by another program that runs as you.</p>`,
  accessibility: "Accessibility",
  accessibilityBody: `<p>Stayput only adds lines. There is no full screen, spinner, redraw or box, because screen readers handle added lines and fail on redraws. The exception is a terminal session, which shows another program as it draws itself. Nothing depends on colour, and <code>--plain</code> also removes the bell.</p>
<p>An approval is a whole word, typed into a real terminal. A word typed before the question does not count.</p>`,
  wordsCaption: "Words that answer a question",
  word: "Type",
  when: "To",
  words: ["say yes", "run a command", "send data", "open an address", "allow", "say no", "see the whole text first"],
  accessibilityLimits: `<p><strong>Not tried yet:</strong> no person has used Stayput with a screen reader or a braille display. One known limit: when the output goes through <code>| tee</code>, text of the model can look like Stayput’s own lines.</p>`,
};
