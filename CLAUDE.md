@AGENTS.md

## Notes for Claude Code

- `AGENTS.md` is the source of truth for rules, layout and checks; keep this file to Claude-specific notes.
- On Windows, run shell scripts (`testing/sshd/run.sh`) from Git Bash. For WSL scripts call `wsl -d <distro> -u root --cd <repo-in-/mnt/c> -- bash testing/wsl/sshd.sh ...`; from Git Bash set `MSYS_NO_PATHCONV=1` so paths are not rewritten.
- To see the UI without a desktop session, run the UI tests and read the PNGs in `target/ui-shots/`.
- Before driving the real window with computer use, start the app with `SSHRR_CONFIG_DIR` pointing at a temporary directory so the operator's vault and known hosts are untouched.
