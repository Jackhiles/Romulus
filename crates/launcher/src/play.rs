//! Starting a game through RetroDECK and timing it.
//!
//! `flatpak run net.retrodeck.retrodeck <file>` stays in the foreground until the
//! emulator exits, so the session is the lifetime of that process. RetroDECK works out
//! the system from the `roms/<system>/` part of the path and picks the emulator set in
//! ES-DE for that game or system.

use crate::retrodeck::FLATPAK_ID;
use crate::{Error, Result};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;
use time::OffsetDateTime;

#[derive(Debug, Clone, Serialize)]
pub struct Session {
    #[serde(with = "time::serde::rfc3339")]
    pub start: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub end: OffsetDateTime,
    pub duration_ms: u64,
    /// The emulator's exit code (None if it was killed by a signal).
    pub exit_code: Option<i32>,
    /// The last lines it wrote to stderr.
    pub stderr_tail: String,
}

impl Session {
    /// Exited with an error almost at once: the game never really started.
    pub fn failed_to_start(&self) -> bool {
        self.duration_ms < 10_000 && self.exit_code.is_some_and(|c| c != 0)
    }
}

/// Play `game` with RetroDECK and wait until it exits.
pub async fn play(game: &Path, env: &[(String, String)]) -> Result<Session> {
    let game = game.to_string_lossy().into_owned();
    run_in("flatpak", &["run", FLATPAK_ID, &game], env, None).await
}

/// Play `game` with a command of RetroDECK's own kind (ES-DE's, with `%ROM%` and the like)
/// instead of the one it would pick.
pub async fn play_with(command: &str, game: &Path) -> Result<Session> {
    let game = game.to_string_lossy().into_owned();
    run("flatpak", &["run", FLATPAK_ID, "-e", command, &game]).await
}

/// [`play`], or [`play_with`] when there is a `command`, as an X11 program. For
/// emulators with two windows: Azahar crashes with those on Wayland ("The Wayland connection
/// experienced a fatal error"), and there RetroDECK gives all its emulators one name.
pub async fn play_x11(command: Option<&str>, game: &Path) -> Result<Session> {
    let game = game.to_string_lossy().into_owned();
    let mut args = vec![
        "run",
        "--env=QT_QPA_PLATFORM=xcb",
        "--env=GDK_BACKEND=x11",
        FLATPAK_ID,
    ];
    if let Some(c) = command {
        args.extend(["-e", c]);
    }
    args.push(&game);
    run("flatpak", &args).await
}

/// Vita3K's start script in the RetroDECK Flatpak (sets up its libraries, then runs
/// Vita3K with the arguments it is given).
const VITA3K_LAUNCHER: &str = "/app/retrodeck/components/vita3k/component_launcher.sh";

/// Play a PS Vita `.vpk`/`.zip` (see [`crate::vita`]). The first time, Vita3K installs the
/// archive (big games take minutes; `installing` is told when that starts and is done) and
/// is closed again. Then, and from then on, RetroDECK starts the game from its `.psvita` file.
pub async fn play_vita(
    archive: &Path,
    ux0: Option<&Path>,
    installing: impl Fn(bool),
) -> Result<Session> {
    let title_id = {
        let a = archive.to_path_buf();
        tokio::task::spawn_blocking(move || crate::vita::archive_title_id(&a))
            .await
            .map_err(|e| Error::Launch(e.to_string()))??
    };
    let unfinished = crate::vita::unfinished_path(archive, &title_id);
    let installed = match ux0 {
        Some(u) => crate::vita::is_installed(u, &title_id),
        None => crate::vita::ticket_path(archive).is_file(),
    };
    if !installed || unfinished.exists() {
        tracing::info!("installing {title_id} into Vita3K");
        installing(true);
        // Left behind if this is cut short, so a half-copied game is installed again
        // rather than started.
        std::fs::write(&unfinished, "")?;
        install_vita(
            "flatpak",
            &[
                "run",
                // Closing `flatpak run` closes Vita3K with it.
                "--die-with-parent",
                &format!("--command={VITA3K_LAUNCHER}"),
                FLATPAK_ID,
                // No `-r <title>` here: Vita3K refuses titles that aren't installed yet
                // ("--installed-path: ... not in {}") and exits with 4.
                //
                // Its parser takes Windows-style `/option`s and drops unknown ones, so an
                // absolute path is lost unless `--` marks it as the content path.
                "--",
                &archive.to_string_lossy(),
            ],
        )
        .await?;
        if ux0.is_some_and(|u| !crate::vita::is_installed(u, &title_id)) {
            return Err(Error::Launch(format!("Vita3K didn't install {title_id}")));
        }
        std::fs::remove_file(&unfinished)?;
        installing(false);
    }
    let ticket = crate::vita::write_ticket(archive, &title_id)?;
    play(&ticket, &[]).await
}

