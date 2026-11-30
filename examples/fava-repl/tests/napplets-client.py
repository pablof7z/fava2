#!/usr/bin/env python3
"""Drive the interactive napplets-client showcase through a real fava-repl PTY."""

import argparse
import os
from pathlib import Path
import tempfile

from terminal_pty import Terminal

OWNER = f"{1:064x}"
OWNER_PROMPT = "79be667ef9dc…> "
EXPECTED_NOTES_HTML = b"<!doctype html><title>Notes Studio</title><h1>Notes Studio</h1>"


def exercise(binary, showcase):
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        init = directory / "napplets-init.fava"
        init.write_text(f'$napplets_signer = LocalSigner::try_from("{OWNER}")\n')
        dest_html = directory / "notes-index.html"

        with Terminal(binary, directory, ["-c", str(init), showcase]) as terminal:
            terminal.expect(
                ("Napplets Explorer Client", "Type /help to see available commands.", OWNER_PROMPT),
                timeout=20,
            )

            # /help lists all flat napplets commands with descriptions.
            terminal.command(
                "/help",
                "/by", "Discover living napplets (15129/35129) published by an author",
                "/caps", "Show the simulated shell's available NAP capability domains",
                "/caps-set", "Set simulated shell capabilities",
                "/check", "Check the opened napplet's R/O capabilities against shell caps",
                "/fetch", "Download and SHA-256-verify the opened napplet's /index.html via Blossom",
                "/find", "Discover living napplets matching a z archetype tag",
                "/inspect", "Show all NIP-5D fields of the currently opened napplet",
                "/list", "Show the current napplet catalog with shell compatibility badges",
                "/open", "Open a napplet by naddr1, nevent1, note1, npub1, nprofile1, or coordinate",
                "/relay", "Switch active relay and restart live napplet discovery",
                OWNER_PROMPT,
            )

            # Usage and prerequisite checks.
            terminal.command(
                "/open",
                "Usage: /open <naddr|nevent|note|npub|nprofile|coord>",
                OWNER_PROMPT,
            )
            terminal.command("/by", "Usage: /by <pubkey|npub|nprofile>", OWNER_PROMPT)
            terminal.command("/find", "Usage: /find <archetype>", OWNER_PROMPT)
            terminal.command(
                "/caps-set",
                "Usage: /caps-set <comma-separated-domains|none>",
                OWNER_PROMPT,
            )
            terminal.command("/fetch", "Usage: /fetch <dest-path>", OWNER_PROMPT)
            terminal.command(
                "/inspect",
                "Open a napplet with /open <naddr|nevent|npub|coord> first.",
                OWNER_PROMPT,
            )

            # /list shows both seeded living napplets (35129 + 15129) with compatibility badges.
            terminal.command(
                "/list",
                "2 napplets",
                "35129", "Notes Studio (notes)", "✕ missing signer",
                "15129", "Personal Home", "✓ compatible",
                OWNER_PROMPT,
            )

            # /find filters by z archetype tag via NappletFilterExt.
            terminal.command(
                "/find notes",
                "Archetype z=notes · 1 napplet",
                "Notes Studio (notes)",
                OWNER_PROMPT,
            )

            # /open with naddr1... resolves 35129 named manifest and displays colored card.
            terminal.command(
                "/open $sample_naddr",
                "Resolving Named manifest",
                "NAMED 35129",
                "Notes Studio (notes)",
                "A collaborative Nostr notes workspace",
                "relay, signer",
                "napplet:notes/open (id)",
                "eligible",
                "image/png (.png)",
                "1280x720",
                "Editor canvas",
                "video/webm",
                "https://git.example.com/demo/notes-studio.git",
                "1 tag preserved in manifest.tags",
                OWNER_PROMPT,
            )

            # /inspect re-displays the full opened manifest card.
            terminal.command(
                "/inspect",
                "NAMED 35129",
                "Notes Studio (notes)",
                OWNER_PROMPT,
            )

            # /caps and /check show missing `signer`, then /caps-set flips to COMPATIBLE + intent handler.
            terminal.command("/caps", "Simulated shell capabilities:", "relay", "theme", OWNER_PROMPT)
            terminal.command(
                "/check",
                "MISSING CAPABILITIES",
                "✓ relay",
                "✕ signer",
                OWNER_PROMPT,
            )
            terminal.command(
                "/caps-set relay,signer,theme,intent",
                "Updated shell capabilities:",
                "signer",
                "intent",
                OWNER_PROMPT,
            )
            terminal.command(
                "/check",
                "COMPATIBLE",
                "✓ relay",
                "✓ signer",
                "✓ yes (1 eligible intent)",
                OWNER_PROMPT,
            )

            # /fetch downloads and SHA-256-verifies /index.html via fava-blossom.
            terminal.command(
                f"/fetch {dest_html}",
                "Downloading verified /index.html",
                f"Saved {len(EXPECTED_NOTES_HTML)} bytes to {dest_html}",
                OWNER_PROMPT,
            )
            assert dest_html.read_bytes() == EXPECTED_NOTES_HTML, "fetched HTML bytes did not match"

            # /open with nevent1... (with relay hint) resolves 5129 snapshot and shows a/A lineage.
            terminal.command(
                "/open $sample_nevent",
                "Resolving Snapshot manifest",
                "SNAPSHOT 5129",
                "Notes Studio v1.0",
                "parent a", "35129:",
                "root A", "15129:",
                OWNER_PROMPT,
            )

            # /open with npub1... resolves 15129 root manifest.
            terminal.command(
                "/open $sample_npub",
                "Resolving Root manifest",
                "ROOT 15129",
                "Personal Home",
                OWNER_PROMPT,
            )

            # /open with bare 64-char hex returns actionable ambiguity error rather than guessing.
            terminal.command(
                f"/open {OWNER}",
                "ambiguous",
                OWNER_PROMPT,
            )

            # /by discovers living napplets by author.
            terminal.command(
                "/by $me",
                "2 napplets",
                "Notes Studio (notes)",
                "Personal Home",
                OWNER_PROMPT,
            )

            terminal.exit_normally()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=os.path.abspath)
    parser.add_argument("showcase", type=os.path.abspath)
    args = parser.parse_args()
    exercise(args.binary, args.showcase)


if __name__ == "__main__":
    main()
