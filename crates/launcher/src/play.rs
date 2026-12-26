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
pub async fn play(game: &Path) -> Result<Session> {
    let game = game.to_string_lossy().into_owned();
    run("flatpak", &["run", FLATPAK_ID, &game]).await
}

/// Vita3K's start script in the RetroDECK Flatpak (sets up its libraries, then runs
/// Vita3K with the arguments it is given).
const VITA3K_LAUNCHER: &str = "/app/retrodeck/components/vita3k/component_launcher.sh";

/// Play a PS Vita `.vpk`/`.zip` (see [`crate::vita`]). Once Vita3K has the game (checked
/// in `ux0` when known, else by the `.psvita` file Romulus wrote after installing it),
/// RetroDECK starts it from the `.psvita` file. Otherwise the archive goes to Vita3K,
/// which installs and runs it, and the `.psvita` file is written when it is installed.
pub async fn play_vita(archive: &Path, ux0: Option<&Path>) -> Result<Session> {
    let title_id = {
        let a = archive.to_path_buf();
        tokio::task::spawn_blocking(move || crate::vita::archive_title_id(&a))
            .await
            .map_err(|e| Error::Launch(e.to_string()))??
    };
    let installed = || match ux0 {
        Some(u) => crate::vita::is_installed(u, &title_id),
        None => crate::vita::ticket_path(archive).is_file(),
    };
    if installed() {
        let ticket = crate::vita::write_ticket(archive, &title_id)?;
        return play(&ticket).await;
    }
    tracing::info!("installing {title_id} into Vita3K");
    let a = archive.to_string_lossy().into_owned();
    let session = run(
        "flatpak",
        &[
            "run",
            &format!("--command={VITA3K_LAUNCHER}"),
            FLATPAK_ID,
            // Vita3K 0.2.1 installs the archive but its own auto-boot is lost (set on a
            // copy of its config the window never reads); `-r` reaches the window, which
            // boots the game once the install is done.
            "-r",
            &title_id,
            // Vita3K's parser takes Windows-style `/option`s and drops unknown ones, so
            // an absolute path is lost unless `--` marks it as the content path.
            "--",
            &a,
        ],
    )
    .await?;
    let now_installed = match ux0 {
        Some(u) => crate::vita::is_installed(u, &title_id),
        None => !session.failed_to_start(),
    };
    if now_installed {
        crate::vita::write_ticket(archive, &title_id)?;
    } else {
        tracing::warn!("{title_id} is not installed in Vita3K after running it");
    }
    Ok(session)
}

/// RPCS3's start script in the RetroDECK Flatpak.
const RPCS3_LAUNCHER: &str = "/app/retrodeck/components/rpcs3/component_launcher.sh";

/// Boot a PS3 disc dump folder or `.iso` (see [`crate::ps3`]) with RPCS3, without its
/// game list, and wait until it exits.
pub async fn play_rpcs3(target: &Path) -> Result<Session> {
    let t = target.to_string_lossy().into_owned();
    run(
        "flatpak",
        &[
            "run",
            &format!("--command={RPCS3_LAUNCHER}"),
            FLATPAK_ID,
            "--no-gui",
            &t,
        ],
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
                    if last.len() == 12 {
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