/// What a line of Vita3K's log says about the install it was started for.
#[derive(Debug, PartialEq)]
enum VitaLog {
    Installed,
    /// An error; the install may still go on.
    Error(String),
    /// Its window is opening: the install is over.
    Window,
    Other,
}

fn vita_log(line: &str) -> VitaLog {
    if line.contains("Content installed") {
        VitaLog::Installed
    } else if line.contains("[apply_theme_entry]") {
        VitaLog::Window
    } else if let Some((_, rest)) = line.split_once("|C| ").or_else(|| line.split_once("|E| ")) {
        // "[function]: message"
        let msg = rest.split_once("]: ").map_or(rest, |(_, m)| m);
        VitaLog::Error(msg.trim().to_string())
    } else if let Some((_, msg)) = line.split_once("CLI parsing error: ") {
        VitaLog::Error(msg.trim().to_string())
    } else {
        VitaLog::Other
    }
}

/// Run Vita3K (`program args`) until it has installed the archive it was given, then
/// close it: Vita3K 0.2.1 installs before its window opens, then stays on its game list.
async fn install_vita(program: &str, args: &[&str]) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    tracing::info!("starting {program} {args:?}");
    let mut cmd = crate::env::host_command(program);
    cmd.args(args);
    let mut child = tokio::process::Command::from(cmd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| Error::Launch(e.to_string()))?;
    // One stream of lines from both outputs, read until Vita3K is gone.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    fn forward(
        out: Option<impl tokio::io::AsyncRead + Unpin + Send + 'static>,
        tx: tokio::sync::mpsc::UnboundedSender<String>,
    ) {
        if let Some(o) = out {
            tokio::spawn(async move {
                let mut lines = BufReader::new(o).split(b'\n');
                while let Ok(Some(l)) = lines.next_segment().await {
                    let _ = tx.send(String::from_utf8_lossy(&l).into_owned());
                }
            });
        }
    }
    forward(child.stdout.take(), tx.clone());
    forward(child.stderr.take(), tx);

    let mut installed = false;
    let mut error = None;
    while let Some(line) = rx.recv().await {
        match vita_log(&line) {
            VitaLog::Installed => {
                installed = true;
                break;
            }
            VitaLog::Window => break,
            VitaLog::Error(e) => {
                tracing::warn!("Vita3K: {e}");
                error = Some(e);
            }
            VitaLog::Other => {}
        }
    }
    stop(&mut child).await;
    if installed {
        Ok(())
    } else {
        Err(Error::Launch(format!(
            "Vita3K couldn't install the game ({})",
            error.as_deref().unwrap_or("it gave no reason")
        )))
    }
}

