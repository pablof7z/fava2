# Client authoring contract

## Startup file

```fava
# groups.fava
command!("connect", "connect.fava")
command!("list-groups", "list-groups.fava")
command!("create", "create.fava")
command!("join", "join.fava")
command!("invite", "invite.fava")
command!("chat", "chat.fava")
```

`command!` is proposed syntax. The path is relative to the declaring file. An alias is a single terminal word in this client's command list. A duplicate or reserved alias fails at startup. Use the command list for interactive help and completion. Ordinary statements and `run!` keep their current meaning. A headless invocation reports that these declarations require a terminal.

Arguments are whitespace-delimited text, double-quoted text, or standalone REPL variables. A bare `$alice` passes the typed value, and a quoted `"$alice"` passes literal text. Quoted arguments use existing string escapes. The slash tokenizer handles only these forms and the existing evaluator owns argument resolution and temporary `$1`, `$2` bindings. Handler files are ordinary scripts.

## Chat

```fava
# chat.fava
$group_id = $group.id()
$messages = $group.content_subscribe($fava, { kinds: [9], limit: 50 }).start()
mode!({
    prompt: "${group_id}> ",
    on_line: "chat-send.fava",
    args: [$group],
    view: Transcript::new($messages),
    exit: "/chat stop"
})

# chat-send.fava
$group_to_send = $2
$group_to_send.publish($fava, EventBuilder::new().kind(9).set_content($1)).start()
```

`mode!` and `Transcript::new` are proposed. The sender receives the raw line as `$1` followed by the captured group. The view consumes the subscription. The handler starts publication and returns to the prompt.

Inside the mode, the exact exit line goes to the terminal controller. Other nonempty lines go to the sender as typed, even if they start with `/`, contain `#`, or include `$alice`. Enter on an empty editor submits nothing. Ctrl-C clears a draft as at the ordinary prompt. EOF shuts down. The mode editor excludes REPL history, completions and widget action submissions. It displays handler errors and explicit output, and discards the handler's ordinary result. Async publication state stays in the existing publication machinery.
