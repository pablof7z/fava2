# The terminal checks a paused input flag by the clock

The terminal needs exclusive access to the input stream when it asks the screen for the cursor
position. During that handoff, its input reader checks a shared pause flag every two milliseconds.
Outside the handoff, it wakes every 25 milliseconds to check for input and return control to the
other reader. The code explains the terminal library constraint that prompted the design. This is
terminal-input machinery. The animation timer is separate and does not read a library value.
[Reason for the handoff](../../examples/fava-repl/src/screen.rs#L18)
[Input reader](../../examples/fava-repl/src/screen.rs#L129)
[Pause and resume](../../examples/fava-repl/src/screen.rs#L200)

**Advice.** Give the input reader an explicit pause and resume notification. Keep the external
terminal wait as a separate, time-bounded concern if the terminal library requires it. This brings
the terminal closer to principle II without moving screen mechanics into fava2 or imposing a new
terminal framework.