/// Ask a program to close (`flatpak-spawn` passes that on to the host), then make it.
async fn stop(child: &mut tokio::process::Child) {
    if let Some(pid) = child.id() {
        let _ = tokio::process::Command::new("kill")
            .arg(pid.to_string())
            .status()
            .await;
    }
    let wait = std::time::Duration::from_secs(5);
    if tokio::time::timeout(wait, child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
}

/// RPCS3's start script in the RetroDECK Flatpak.
const RPCS3_LAUNCHER: &str = "/app/retrodeck/components/rpcs3/component_launcher.sh";

/// Boot a PS3 disc dump folder or `.iso` (see [`crate::ps3`]) with RPCS3, without its
/// game list, and wait until it exits. `env`: from [`crate::ps3_pad::env`].
pub async fn play_rpcs3(target: &Path, env: &[(String, String)]) -> Result<Session> {
    let t = target.to_string_lossy().into_owned();
    run_in(
        "flatpak",
        &[
            "run",
            &format!("--command={RPCS3_LAUNCHER}"),
            FLATPAK_ID,
            "--no-gui",
            &t,
        ],
        env,
        None,
    )
    .await
}

/// Start a Switch game with Eden, through its start script inside RetroDECK's Flatpak
/// (`launcher`, from [`crate::switch::eden_launcher`]). RetroDECK 0.10.10b can't start
/// Eden itself: its find rules list EDEN twice, so its emulator lookup fails.
pub async fn play_eden(launcher: &str, game: &Path) -> Result<Session> {
    let g = game.to_string_lossy().into_owned();
    run(
        "flatpak",
        &[
            "run",
            &format!("--command={launcher}"),
            FLATPAK_ID,
            "--fullscreen",
            &g,
        ],
    )
    .await
}

/// Start a Switch 2 game with Romulus' Lichii (see [`crate::lichii`]), on the host.
pub async fn play_lichii(launch: &crate::lichii::Launch) -> Result<Session> {
    let args: Vec<&str> = launch.args.iter().map(String::as_str).collect();
    run_in(&launch.program, &args, &launch.env, None).await
}

/// Is gamescope installed (on the host, for the Flatpak)?
pub fn has_gamescope() -> bool {
    crate::env::host_command_with("sh", &[], None)
        .args(["-c", "command -v gamescope"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Start a Windows game with Proton (see [`crate::proton`]) and wait until it exits.
/// The Wine prefix folder is made if missing.
pub async fn play_proton(launch: &crate::proton::Launch) -> Result<Session> {
    if let Some((_, prefix)) = launch
        .env
        .iter()
        .find(|(k, _)| k == "STEAM_COMPAT_DATA_PATH")
    {
        std::fs::create_dir_all(prefix)?;
    }
    let args: Vec<&str> = launch.args.iter().map(String::as_str).collect();
    run_in(&launch.program, &args, &launch.env, Some(&launch.dir)).await
}

/// Install a Windows game from its unpacked discs: make them CD drives D:, E:, ... in
/// the game's prefix (made by Proton on its first run), run the installer from D:, and
/// wait until everything it started has ended. Returns the installer's session and the
/// programs that are new in the prefix.
pub async fn install_from_discs(
    proton: &crate::proton::Proton,
    steam: &Path,
    prefix: &Path,
    discs: &[std::path::PathBuf],
    setup: &Path,
) -> Result<(Session, Vec<(std::path::PathBuf, u64)>)> {
    use crate::proton::{cdrom_command, command_for, link_drives, programs_in};
    let first = discs
        .first()
        .ok_or_else(|| Error::Setup("no disc to install from".into()))?;
    std::fs::create_dir_all(prefix)?;
    let go = |l: crate::proton::Launch| async move {
        let args: Vec<&str> = l.args.iter().map(String::as_str).collect();
        run_in(&l.program, &args, &l.env, Some(&l.dir)).await
    };
    // Makes the prefix on the first run, and marks the drives as CD drives.
    let prep = go(command_for(
        proton,
        steam,
        prefix,
        &cdrom_command(discs.len()),
        first,
    ))
    .await?;
    if prep.exit_code != Some(0) {
        tracing::warn!("setting up the CD drives failed: {}", prep.stderr_tail);
    }
    link_drives(prefix, discs)?;
    let before: std::collections::HashSet<_> =
        programs_in(prefix).into_iter().map(|(p, _)| p).collect();
    let rel = setup
        .strip_prefix(first)
        .map_err(|_| Error::Setup("the installer is not on the first disc".into()))?;
    let on_d = format!("D:\\{}", rel.to_string_lossy().replace('/', "\\"));
    tracing::info!("running the installer {on_d}");
    let session = closing_start_menu_windows(
        prefix,
        go(command_for(proton, steam, prefix, &[on_d], first)),
    )
    .await?;
    // Installers often hand over to another program and exit: Proton's
    // waitforexitandrun waits for those before running this.
    let _ = closing_start_menu_windows(
        prefix,
        go(command_for(
            proton,
            steam,
            prefix,
            &["cmd".into(), "/c".into(), "exit".into()],
            first,
        )),
    )
    .await;
    let new = programs_in(prefix)
        .into_iter()
        .filter(|(p, _)| !before.contains(p))
        .collect();
    Ok((session, new))
}

/// Ends the Explorer windows showing a Start Menu folder in the prefix `$1`. Reads /proc
/// in a shell because Romulus' Flatpak can't see the host's processes itself.
const CLOSE_START_MENU: &str = r#"
for p in /proc/[0-9]*; do
    case "$(tr '\0' ' ' < "$p/cmdline")" in
        *explorer.exe*"Start Menu"*)
            tr '\0' '\n' < "$p/environ" | grep -qxF "STEAM_COMPAT_DATA_PATH=$1" &&
                kill "${p#/proc/}" ;;
    esac
done 2>/dev/null
exit 0
"#;

/// Wait for `run`, an installer in `prefix`, while closing the windows of Start Menu
/// folders. Old installers finish by opening the game's new folder, and Proton's session
/// would not end until the player closed each of those windows.
async fn closing_start_menu_windows<T>(prefix: &Path, run: impl Future<Output = T>) -> T {
    tokio::pin!(run);
    loop {
        tokio::select! {
            r = &mut run => return r,
            _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {
                close_start_menu_windows(prefix).await;
            }
        }
    }
}

async fn close_start_menu_windows(prefix: &Path) {
    let mut cmd = crate::env::host_command_with("sh", &[], None);
    cmd.args(["-c", CLOSE_START_MENU, "sh"]).arg(prefix);
    if let Err(e) = tokio::process::Command::from(cmd)
        .stdin(std::process::Stdio::null())
        .status()
        .await
    {
        tracing::warn!("could not close the installer's folder windows: {e}");
    }
}

/// Run `program args` and time it.
pub async fn run(program: &str, args: &[&str]) -> Result<Session> {
    run_in(program, args, &[], None).await
}

/// Run `program args` with extra environment variables, in `dir` if given, and time it.
pub async fn run_in(
    program: &str,
    args: &[&str],
    env: &[(String, String)],
    dir: Option<&Path>,
) -> Result<Session> {
    let start = OffsetDateTime::now_utc();
    let clock = Instant::now();
    tracing::info!("starting {program} {args:?}");
    let mut cmd = crate::env::host_command_with(program, env, dir);
    cmd.args(args);
    let mut child = tokio::process::Command::from(cmd)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(false)
        .spawn()
        .map_err(|e| Error::Launch(e.to_string()))?;
    // Keep the last lines of error output (read continuously, so the pipe never fills).
    let tail = tokio::spawn({
        let stderr = child.stderr.take();
        async move {
            use tokio::io::AsyncBufReadExt;
            let mut last: std::collections::VecDeque<String> = Default::default();
            if let Some(s) = stderr {
                let mut lines = tokio::io::BufReader::new(s).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    // Steam's 32-bit overlay can't load into 64-bit programs; harmless noise.
                    if l.contains("gameoverlayrenderer.so") {
                        continue;
                    }
                    if last.len() == 40 {
                        last.pop_front();
                    }
                    last.push_back(l);
                }
            }
            last.into_iter().collect::<Vec<_>>().join(
                "
",
            )
        }
    });
    let status = child
        .wait()
        .await
        .map_err(|e| Error::Launch(e.to_string()))?;
    let stderr_tail = tail.await.unwrap_or_default();
    let duration_ms = clock.elapsed().as_millis() as u64;
    tracing::info!(
        "{program} exited with {status} after {} s",
        duration_ms / 1000
    );
    Ok(Session {
        start,
        end: start + time::Duration::milliseconds(duration_ms as i64),
        duration_ms,
        exit_code: status.code(),
        stderr_tail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vita3ks_install_log() {
        // Lines of Vita3K 0.2.1 4103 (RetroDECK 0.10.10b).
        assert_eq!(
            vita_log("[17:21:55.290] |I| [main]: Content installed, will auto-boot: PCSA00147"),
            VitaLog::Installed
        );
        // One of possibly several items in the archive: not the end yet.
        assert_eq!(
            vita_log(
                "[17:21:55.290] |I| [install_archive_content]: X (App) [PCSA00147] installed successfully!"
            ),
            VitaLog::Other
        );
        assert_eq!(
            vita_log(
                "[17:22:42.612] |C| [install_archive]: miniz error reading archive: failed finding central directory"
            ),
            VitaLog::Error("miniz error reading archive: failed finding central directory".into())
        );
        assert_eq!(
            vita_log("CLI parsing error: --installed-path: PCSA00147 not in {}"),
            VitaLog::Error("--installed-path: PCSA00147 not in {}".into())
        );
        assert_eq!(
            vita_log("[17:22:42.943] |I| [apply_theme_entry]: Loaded stylesheet 'dark'"),
            VitaLog::Window
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn closes_vita3k_once_the_game_is_installed() {
        let start = Instant::now();
        let ok = "echo '|I| [main]: Content installed, will auto-boot: X'; exec sleep 30";
        install_vita("sh", &["-c", ok]).await.unwrap();

        // The window opens without an install, or Vita3K quits: the reason is passed on.
        for end in ["echo '|I| [apply_theme_entry]: x'; exec sleep 30", "exit 4"] {
            let bad = format!("echo '|C| [install_archive]: broken zip'; {end}");
            let e = install_vita("sh", &["-c", &bad]).await.unwrap_err();
            assert!(e.to_string().contains("broken zip"), "{e}");
        }
        assert!(start.elapsed().as_secs() < 20);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn times_the_process() {
        let s = run(
            "sh",
            &["-c", "echo noise >&2; echo boom >&2; sleep 0.2; exit 3"],
        )
        .await
        .unwrap();
        assert!(s.duration_ms >= 200, "{}", s.duration_ms);
        assert_eq!(s.exit_code, Some(3));
        assert!(s.end > s.start);
        assert_eq!(
            s.stderr_tail,
            "noise
boom"
        );
        assert!(s.failed_to_start());
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn closes_only_the_start_menu_windows_of_the_prefix() {
        use std::os::unix::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Start Menu");
        std::fs::write(&file, "").unwrap();
        // Stand-ins: `tail` under another name, following a file.
        let spawn = |name: &str, prefix: &str| {
            std::process::Command::new("tail")
                .arg0(name)
                .arg("-f")
                .arg(&file)
                .env("STEAM_COMPAT_DATA_PATH", prefix)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let mine = dir.path().join("7");
        let mut window = spawn("explorer.exe", &mine.to_string_lossy());
        let mut other_game = spawn("explorer.exe", &dir.path().join("77").to_string_lossy());
        let mut other_program = spawn("game.exe", &mine.to_string_lossy());
        close_start_menu_windows(&mine).await;
        std::thread::sleep(std::time::Duration::from_millis(300));
        let states = [&mut window, &mut other_game, &mut other_program]
            .map(|c| c.try_wait().unwrap().is_some());
        for c in [&mut window, &mut other_game, &mut other_program] {
            let _ = c.kill();
            let _ = c.wait();
        }
        assert_eq!(states, [true, false, false]);
    }

    #[tokio::test]
    async fn missing_program_is_a_launch_error() {
        assert!(matches!(
            run("romulus-no-such-program", &[]).await,
            Err(Error::Launch(_))
        ));
    }
}
