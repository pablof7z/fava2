//! Tab completion for the object-shaped language (A14): `$` names, the methods and fields of a
//! value after `$x.`, and the mounted modules and their items, bare or after `Path::`. All of
//! it comes from the bindings and the session's variables.

use std::sync::Arc;

use crate::engine::{Bindings, DUMP_COMMAND, HELP_COMMAND, Slot};
use crate::module::{Function, Registry};
use crate::value::Value;

/// The macros, which a statement may start with.
const MACROS: [&str; 14] = [
    "assert_eq!(",
    "assert_ne!(",
    "assert!(",
    "cmd!(",
    "command!(",
    "form!(",
    "help!(",
    "hook!(",
    "input!(",
    "mode!(",
    "pane!(",
    "print!(",
    "ref!(",
    "run!(",
];

/// Completes the word before the cursor.
pub(crate) struct LanguageCompleter {
    registry: Arc<Registry>,
    bindings: Bindings,
    commands: Vec<String>,
}

impl LanguageCompleter {
    pub(crate) fn new(registry: Arc<Registry>, bindings: Bindings) -> Self {
        Self {
            registry,
            bindings,
            commands: Vec::new(),
        }
    }

    pub(crate) fn commands(&mut self, commands: Vec<String>) {
        self.commands = commands;
    }

