# eventgap ops — production deployment kit

Target host: **services01** (192.168.0.136), not the workstation.
Deploy order: push repo → build release binary on services01
(`cargo build --release`) or fetch CI artifact → `./install.sh` →
`systemctl --user enable --now eventgap.timer eventgap-watchdog.timer`.

| Unit | What | Schedule |
|---|---|---|
| `eventgap-run.service` | scrape → analyze → rank → digest (print to journal) | — |
| `eventgap.timer` | fires the run | daily 06:10 Europe/London |
| `eventgap-watchdog.service` | fails when newest `runs/*.manifest.json` older than 48h | daily 06:40 (OnFailure → fleet alert path) |

Secrets: none in units. The service environment carries paths only;
keys come from the estate key-file pattern at run time
(`keys/ch-api-key`, relay envs, `keys/telegram-*` for `--send`).

`install.sh` copies units into `~/.config/systemd/user/`, writes the
environment file from key-file presence (never values), and refuses
to enable a timer whose licence status in `docs/LICENCES.md` is not
`open`/`key-with-file-present` — the licence enable-gate at deploy
time.

State lives under `~/.local/share/eventgap/` (same layout as dev);
`scripts/backup-snapshot.sh` tars it to the restic staging path.
