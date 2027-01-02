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
<p>A cloud model is chosen with <code>--model anthropic</code>. Save its key with <code>stayput models --key anthropic</code>: it is asked for and not shown. <strong>A cloud provider sees everything the agent reads.</strong> The cloud path has not yet been tried against the real service.</p>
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