    fn is_word(c: char) -> bool {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '.' | ':')
    }

    /// The completions of the word that ends at `pos`, each the whole replacement word.
    pub(crate) fn words(&self, line: &str, pos: usize) -> (usize, Vec<(String, bool)>) {
        let before = line.get(..pos).unwrap_or(line);
        let command = before.trim_start();
        if command.starts_with('/') && !command.contains(char::is_whitespace) {
            let builtins = [format!("/{HELP_COMMAND}"), format!("/{DUMP_COMMAND}")];
            let choices = builtins
                .iter()
                .chain(&self.commands)
                .filter(|name| name.starts_with(command))
                .map(|name| (name.clone(), true))
                .collect();
            return (before.len() - command.len(), choices);
        }
        let start = before
            .char_indices()
            .rev()
            .find(|&(_, c)| !Self::is_word(c))
            .map_or(0, |(at, c)| at + c.len_utf8());
        let word = &before[start..];
        let lead = before[..start].trim();
        let words = if word.starts_with('$') {
            self.variable_words(word)
        } else if word.contains("::")
            || word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            let mut found = self.path_words(word);
            if !word.contains("::") {
                found.extend(
                    MACROS
                        .iter()
                        .filter(|name| {
                            name.starts_with(word)
                                && (lead.is_empty() || matches!(**name, "input!(" | "ref!("))
                        })
                        .map(|name| ((*name).to_owned(), false)),
                );
            }
            found
        } else {
            Vec::new()
        };
        (start, words)
    }

    fn variable_words(&self, word: &str) -> Vec<(String, bool)> {
        let reference = &word[1..];
        let Some((parent, partial)) = reference.rsplit_once('.') else {
            return self
                .bindings
                .names()
                .into_iter()
                .filter(|name| name.starts_with(reference))
                .map(|name| (format!("${name}"), false))
                .collect();
        };
        let mut segments = parent.split('.');
        let Some(name) = segments.next() else {
            return Vec::new();
        };
        let Some(Slot::Value(mut value)) = self.bindings.get(name) else {
            return Vec::new();
        };
        for segment in segments {
            let Ok(next) = value.field(segment) else {
                return Vec::new();
            };
            value = next;
        }
        let mut candidates: Vec<(String, bool)> = Vec::new();
        if let Value::Native(native) = &value {
            candidates.extend(
                self.registry
                    .methods_of(native.type_name())
                    .iter()
                    .map(|function: &Function| (format!("{}(", function.name), false)),
            );
        }
        match value.to_json() {
            serde_json::Value::Object(fields) => {
                candidates.extend(fields.keys().map(|key| (key.clone(), false)));
            }
            serde_json::Value::Array(items) => {
                candidates.push(("count".to_owned(), false));
                candidates.extend((0..items.len()).map(|at| (at.to_string(), false)));
            }
            _ => {}
        }
        candidates
            .into_iter()
            .filter(|(candidate, _)| candidate.starts_with(partial))
            .map(|(candidate, done)| (format!("${parent}.{candidate}"), done))
            .collect()
    }

    fn path_words(&self, word: &str) -> Vec<(String, bool)> {
        let mut segments: Vec<&str> = word.split("::").collect();
        let partial = segments.pop().unwrap_or("");
        let parents: Vec<String> = segments
            .iter()
            .map(|segment| (*segment).to_owned())
            .collect();
        let prefix = if parents.is_empty() {
            String::new()
        } else {
            format!("{}::", parents.join("::"))
        };
        let mut found: Vec<(String, bool)> = Vec::new();
        let names = |names: Vec<(String, bool)>, found: &mut Vec<(String, bool)>| {
            found.extend(
                names
                    .into_iter()
                    .filter(|(name, _)| name.starts_with(partial))
                    .map(|(name, done)| (format!("{prefix}{name}"), done)),
            );
        };
        let full = if parents.is_empty() {
            parents
        } else {
            self.registry.resolve(&parents).unwrap_or(parents)
        };
        match full.as_slice() {
            [] => {
                names(
                    self.registry
                        .modules()
                        .map(|module| (format!("{}::", module.name), false))
                        .collect(),
                    &mut found,
                );
                let mut items: Vec<(String, bool)> = self
                    .registry
                    .modules()
                    .flat_map(|module| {
                        module
                            .types
                            .iter()
                            .map(|binding| (format!("{}::", binding.name), false))
                            .chain(
                                module
                                    .functions
                                    .iter()
                                    .map(|function| (format!("{}(", function.name), false)),
                            )
                    })
                    .collect();
                items.sort();
                items.dedup();
                names(items, &mut found);
                names(vec![("drop(".to_owned(), false)], &mut found);
            }
            [module] => {
                if let Some(module) = self.registry.module(module) {
                    names(
                        module
                            .types
                            .iter()
                            .map(|binding| (format!("{}::", binding.name), false))
                            .chain(
                                module
                                    .functions
                                    .iter()
                                    .map(|function| (format!("{}(", function.name), false)),
                            )
                            .collect(),
                        &mut found,
                    );
                }
            }
            [module, type_name] => {
                if let Some(binding) = self
                    .registry
                    .module(module)
                    .and_then(|module| module.types.iter().find(|b| b.name == type_name))
                {
                    names(
                        binding
                            .functions
                            .iter()
                            .filter(|function| function.receiver.is_none())
                            .map(|function| (format!("{}(", function.name), false))
                            .collect(),
                        &mut found,
                    );
                }
            }
            _ => {}
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use fava::Signer;
    use fava_signer_local::LocalSigner;

    use super::*;
    use crate::bindings;
    use crate::value::Native;

    fn completer() -> LanguageCompleter {
        let registry = Arc::new(Registry::new(vec![
            bindings::fava(),
            bindings::fava_event_builder(),
        ]));
        let bindings = Bindings::default();
        bindings.bind(
            "alice",
            Value::Native(Native::PublicKey(LocalSigner::generate().public_key())),
        );
        bindings.bind("al2", Value::Text("x".into()));
        LanguageCompleter::new(registry, bindings)
    }

    fn words(line: &str) -> Vec<String> {
        completer()
            .words(line, line.len())
            .1
            .into_iter()
            .map(|(word, _)| word)
            .collect()
    }

    #[test]
    fn a_variable_completes_its_name_methods_and_fields() {
        assert_eq!(words("$al"), ["$al2", "$alice"]);
        assert!(words("$alice.pub").is_empty());
        assert!(words("$alice.n").is_empty());
        assert!(words("$b").is_empty());
        let builder = {
            let completer = completer();
            completer.bindings.bind(
                "d",
                Value::Native(Native::Builder(Box::new(
                    fava_event_builder::EventBuilder::new(),
                ))),
            );
            completer
        };
        let (_, found) = builder.words("$d.ta", 5);
        let found: Vec<String> = found.into_iter().map(|(word, _)| word).collect();
        for expected in ["$d.tag(", "$d.tag_event(", "$d.tag_pubkey(", "$d.tags"] {
            assert!(
                found.contains(&expected.to_owned()),
                "{expected}: {found:?}"
            );
        }
    }

    #[test]
    fn paths_complete_from_the_mounted_modules() {
        assert_eq!(words("$x = fava_e"), ["fava_event_builder::"]);
        assert_eq!(
            words("$x = fava::"),
            [
                "fava::Fava::",
                "fava::FavaBuilder::",
                "fava::PreparedRouter::",
                "fava::SubscribeBuilder::",
                "fava::PublishBuilder::",
                "fava::QueryBuilder::",
                "fava::Subscription::",
                "fava::Filter::",
                "fava::LiveQuery::",
                "fava::ValueSubscription::",
                "fava::SortedQuery::",
                "fava::LatestQuery::",
                "fava::LatestSubscription::",
                "fava::By::",
                "fava::TagMapWidget::",
                "fava::Transcript::",
                "fava::PreparedAuthPolicy::",
                "fava::AcceptUserRelays::",
                "fava::Decline::"
            ]
        );
        assert_eq!(
            words("$d = fava_event_builder::EventBuilder::r"),
            ["fava_event_builder::EventBuilder::reply("]
        );
        assert_eq!(words("$x = Sub"), ["SubscribeBuilder::", "Subscription::"]);
        assert_eq!(words("$x = EventBuilder::r"), ["EventBuilder::reply("]);
        assert_eq!(words("$x = EventB"), ["EventBuilder::"]);
        assert!(words("$x = fava_nope").is_empty());
        assert_eq!(words("assert_e"), ["assert_eq!("]);
        assert_eq!(words("he"), ["help!("]);
        assert_eq!(words("pri"), ["print!("]);
        assert_eq!(words("ref"), ["ref!("]);
        assert_eq!(words("$x = ref"), ["ref!("]);
        assert_eq!(words("PresentationWidget::new({text: ref"), ["ref!("]);
        assert_eq!(words("ref!($al"), ["$al2", "$alice"]);
        assert!(words("$x = assert_e").is_empty());
    }

    #[test]
    fn slash_aliases_complete_as_whole_words() {
        let mut completer = completer();
        assert_eq!(completer.words("/he", 3), (0, vec![("/help".into(), true)]));
        completer.commands(vec!["/list-groups".into(), "/join".into()]);
        assert_eq!(completer.words("/he", 3), (0, vec![("/help".into(), true)]));
        assert_eq!(
            completer.words("  /list-g", 9),
            (2, vec![("/list-groups".to_owned(), true)])
        );
        assert_eq!(
            completer.words("/join $al", 9).1,
            vec![("$al2".to_owned(), false), ("$alice".to_owned(), false)]
        );
    }
}
